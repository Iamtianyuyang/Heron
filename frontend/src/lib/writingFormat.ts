import type {Block, Reference} from "./writing";
import {figurePaths, imagePath, imageSrc, readAssets, type Figure, type Figures} from "./writingAssets";
import type {Bridge} from "./types";

const uuid = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;
const hash = /^[0-9a-f]{64}$/;
const referenceTypes = new Set(["quote", "history", "diff", "selection", "card", "source"]);
const policies = new Set(["pin", "sync", "review"]);
function validReference(value: Reference) {
  if (!value || !referenceTypes.has(value.type) || !value.id ||
      ![value.id,value.title,value.text,value.path,value.version].every(s=>typeof s==="string")) return false;
  const e=value.excerpt;
  if(e===undefined)return true;
  if(!e||value.type!=="selection"||!hash.test(value.version))return false;
  if(e.kind==="code")return Number.isSafeInteger(e.start)&&e.start>=0&&Number.isSafeInteger(e.end)&&
    typeof e.value==="string"&&!!e.value.trim()&&e.value.length<=80000&&e.end===e.start+e.value.length;
  return e.kind==="pdf"&&Number.isSafeInteger(e.page)&&e.page>0&&!!e.quote&&
    [e.quote.text,e.quote.prefix,e.quote.suffix].every(s=>typeof s==="string")&&!!e.quote.text.trim()&&
    Number.isSafeInteger(e.quote.ordinal)&&e.quote.ordinal>=0;
}
function validFigure(figure: Figure){
  if(!figure||typeof figure.path!=="string"||!imagePath.test(figure.path)||typeof figure.caption!=="string")return false;
  const {chart,points}=figure;
  if(chart===undefined)return points===undefined;
  return (chart==="bar"||chart==="line")&&Array.isArray(points)&&points.length>=2&&points.length<=60&&
    points.every(p=>!!p&&typeof p.name==="string"&&p.name.length<=64&&Number.isFinite(p.value)&&Math.abs(p.value)<=1e100);
}

// A matching digest only proves that the two files travel together. Imported
// projects may contain arbitrary JSON, including duplicate or invalid anchors.
export function readReferences(side:string):Block[]{
  const invalid = new Error("引用文件内容无效，请复核版本和标记。");
  if(new TextEncoder().encode(side).length>2*1024*1024)throw invalid;
  let rows;
  try{rows=JSON.parse(side);}catch{throw invalid;}
  if(rows?.version!==1||!Array.isArray(rows.blocks)||rows.blocks.length>10000)throw invalid;
  const ids=new Set<string>();
  return rows.blocks.map((b:Block)=>{
    if(!b||typeof b.id!=="string"||!uuid.test(b.id)||ids.has(b.id)||!policies.has(b.policy)||
      (b.ref!==undefined&&!validReference(b.ref))||(b.figure!==undefined&&!validFigure(b.figure)))throw invalid;
    ids.add(b.id);
    const {id,ref,policy,figure}=b;
    return {id,ref,policy,figure,text:""};
  });
}

// Only the writer's top-level markers have meaning. Keep examples inside a
// Markdown fence literal, even if they are copied from this very document.
export function literalRanges(text:string){
  const ranges:{start:number;end:number}[]=[];
  let fence:{char:string;size:number;start:number}|undefined;
  for(const m of text.matchAll(/^ {0,3}([~]{3,}|[\x60]{3,})([^\r\n]*)/gm)){
    if(!fence){
      if(m[1][0]!=="\x60"||!m[2].includes("\x60"))fence={char:m[1][0],size:m[1].length,start:m.index!};
    } else if(m[1][0]===fence.char&&m[1].length>=fence.size&&!m[2].trim()){
      ranges.push({start:fence.start,end:m.index!+m[0].length});
      fence=undefined;
    }
  }
  if(fence)ranges.push({start:fence.start,end:text.length});
  let i=0;
  return (offset:number)=>{
    while(i<ranges.length&&ranges[i].end<=offset)i++;
    return i<ranges.length&&ranges[i].start<=offset;
  };
}
export function blockMarkers(text:string){
  const literal=literalRanges(text);
  return [...text.matchAll(/^<!-- heron:block ([0-9a-f-]{36}) -->\r?\n/gm)]
    .filter(m=>uuid.test(m[1])&&!literal(m.index!));
}

// Embed each distinct picture once. Repeating large inline data URLs for
// duplicated blocks would make an otherwise small export unbounded.
export async function portableMarkdown(bridge:Bridge,text:string,cache:Figures){
  const inCode=literalRanges(text);
  const names=new Map<string,string>();
  const md=text.replace(/(!\[[^\n]{0,320}?\])\((media\/figure-[a-f0-9]{64}\.(?:png|jpg|webp))\)/g,
    (all,caption,path,offset)=>{
      if(inCode(offset)||!figurePaths(all).includes(path))return all;
      const label="image-"+path.slice(13,77);
      names.set(path,label);
      return caption+"["+label+"]";
    });
  if(!names.size)return text;
  const {assets,issues}=await readAssets(bridge,[...names.keys()],cache);
  if(issues.length)throw new Error("项目图片缺失或无法校验，未导出。");
  return md+"\n"+[...names].map(([path,label])=>"["+label+"]: "+imageSrc(assets[path])).join("\n")+"\n";
}

