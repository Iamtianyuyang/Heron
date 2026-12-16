import type {TheoryRegion} from "./types";
import {captureQuote,captureRegionAnchors,rangeFromOffsets,rangeOffsets,
  resolveQuoteUnique,visibleText,type TheorySelection} from "./theoryAnchors";

export interface DiffSpan {text:string;changed:boolean;gap?:boolean}
export interface PageDiff {old:DiffSpan[];current:DiffSpan[];limited:boolean}
const split=(s:string)=>s.match(/\s+|\p{Script=Han}|[a-zA-Z]+|\d+|./gu)??[];
function append(parts:DiffSpan[],text:string,changed:boolean){
  if(!text)return;
  const prev=parts.at(-1);
  if(prev && prev.changed===changed)prev.text+=text;
  else parts.push({text,changed});
}
// Compare the actual signs and digits, without folding case, Unicode math
// variants or +/- into each other. Budget is for the selected page only.
export function diffPage(left:string,right:string):PageDiff {
  const out:PageDiff={old:[],current:[],limited:false};
  if(left.length+right.length>140_000){
    out.limited=true;
    append(out.old,left.slice(0,70000),left!==right);
    append(out.current,right.slice(0,70000),left!==right);
    return out;
  }
  const a=split(left), b=split(right);
  let start=0, end=0;
  while(start<a.length&&a[start]===b[start])start++;
  while(end<a.length-start&&end<b.length-start&&a[a.length-end-1]===b[b.length-end-1])end++;
  const n=a.length-start-end,m=b.length-start-end;
  const prefix=a.slice(0,start).join(""),suffix=a.slice(a.length-end).join("");
  append(out.old,prefix,false);append(out.current,prefix,false);
  if((n+1)*(m+1)>2_000_000){
    out.limited=true;
    append(out.old,a.slice(start,a.length-end).join(""),true);
    append(out.current,b.slice(start,b.length-end).join(""),true);
  }else {
    const stride=m+1, common=new Uint16Array((n+1)*stride);
    for(let i=n-1;i>=0;i--)for(let j=m-1;j>=0;j--){
      const k=i*stride+j;
      common[k]=a[start+i]===b[start+j]?common[k+stride+1]+1:Math.max(common[k+stride],common[k+1]);
    }
    let i=0,j=0,removed="",added="";
    const flush=()=>{
      if(!removed&&!added)return;
      if(removed)append(out.old,removed,true);
      else if(left)out.old.push({text:"",changed:true,gap:true});
      if(added)append(out.current,added,true);
      else if(right)out.current.push({text:"",changed:true,gap:true});
      added=removed="";
    };
    while(i<n||j<m){
      const k=i*stride+j;
      if(i<n&&j<m&&a[start+i]===b[start+j]){
        flush();
        append(out.old,a[start+i++],false);append(out.current,b[start+j++],false);
      }else if(i<n&&(j>=m||common[k+stride]>=common[k+1]))removed+=a[start+i++];
      else added+=b[start+j++];
    }
    flush();
  }
  append(out.old,suffix,false);append(out.current,suffix,false);
  return out;
}

