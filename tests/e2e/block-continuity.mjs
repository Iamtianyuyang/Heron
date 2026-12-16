import {seed} from "./research-resume.mjs";
import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync} from "node:fs";

export async function openSampling({page,setViewport,sleep},width=1920,height=1080) {
  const {root,source}=seed();
  const files=[source,path.join(root,"papers/ddpm.pdf"),path.join(root,"theory/links.yaml")];
  const original=files.map(file=>readFileSync(file));
  const q=s=>page.locator(s);
  await setViewport(width,height);
  page.setDefaultTimeout(12000);
  await q(".recent-row").first().click();
  await q(".index-document").filter({hasText:"ddpm.pdf"}).first().click();
  await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
  await q(".index-card").filter({hasText:"反向采样"}).first().click();
  await q(".region-frame.is-theory[data-region-id=reg_sampling]").waitFor();
  await q(".unified-connectors path[data-link-id=lnk_loop]").waitFor({state:"attached"});
  await q(".unified-connectors path[data-link-id=lnk_step]").waitFor({state:"attached"});
  await page.mouse.move(30,25);
  await sleep(480);
  return ()=>files.forEach((file,i)=>assert.deepEqual(readFileSync(file),original[i]));
}

// The sharp replacement may arrive after the page has resized. Wait for
// the intended page geometry and two stable frames before comparing pixels.
export async function waitForSamplingLayout(page,zoom=1) {
  const sample=await page.evaluateHandle(()=>({last:"",matches:0}));
  try {
    // waitForFunction polls the synchronous result. Returning an async
    // predicate here would hand it a truthy Promise on the very first poll.
    await page.waitForFunction(({zoom,sample})=>{
      const state=()=>{
        const reader=document.querySelector(".pdf-reader[data-text-ready=true]");
        const sheet=reader?.querySelector('.pdf-page[data-page="3"]');
        const canvas=sheet?.querySelector("canvas[data-paper-ready=true]");
        if(!reader || !sheet || !canvas)return;
        const {width,height}=sheet.getBoundingClientRect();
        if(Math.abs(width-(reader.clientWidth-16)*zoom)>1)return;
        const ratio=Math.min(Math.max(2,devicePixelRatio),Math.sqrt(8*1024*1024/(width*height)));
        if(Math.abs(canvas.width-width*ratio)>2)return;
        const paths=["lnk_loop","lnk_step"].map(id=>
          document.querySelector('.unified-connectors path[data-link-id="'+id+'"]')?.getAttribute("d"));
        if(paths.every(Boolean))return [reader.scrollTop,...paths].join("|");
      };
      const next=state();
      sample.matches=next && sample.last===next ? sample.matches+1 : 0;
      sample.last=next;
      return sample.matches>=2;
    },{zoom,sample},{polling:"raf"});
  } finally { await sample.dispose(); }
}

// Geometry alone cannot reveal a foreground element painted over a valid path.
// Compare WebView pixels with that exact layer present and absent.
export async function paintedWires(page) {
  const geometry=await page.evaluate(()=>{
    const divider=document.querySelector(".unified-divider").getBoundingClientRect();
    const x=Math.floor(divider.left)-3;
    const width=Math.ceil(divider.right)+3-x;
    const curves=["lnk_loop","lnk_step"].map(id=>{
      const path=document.querySelector('.unified-connectors path[data-link-id="'+id+'"]');
      const matrix=path.getScreenCTM();
      return Array.from({length:width},(_,k)=>{
        let l=0,r=path.getTotalLength();
        for(let i=0;i<22;i++){
          const mid=(l+r)/2;
          if(path.getPointAtLength(mid).matrixTransform(matrix).x<x+k+.5)l=mid;else r=mid;
        }
        const point=path.getPointAtLength((l+r)/2).matrixTransform(matrix);
        return {x:x+k,y:point.y};
      });
    });
    const min=Math.floor(Math.min(...curves.flat().map(p=>p.y)))-6;
    const max=Math.ceil(Math.max(...curves.flat().map(p=>p.y)))+6;
    return {curves,clip:{x,y:min,width,height:max-min},color:getComputedStyle(document.querySelector(".unified-divider")).backgroundColor};
  });
  const capture=async()=> (await page.screenshot({clip:geometry.clip,scale:"css"})).toString("base64");
  const withWire=await capture();
  const mask=await page.addStyleTag({content:".unified-connectors {visibility:hidden!important}"});
  let blank;
  try { blank=await capture(); }
  finally { await mask.evaluate(el=>el.remove()); }
  return page.evaluate(async ({geometry:{curves,clip,color},withWire,blank})=>{
    async function pixels(data){
      const i=new Image();
      i.src="data:image/png;base64,"+data;
      await i.decode();
      const canvas=document.createElement("canvas");
      canvas.width=i.width; canvas.height=i.height;
      const c=canvas.getContext("2d");
      c.drawImage(i,0,0);
      return c.getImageData(0,0,i.width,i.height);
    }
    const a=await pixels(withWire),b=await pixels(blank);
    const ink=curves.map(curve=>curve.map(pt=>{
      let delta=0;
      const y=Math.floor(pt.y)-clip.y;
      for(let row=y-4;row<=y+4;row++){
        const start=(row*a.width+pt.x-clip.x)*4;
        for(let i=start;i<start+3;i++)delta+=Math.abs(a.data[i]-b.data[i]);
      }
      return delta;
    }));
    return {ink,color};
  },{geometry,withWire,blank});
}
async function coveredPaths(page) {
  return page.evaluate(()=>{
    const controls=Array.from(document.querySelectorAll(".unified-edge-hint"),el=>el.getBoundingClientRect());
    const covered=[];
    for (const id of ["lnk_step","lnk_loop"]) {
      const path=document.querySelector('.unified-connectors path[data-link-id="'+id+'"]');
      const matrix=path.getScreenCTM();
      const length=path.getTotalLength();
      for(let i=0;i<=length;i+=.75){
        const {x,y}=path.getPointAtLength(i).matrixTransform(matrix);
        if(controls.some(r=>x>r.left-1 && x<r.right+1 && y>r.top-1 && y<r.bottom+1)) {
          covered.push({id,x,y});
          break;
        }
      }
    }
    return covered;
  });
}

export default async function run(helpers){
  const {page,shot,setViewport,sleep}=helpers;
  const check=await openSampling(helpers);
  for (const [width,height] of [[1920,1080],[1440,900],[2560,1440],[1280,900],[960,640]]) {
    if (width!==1920) {
      await setViewport(width,height);
      const card=page.locator(".index-card").filter({hasText:"反向采样"}).first();
      if (width>960) await card.click();
      await page.mouse.move(30,25);
      await waitForSamplingLayout(page);
    }
    const result=await paintedWires(page);
    console.log("Divider",width,"minimum paint differences",result.ink.map(line=>Math.min(...line)));
    const name=width===1920 ? "divider-sampling.png" : "divider-"+width+".png";
    await shot(path.join(process.env.HERON_E2E_SHOTS,name));
    assert.ok(result.ink.every(line=>line.every(delta=>delta>6)),"Both DDPM sampling paths must be visible across every column of the resize handle");
    assert.deepEqual(await coveredPaths(page),[],"rail controls must leave both curves clear");
  }
  check();
}
