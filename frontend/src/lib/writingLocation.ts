import { readTheoryScroll,rememberTheoryScroll } from "./theorySession";
import type { CodeAnchor } from "./types";
import type { QuoteSnapshot } from "./theoryAnchors";
import { resolveCodeRange } from "./codeAnchors";

export type Excerpt={kind:"pdf";page:number;quote:QuoteSnapshot}
  |{kind:"code";start:number;end:number;value:string};
export function paneKey(root:string,doc:string,pane:string,file=""){
  return "writer:"+JSON.stringify([root,doc,pane,file]);
}
export function restorePane(node:HTMLElement|undefined,key:string){
  if(node)node.scrollTop=readTheoryScroll(key)??0;
}
export function storePane(node:HTMLElement|undefined,key:string){
  if(node)rememberTheoryScroll(key,node.scrollTop);
}
export function resolveExcerpt(content:string,excerpt?:Excerpt,link?:CodeAnchor){
  const text=content.replace(/\r\n?/g,"\n");
  if(link){
    const hit=resolveCodeRange(text,link);
    if(hit.status==="stale")return;
    const lines=text.split("\n");
    const lineStart=lines.slice(0,hit.start-1).reduce((sum,l)=>sum+l.length+1,0);
    const lineEnd=lineStart+lines.slice(hit.start-1,hit.end).join("\n").length;
    const first=hit.startColumn??link.startColumn,last=hit.endColumn??link.endColumn;
    if(first!=null&&last!=null){
      const body=text.slice(lineStart,lineEnd);
      const column=first-1;
      const end=last===1?body.length:body.lastIndexOf("\n")+last;
      if(column>=0&&end<=body.length&&column<end&&body.slice(column,end)===link.snippet.replace(/\r\n?/g,"\n"))
        return {start:lineStart+column,end:lineStart+end};
      const value=link.snippet.replace(/\r\n?/g,"\n");
      const at=body.indexOf(value);
      if(value&&at>=0&&body.indexOf(value,at+1)<0)return {start:lineStart+at,end:lineStart+at+value.length};
      if(first>1||last>1)return;
    }
    return {start:lineStart,end:lineEnd};
  }
  if(excerpt?.kind!=="code"||!excerpt.value.trim())return;
  const {start,end,value}=excerpt;
  if(Number.isSafeInteger(start)&&start>=0&&end===start+value.length&&text.slice(start,end)===value)return {start,end};
  const offset=text.indexOf(value);
  if(offset>=0&&text.indexOf(value,offset+1)<0)return {start:offset,end:offset+value.length};
}
// Chromium scrolls rather than moving the caret in a readonly textarea.
// Keep native copy, pointer selection, shortcuts and the actual readonly attribute.
export function moveCaret(text:string, anchor:number, focus:number, key:string, extend=false, edge=false) {
  const start=(at:number)=>at===0?0:text.lastIndexOf("\n",at-1)+1;
  const end=(at:number)=>{const pos=text.indexOf("\n",at);return pos<0?text.length:pos;};
  const low=(at:number)=>/[\uDC00-\uDFFF]/.test(text.charAt(at));
  let pos:number;
  if(key==="Home")pos=edge?0:start(focus);
  else if(key==="End")pos=edge?text.length:end(focus);
  else if(edge)return;
  else if(key==="ArrowRight")pos=!extend&&focus!==anchor?Math.max(focus,anchor):focus+(low(focus+1)?2:1);
  else if(key==="ArrowLeft")pos=!extend&&focus!==anchor?Math.min(focus,anchor):focus-(low(focus-1)?2:1);
  else if(key==="ArrowUp"||key==="ArrowDown"){
    const from=start(focus),column=focus-from;
    if(key==="ArrowUp")pos=from>0?Math.min(from-1,start(from-1)+column):0;
    else {
      const next=end(focus)+1;
      pos=next>text.length?text.length:Math.min(end(next),next+column);
    }
    if(low(pos))pos--;
  }else return;
  pos=Math.max(0,Math.min(text.length,pos));
  return {anchor:extend?anchor:pos,focus:pos};
}
export function fencedCode(text:string){
  let length=3;
  for(const group of text.matchAll(/~{3,}/g))length=Math.max(length,group[0].length+1);
  const fence="~".repeat(length);
  return fence+"\n"+text+"\n"+fence;
}