export function pageRuns(page:HTMLElement) {
  const runs:{el:HTMLElement;text:string;start:number;end:number}[]=[];
  let start=0;
  for(const el of page.querySelectorAll<HTMLElement>(".pdf-text span:not(.theory-region-mark)")){
    if(el.querySelector("span:not(.theory-region-mark)"))continue;
    const text=(el.textContent??"").trim().replace(/\s+/g," ");
    if(!text)continue;
    const end=start+text.length;
    runs.push({el,text,start,end});
    start=end+1;
  }
  return runs;
}
export function pageTexts(pages:HTMLElement[]) {
  return pages.map(page=>pageRuns(page).map(run=>run.text).join(" "));
}
// Convert the same normalized spans used by diffPage back to in-page
// rectangles. Do not wrap PDF.js nodes or interfere with user selections.
export function changeBoxes(page:HTMLElement,parts:DiffSpan[]){
  const runs=pageRuns(page);
  if(!runs.length)return [];
  const text=runs.map(r=>r.text).join(" ");
  if(text!==parts.map(p=>p.text).join(""))return [];
  const total=parts.reduce((n,p)=>n+(p.changed?p.text.length:0),0);
  if(total>text.length*.4)return [];
  const bounds=page.getBoundingClientRect(),boxes=[];
  let pos=0,index=0;
  for(const part of parts){
    const start=pos;
    pos+=part.text.length;
    if(!part.changed||part.gap||!part.text.trim())continue;
    while(index<runs.length&&runs[index].end<=start)index++;
    for(let k=index;k<runs.length&&runs[k].start<pos;k++){
      const run=runs[k];
      const a=Math.max(start-run.start,0),b=Math.min(pos-run.start,run.text.length);
      const range=run.el.textContent===run.text?rangeFromOffsets(run.el,a,b):null;
      const r=range?range.getBoundingClientRect():run.el.getBoundingClientRect();
      if(!r.width||!r.height)continue;
      boxes.push({left:r.left-bounds.left-1,top:r.top-bounds.top-1,width:r.width+2,height:r.height+2});
      if(boxes.length>=240)return boxes;
    }
  }
  return boxes;
}
export function pagePairs(a:string[],b:string[]) {
  // A unique page prefix can align an appendix after a new page was
  // inserted. Use it only for navigation, compare all text including folios.
  const signature=(s:string,i:number)=>{
    const body=s.endsWith(" "+(i+1))?s.slice(0,s.lastIndexOf(" ")):s;
    return body.slice(0,80);
  };
  const leftKeys=a.map(signature),rightKeys=b.map(signature);
  const singles=(pages:string[])=>{
    const positions=new Map<string,number>();
    pages.forEach((s,i)=>{ if(s)positions.set(s,positions.has(s)?-1:i); });
    return positions;
  };
  const left=singles(leftKeys),right=singles(rightKeys);
  const pairs:{old:number;current:number;same:boolean}[]=[];
  let x=0,y=0;
  const fill=(i:number,j:number)=>{
    while(x<i||y<j){
      const p=x<i?++x:0, q=y<j?++y:0;
      pairs.push({old:p,current:q,same:!!p&&!!q&&!!a[p-1]&&a[p-1]===b[q-1]});
    }
  };
  for(let i=0;i<a.length;i++){
    const j=right.get(leftKeys[i]);
    if(j===undefined||j<y||left.get(leftKeys[i])!==i)continue;
    fill(i,j);
    pairs.push({old:++x,current:++y,same:a[i]===b[j]});
  }
  fill(a.length,b.length);
  return pairs;
}

export function quotePage(container:HTMLElement,card:TheoryRegion){
  if(card.theory.area)return card.theory.area.page;
  const start=resolveQuoteUnique(container,card.theory.start)?.range.startContainer;
  const page=start?.parentElement?.closest<HTMLElement>(".pdf-page");
  return page?Number(page.dataset.page)+1:undefined;
}
export function relocate(old:HTMLElement,current:HTMLElement,card:TheoryRegion):TheorySelection|undefined{
  const from=resolveQuoteUnique(old,card.theory.start),to=resolveQuoteUnique(old,card.theory.end);
  if(!from||!to)return;
  const first=rangeOffsets(old,from.range),last=rangeOffsets(old,to.range);
  if(!first||!last||first.from>last.from||first.to>last.to)return;
  const full=visibleText(old).slice(first.from,last.to);
  if(!full.trim())return;
  const body=visibleText(current);
  const index=body.indexOf(full);
  // Matching only the first and final 60 characters misses a sign change in
  // the middle of an equation. A duplicate span needs a human disambiguation.
  if(index<0||body.indexOf(full,index+1)>=0)return;
  const range=rangeFromOffsets(current,index,index+full.length);
  if(!range)return;
  const quote=captureQuote(current,range),anchors=captureRegionAnchors(current,range);
  if(anchors&&quote)return {quote,...anchors};
}
