import { sameCardLocation, type Paper } from "./paperLibrary";
import { canShare } from "./cardSharing";
import { localResearch } from "./researchStore";
import { codeAnchorFromSelection, resolveCodeRange } from "./codeAnchors";
import { addCodeBlock,connectBlocks } from "./blockMap";
import type { TheoryLink, TheoryLinksView, TheoryRegion } from "./types";

export interface PriorImplementation {
  current:TheoryRegion;
  previous:TheoryRegion;
  oldDigest:string;
  digest:string;
  oldEdition:string;
  edition:string;
  links:TheoryLink[];
}
export interface Adaptation {
  base:string; text:string; updated:string;
  created?:{path:string;start:number;end:number};
}
export const libraryLocation=(id:string)=>"papers/paper-"+id.slice(0,16)+".pdf";

// A library relationship alone must not expose another project's source.
// Only previously confirmed links to this project's own copy are eligible.
export function identifyPrior(root:string,view:TheoryLinksView,current:TheoryRegion,p:Paper,old:Paper) {
  const origin=p.origins?.[current.id];
  if(!origin||p.id===old.id||origin.paper!==old.id||current.muted||
    current.theory.path!==libraryLocation(p.id)||!canShare(p,current.id,root)||!canShare(old,origin.card,root))return;
  const master=p.cards.find(c=>c.id===current.id&&!c.muted);
  const from=old.cards.find(c=>c.id===origin.card&&!c.muted);
  const previous=view.file.regions.find(c=>c.id===origin.card&&!c.muted&&c.theory.path===libraryLocation(old.id));
  if(!master || !previous || !from || !sameCardLocation(master,current) || !sameCardLocation(previous,from))return;
  const links=view.file.links.filter(l=>l.regionId===previous.id&&l.role==="implements"&&!l.muted&&
    l.theory.path===previous.theory.path&&l.review==="confirmed"&&l.code.snippet.trim());
  if(!links.length)return;
  return {current,previous,digest:p.id,oldDigest:old.id,oldEdition:old.edition||"v1",edition:p.edition||"新版",links};
}

export async function findPrior(root:string,view:TheoryLinksView,current:TheoryRegion,digest:string):Promise<PriorImplementation|undefined> {
  if(!/^[a-f0-9]{64}$/.test(digest)||current.theory.path!==libraryLocation(digest))return;
  const p=await localResearch.get<Paper>("library",digest);
  const origin=p?.origins?.[current.id];
  if(!origin || !p || p.id!==digest)return;
  const old=await localResearch.get<Paper>("library",origin.paper);
  if(old)return identifyPrior(root,view,current,p,old);
}
export const adaptationKey=(root:string,p:PriorImplementation,link:TheoryLink)=>
  ["paper-adaptation",root,p.digest,p.current.id,p.current.theory.start.hash,p.current.theory.end.hash,
   p.oldDigest,p.previous.id,link.id,link.code.path,link.code.hash];

export function replaceImplementation(source:string,link:TheoryLink,draft:string) {
  const code=link.code;
  const loc=resolveCodeRange(source,code);
  if(loc.status==="stale")throw new Error("旧实现已改变。请先复核原来的连线。");
  const lines=source.split(/\r?\n/);
  const first=loc.start-1;
  const full=lines.slice(first,loc.end).join("\n");
  const from=loc.startColumn??code.startColumn??1;
  const to=loc.endColumn??code.endColumn;
  const piece=code.startColumn!=null && to!=null && full!==code.snippet.replace(/\r\n?/g,"\n");
  if(piece&&loc.start!==loc.end)throw new Error("跨行局部选择请先在工作区圈出完整函数。");
  const base=piece?full.slice(from-1,to-1):full;
  if(base!==code.snippet.replace(/\r\n?/g,"\n") || loc.end-loc.start!==code.end-code.start)
    throw new Error("不能确认旧版摘录的完整范围。请先复核原来的连线。");
  const text=draft.replace(/\r\n?/g,"\n");
  if(!text.trim()||text.endsWith("\n")||new TextEncoder().encode(text).length>4000)
    throw new Error("请保留非空实现，去掉结尾空行，并将草稿控制在 4000 字节内。");
  if(piece&&text.includes("\n"))throw new Error("变量或子表达式请在单行内修改。");
  const replacement=piece?full.slice(0,from-1)+text+full.slice(to-1):text;
  const body=replacement.split("\n");
  lines.splice(first,loc.end-first,...body);
  const lineEnd=source.includes("\r\n")?"\r\n":"\n";
  if(source.replace(/\r\n/g,"").includes("\r") || lineEnd==="\r\n"&&source.replace(/\r\n/g,"").includes("\n"))
    throw new Error("旧文件混用了换行符，请手动建立副本。");
  return {source:lines.join(lineEnd),start:loc.start,end:first+body.length,
    startColumn:piece?from:undefined,endColumn:piece?from+text.length:undefined,text};
}

export async function attachAdaptation(view:TheoryLinksView,prior:PriorImplementation,link:TheoryLink,
  copy:NonNullable<Adaptation["created"]>,text:string,original:string,copySource:string){
  const target=view.file.regions.find(c=>c.id===prior.current.id&&!c.muted);
  const previous=view.file.regions.find(c=>c.id===prior.previous.id&&!c.muted);
  const now=view.file.links.find(l=>l.id===link.id);
  if(view.warnings.length||view.skippedRecords||!target||!previous||
    JSON.stringify(target.theory)!==JSON.stringify(prior.current.theory)||
    JSON.stringify(previous.theory)!==JSON.stringify(prior.previous.theory)||
    !now||now.review!=="confirmed"||now.muted||now.regionId!==previous.id||now.role!=="implements"||
    JSON.stringify(now.code)!==JSON.stringify(link.code))
    throw new Error("论文位置或原连线已改变，请重新核对。");
  const change=replaceImplementation(original,link,text);
  if(change.source!==copySource||change.start!==copy.start||change.end!==copy.end||copy.path===link.code.path)
    throw new Error("项目源码或新文件已变动，请手动核对后连线。");
  const code=await codeAnchorFromSelection({path:copy.path,startLine:copy.start,endLine:copy.end,
    startColumn:change.startColumn,endColumn:change.endColumn,text:change.text});
  const added=addCodeBlock({...view.file,schema:Math.max(4,view.file.schema)},code);
  return connectBlocks(added.file,{side:"theory",id:target.id},{side:"code",id:added.block.id});
}

