import { imageAsset,type Point } from "./writingAssets";

// The same PNG goes into the editable preview and the exported Markdown.
export function drawChart(canvas:HTMLCanvasElement,kind:"line"|"bar",caption:string,points:Point[]){
  const ctx=canvas.getContext("2d");
  if(!ctx||points.length<2)throw new Error("缺少可用的数据。");
  canvas.width=1600;
  canvas.height=840;
  ctx.scale(2,2);
  const w=800,h=420;
  const style=getComputedStyle(document.documentElement);
  const color=(name:string,fallback:string)=>style.getPropertyValue(name).trim()||fallback;
  const ink=color("--ink","#182034"),muted=color("--muted","#677384"),accent=color("--accent","#485aca");
  ctx.fillStyle="#fff";
  ctx.fillRect(0,0,w,h);
  ctx.font="600 19px system-ui";
  ctx.fillStyle=ink;
  ctx.fillText(caption||"图表",32,37,725);
  const values=points.map(p=>p.value);
  let min=Math.min(...values),max=Math.max(...values);
  if(kind==="bar"){min=Math.min(min,0);max=Math.max(max,0);}
  if(min===max){const delta=Math.abs(max)*.1||1;min-=delta;max+=delta;}
  const raw=(max-min)/4;
  const mag=10**Math.floor(Math.log10(raw));
  const tick=([1,2,2.5,5,10].find(n=>n*mag>=raw)??10)*mag;
  if(!Number.isFinite(tick)||tick===0)throw new Error("数值差异过小，请换用合适的单位。");
  min=Math.floor(min/tick)*tick;
  max=Math.ceil(max/tick)*tick;
  const count=Math.round((max-min)/tick);
  if(!Number.isFinite(count)||count<1||count>12)throw new Error("数值范围过大，请先换算单位。");
  const top=84,bottom=345,left=96,right=750;
  const valueAt=(n:number)=>bottom-(n-min)/(max-min)*(bottom-top);
  const step=(right-left)/(points.length-(kind==="line"?1:0));
  const x=(i:number)=>left+step*(i+(kind==="bar"?.5:0));
  ctx.font="15px system-ui";
  ctx.textAlign="right";
  const fmt=(n:number)=>Number(n.toPrecision(5)).toString();
  for(let i=0;i<=count;i++){
    const v=(Math.round(min/tick)+i)*tick;
    const y=valueAt(v);
    ctx.fillStyle=muted;
    ctx.fillText(fmt(v),left-17,y+5,left-29);
    ctx.strokeStyle=color("--line","#dce1ec");
    ctx.lineWidth=1;
    ctx.beginPath();ctx.moveTo(left,y);ctx.lineTo(right,y);ctx.stroke();
  }
  if(min<0&&max>0){
    ctx.strokeStyle=muted;ctx.beginPath();ctx.moveTo(left,valueAt(0));ctx.lineTo(right,valueAt(0));ctx.stroke();
  }
  ctx.lineCap="round";ctx.lineJoin="round";
  ctx.textAlign="center";
  ctx.strokeStyle=accent;
  ctx.lineWidth=2.5;
  if(kind==="line"){
    ctx.beginPath();
    values.forEach((v,i)=>i?ctx.lineTo(x(i),valueAt(v)):ctx.moveTo(x(i),valueAt(v)));
    ctx.stroke();
  }
  const stride=Math.max(1,Math.ceil(points.length/9));
  points.forEach((point,i)=>{
    const px=x(i),py=valueAt(point.value);
    ctx.fillStyle=accent;
    if(kind==="bar"){
      const size=Math.min(72,step*.62);
      ctx.fillRect(px-size/2,py,size,valueAt(0)-py);
    }else{
      ctx.beginPath();ctx.arc(px,py,points.length>28?2:3.5,0,Math.PI*2);ctx.fill();
    }
    if(i%stride===0){
      ctx.fillStyle=muted;
      const label=Array.from(point.name);
      ctx.fillText(label.length>9?label.slice(0,8).join("")+"…":point.name,px,bottom+43,
        Math.min(71,stride*step*.91));
    }
    if(points.length<=10){
      ctx.fillStyle=ink;
      ctx.fillText(fmt(point.value),px,kind==="bar"&&point.value<0?py+17:py-13,Math.min(68,step*.9));
    }
  });
}
export async function chartImage(canvas:HTMLCanvasElement){
  const blob=await new Promise<Blob|null>(resolve=>canvas.toBlob(resolve,"image/png"));
  if(!blob)throw new Error("无法创建图表附件。");
  return imageAsset(await blob.arrayBuffer());
}
