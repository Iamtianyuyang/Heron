import {isCodePath} from "./codeRoots";
import {pageRuns} from "./editionDiff";
import {editableText} from "./projectText";
import {rangeFromOffsets,visibleText} from "./theoryAnchors";
import {termOffsets} from "./symbolUsage";
import {snapshotHash} from "./projectSnapshot";
import type {Bridge,CodeSelection,ProjectInfo} from "./types";

type Excerpt={before:string;token:string;after:string};
export type PaperOccurrence=Excerpt&{page:number;at:number;digest?:string};
export type SourceOccurrence=Excerpt&{selection:CodeSelection;basis:string};
const excerpt=(text:string,at:number,token:string):Excerpt=>({
  before:text.slice(Math.max(0,at-50),at),token,after:text.slice(at+token.length,at+token.length+65)
});

function surface(node:HTMLElement){
  if(!node.classList.contains("pdf-page"))return {text:visibleText(node),runs:[]};
  const runs=pageRuns(node);
  return {text:runs.map(run=>run.text).join(" "),runs};
}
function pages(root:HTMLElement){
  if(root.matches(".doc-markdown"))return [root];
  if(!root.closest(".pdf-reader[data-text-ready=true]"))throw new Error("论文文字层还没就绪，请稍后重试。");
  return Array.from(root.querySelectorAll<HTMLElement>(".pdf-page"));
}
export function scanPaper(root:HTMLElement,token:string,limit=5000){
  const hits:PaperOccurrence[]=[];
  const digest=root.closest<HTMLElement>(".pdf-reader")?.dataset.digest;
  let readable=0;
  const sheets=pages(root);
  for(const [index,sheet] of sheets.entries()){
    const {text}=surface(sheet);
    if(text.trim())readable++;
    for(const at of termOffsets(text,token)){
      if(hits.length>=limit)return {hits,truncated:true,readable,total:sheets.length};
      hits.push({...excerpt(text,at,token),at,page:index+1,digest});
    }
  }
  return {hits,truncated:false,readable,total:sheets.length};
}

// Compare the exact occurrence again when the result is opened. No automatic
// fallback to a nearby word or to another revision of the same paper.
export function occurrenceRange(root:HTMLElement,hit:PaperOccurrence){
  if(root.closest<HTMLElement>(".pdf-reader")?.dataset.digest!==hit.digest)return;
  const page=pages(root)[hit.page-1];
  if(!page)return;
  const {text,runs}=surface(page);
  const first=hit.at,last=hit.at+hit.token.length;
  const from=first-hit.before.length;
  if(from<0||text.slice(from,last+hit.after.length)!==hit.before+hit.token+hit.after)return;
  if(!runs.length)return rangeFromOffsets(page,first,last)??undefined;
  // PDF.js separates styled runs. Use the same space folding as pageRuns.
  const start=runs.find(r=>r.start<=first&&r.end>first);
  const end=runs.find(r=>r.start<last&&r.end>=last);
  if(!start||!end)return;
  const offset=(element:HTMLElement,position:number)=>{
    const raw=visibleText(element);
    const trim=raw.length-raw.trimStart().length;
    let i=trim;
    while(position-->0&&i<raw.length){
      if(/\s/.test(raw[i]))while(i<raw.length&&/\s/.test(raw[i]))i++;
      else i++;
    }
    return i;
  };
  const a=offset(start.el,first-start.start),b=offset(end.el,last-end.start);
  if(start===end)return rangeFromOffsets(start.el,a,b)??undefined;
  const left=rangeFromOffsets(start.el,a,visibleText(start.el).length);
  const right=rangeFromOffsets(end.el,0,b);
  if(left&&right){
    left.setEnd(right.endContainer,right.endOffset);
    return left;
  }
}

export function* sourceHits(path:string,content:string,token:string,basis:string){
  let line=0;
  for(const row of content.split(/\r\n?|\n/)){
    line++;
    for(const at of termOffsets(row,token)){
      yield {...excerpt(row,at,token),basis,selection:{path,startLine:line,endLine:line,
        startColumn:at+1,endColumn:at+token.length+1,text:token}};
    }
  }
}
export type SourceReport={hits:SourceOccurrence[];examined:number;omitted:number;treeLimited:boolean;truncated:boolean};
type Reader=Pick<Bridge,"getOpenProject"|"getProjectTree"|"readProjectFile">;

export async function scanSources(bridge:Reader,project:ProjectInfo,token:string,
  dirty:(path:string)=>boolean,current:()=>boolean,onProgress:(count:number,total:number)=>void,
  priority:string[]=[],limit=5000){
  const active=async()=>{
    if(!current()||(await bridge.getOpenProject())?.root!==project.root||!current())
      throw new Error("检索已取消或项目已切换。");
  };
  await active();
  const tree=await bridge.getProjectTree();
  const result:SourceReport={hits:[],examined:0,omitted:0,treeLimited:tree.truncated,truncated:false};
  const top=new Set(priority);
  const files=tree.entries.filter(e=>e.kind==="file"&&isCodePath(e.path,project.codeRoots)&&editableText(e.path)&&
    !e.path.split("/").some(part=>part.startsWith("."))&&
    !/(?:^|\/)(?:papers|theory|node_modules|target|vendor|__pycache__)\//i.test(e.path)&&
    /\.(?:pyi?|c|cc|cpp|cxx|h|hpp|cu|cuh|go|rs|tsx?|jsx?|css|html|sql|sh|ps1|bat)$/i.test(e.path))
    .sort((a,b)=>Number(top.has(b.path))-Number(top.has(a.path)));
  for(const [index,file] of files.entries()){
    if(!current())throw new Error("检索已取消。");
    onProgress(index,files.length);
    if((file.size??0)>1048576||dirty(file.path)){result.omitted++;continue;}
    await active();
    let text:string;
    try{text=(await bridge.readProjectFile(file.path)).content;}
    catch{result.omitted++;continue;}
    if(text.length>1048576||dirty(file.path)||text.includes("\0")){result.omitted++;continue;}
    result.examined++;
    if(!text.includes(token))continue;
    const hash=await snapshotHash(text);
    for(const hit of sourceHits(file.path,text,token,hash)){
      if(result.hits.length===limit){result.truncated=true;break;}
      result.hits.push(hit);
    }
    if(result.truncated)break;
  }
  await active();
  return result;
}
export async function currentSelection(bridge:Reader,root:string,hit:SourceOccurrence,dirty:(path:string)=>boolean){
  const {path}=hit.selection;
  if((await bridge.getOpenProject())?.root!==root||dirty(path))return;
  const {content}=await bridge.readProjectFile(path);
  if((await snapshotHash(content))!==hit.basis||(await bridge.getOpenProject())?.root!==root||dirty(path))return;
  return hit.selection;
}
