import { digest,toBase64 } from "./researchStore";
import type { Bridge } from "./types";

export type Raster="png"|"jpg"|"webp";
export interface FigureAsset {path:string;hash:string;format:Raster;content:string}
export interface Figure {path:string;caption:string;chart?:"bar"|"line";points?:Point[]}
export interface Point {name:string;value:number}
export type Figures=Record<string,FigureAsset>;
export const imageLimit=20*1024*1024;
const totalLimit=48*1024*1024;
export const imagePath=/^media\/figure-([a-f0-9]{64})\.(png|jpg|webp)$/;
export const imageSrc=(img:FigureAsset)=>"data:image/"+(img.format==="jpg"?"jpeg":img.format)+";base64,"+img.content;
export function raster(bytes:Uint8Array):Raster{
  const starts=(offset:number,...expected:number[])=>expected.every((b,i)=>bytes[offset+i]===b);
  if(bytes.length>=33&&starts(0,137,80,78,71,13,10,26,10,0,0,0,13,73,72,68,82)&&
      starts(bytes.length-8,73,69,78,68,174,66,96,130))return "png";
  if(bytes.length>=12&&starts(0,255,216,255)&&starts(bytes.length-2,255,217))return "jpg";
  if(bytes.length>=20&&starts(0,82,73,70,70)&&starts(8,87,69,66,80,86,80,56)&&[32,76,88].includes(bytes[15])&&
    new DataView(bytes.buffer,bytes.byteOffset,bytes.byteLength).getUint32(4,true)===bytes.length-8)return "webp";
  throw new Error("请使用有效的 PNG、JPEG 或 WebP 图片。");
}
export function decoded(data:string,limit=imageLimit){
  if(typeof data!=="string"||!data||data.length>Math.ceil(limit/3)*4)throw new Error("附件超出大小限制。");
  const raw=atob(data);
  if(raw.length>limit)throw new Error("附件超出大小限制。");
  return Uint8Array.from(raw,c=>c.charCodeAt(0)).buffer;
}
export async function imageAsset(buffer:ArrayBuffer,source?:string):Promise<FigureAsset>{
  if(!buffer.byteLength||buffer.byteLength>imageLimit)throw new Error("单张图片不能超过 20 MiB。");
  const format=raster(new Uint8Array(buffer));
  const hash=await digest(buffer);
  const path="media/figure-"+hash+"."+format;
  if(source&&source!==path)throw new Error("图片与正文引用的版本不同，请检查项目中的附件。");
  return {hash,path,format,content:toBase64(buffer)};
}
export async function verifyImage(asset:FigureAsset) {
  const image=new Image();
  image.src=imageSrc(asset);
  await image.decode().catch(()=>{throw new Error("无法显示这张图片，请检查文件内容。");});
  if(!image.naturalHeight||!image.naturalWidth||image.naturalWidth*image.naturalHeight>40_000_000)
    throw new Error("图片尺寸过大，请选择不超过四千万像素的图片。");
}
export function parsePoints(data:string):Point[]{
  const lines=data.replaceAll("\r","").split("\n").map(line=>line.trim()).filter(Boolean);
  if(lines.length>60||lines.length<2)throw new Error("每张图需要 2 至 60 行数据。");
  return lines.map((row,index)=>{
    const m=/^(.{1,64}?)[\s,，;；]+([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)$/.exec(row);
    if(!m||!m[1].trim()||!Number.isFinite(Number(m[2]))||Math.abs(Number(m[2]))>1e100)
      throw new Error("请检查第 "+(index+1)+" 行的标签和数值。");
    return {name:m[1].trim(),value:Number(m[2])};
  });
}
const escape=(s:string)=>s.replace(/[\\*_`|\[\]<>]/g,"\\$&").replace(/[\r\n]/g," ");
export function figureText(figure:Figure){
  if(!imagePath.test(figure.path))throw new Error("无效的图片路径。");
  const image="!["+escape(figure.caption)+"]("+figure.path+")";
  return !figure.chart||!figure.points?image:[image,"","| 标签 | 数值 |","| --- | ---: |",
    ...figure.points.map(p=>"| "+escape(p.name)+" | "+p.value+" |")].join("\n");
}
export function figurePaths(text:string){
  return [...new Set([...text.matchAll(/!\[[^\n]{0,320}?\]\((media\/figure-[a-f0-9]{64}\.(?:png|jpg|webp))\)/g)].map(m=>m[1]))];
}
function fit(records:Figures){
  const list=Object.values(records);
  if(list.length>120||list.reduce((sum,asset)=>sum+asset.content.length,0)>Math.ceil(totalLimit/3)*4)
    throw new Error("一份文档最多可带 120 张、合计 48 MiB 的图片。");
}
export function keepAssets(text:string,assets:Figures){
  const result=Object.fromEntries(figurePaths(text).filter(k=>Object.hasOwn(assets,k)).map(k=>[k,assets[k]]));
  fit(result);
  return result;
}
export async function readAssets(bridge:Bridge,paths:string[],cache:Figures={}){
  const result:Figures={},issues:string[]=[];
  if(new Set(paths).size>120)throw new Error("附件数量超过上限。");
  for(const path of new Set(paths)){
    if(!imagePath.test(path))continue;
    try{
      const content=Object.hasOwn(cache,path)?cache[path].content:
        (await bridge.readProjectBinaryFile?.("theory/"+path))?.base64;
      if(!content)throw new Error("找不到附件。");
      result[path]=await imageAsset(decoded(content),path);
    }catch{issues.push(path);continue;}
    fit(result);
  }
  return {assets:result,issues};
}
export async function writeAssets(bridge:Bridge,root:string,text:string,cache:Figures){
  const paths=figurePaths(text);
  if(!paths.length)return;
  if(!bridge.attachWritingImage)throw new Error("当前环境无法写入图片。");
  const {assets,issues}=await readAssets(bridge,paths,cache);
  if(issues.length)throw new Error("有 "+issues.length+" 张附件缺失或版本不符，请检查引用。");
  for(const asset of Object.values(assets)){
    const path=await bridge.attachWritingImage(root,asset.hash,asset.content);
    if(path!=="theory/"+asset.path)throw new Error("请重新核对项目附件的位置。");
  }
}
export function fillImages(container:HTMLElement,assets:Figures){
  for(const img of container.querySelectorAll<HTMLImageElement>("img[data-figure]")){
    const path=img.dataset.figure;
    if(!path||!imagePath.test(path))continue;
    const asset=assets[path];
    if(asset&&path===asset.path){
      img.src=imageSrc(asset);
      img.title=img.alt;
    }else{
      img.removeAttribute("src");
      img.title="此附件不可用";
    }
  }
}
