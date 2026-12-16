import type { Bridge, CodeSelection, ProjectInfo, TheoryLinksFile } from "./types";
import { recoveredPosition, recommendedPosition, rememberRecommendation } from "./researchPins";
import type { ReadingPin } from "./theorySession";
import { resumeRange, lineMatches, type Revision } from "./researchHistory";
import { resolveCodeRange } from "./resolveCodeRange";
import { isCodePath } from "./codeRoots";
import { extensionOf } from "./files";
import { sourceChanges } from "./sourceChanges";
import {expandDependencies} from "./implementationDependencies";

// The saved range can still be precise while the original link is under
// review. This visual aid is not a persistent or editable code anchor.
export interface SavedOutline {
  paper:string;card:string;link:string;path:string;
  start:number;end:number;snippet:string;
}
export interface Suggestion extends ReadingPin {path:string;id:string;recovered?:boolean}
export const chooseReturn=(manual?:ReadingPin|null,hint?:Suggestion|null)=>manual??hint??undefined;

// A paper block may connect to several functions in the same file. A link
// highlighted when the card was opened may be unrelated to the cursor now.
export function snapshotTargets(file:TheoryLinksFile, card:string, path:string, content:string, history:Revision[]) {
  if (!card || !path || !content) return [];
  const save=history.find(r=>r.path===path && r.status==="saved" && r.kind==="save" && r.after===content);
  const choices:{id:string;symbol?:string;start:number;end:number}[]=[];
  for (const l of file.links) {
    if(l.regionId!==card || l.code.path!==path || l.muted) continue;
    let range;
    // The saved change can invalidate the old snippet. Only reuse its post-
    // edit range if the same anchor still identifies the original change.
    if (save?.range && save.link===l.id && save.card===card && recommendPosition(save,file)?.link===l.id) {
      const old=resolveCodeRange(save.before,l.code);
      const after=savedRange(save.before,save.after,old.start,old.end);
      if (after.start===save.range.start && after.end===save.range.end) range=after;
    }
    if (!range) {
      const loc=resolveCodeRange(content,l.code);
      if (loc.status==="stale") continue;
      range=loc;
    }
    choices.push({id:l.id,symbol:l.code.symbol??undefined,start:range.start,end:range.end});
  }
  return choices;
}

export function snapshotDefault(choices:{id:string;start:number;end:number}[],line:number,highlighted?:string) {
  const at=choices.filter(c=>c.start<=line && c.end>=line);
  if (at.length===1) return at[0].id;
  if (at.length>1) return "";
  return choices.length===1 && choices[0].id===highlighted ? highlighted : "";
}

// A save spanning multiple possible explanations must never replace a pin.
export function recommendPosition(row:Revision,file:TheoryLinksFile):Suggestion|undefined{
  if (!row.paper || !row.line) return;
  const span=sourceChanges(row.before,row.after);
  const delta=span.end-span.oldEnd;
  const changed=span.deleted.length+span.inserted.length>0;
  const cards=new Set(file.regions.filter(r=>r.theory.path===row.paper&&!r.muted&&r.review==="confirmed").map(r=>r.id));
  const options=file.links.filter(l=>{
    if (!l.regionId||!cards.has(l.regionId)||l.code.path!==row.path||l.muted||l.role!=="implements"||l.review!=="confirmed")return false;
    const range=resolveCodeRange(row.before,l.code);
    if(range.status==="stale" || range.start>row.line || range.end+delta<row.line)return false;
    if(!changed)return true;
    if(span.first<range.start || span.oldEnd>range.end)return false;
    // A pure insertion on an outer boundary could belong to the next block.
    return span.deleted.length>0 || (span.first>range.start && span.first<=range.end);
  });
  if (options.length!==1) return;
  return {card:options[0].regionId!,link:options[0].id,path:row.path,id:row.id};
}
const PREFIX="heron.suggested-pin:";
export async function saveSuggestion(root:string,paper:string,s:Suggestion){
  const key=root+"::"+paper;
  await rememberRecommendation(root,paper,s);
  try { window.localStorage.setItem(PREFIX+key,JSON.stringify(s)); }
  catch { /* Local profile may block localStorage. */ }
  if(typeof window!=="undefined")window.dispatchEvent(new CustomEvent("heron:suggested-pin",{detail:key}));
}
export function readSuggestion(key:string):Suggestion|undefined{
  const saved=recoveredPosition(key)??recommendedPosition(key);
  if (saved) return saved;
  try {
    const s=JSON.parse(window.localStorage.getItem(PREFIX+key)??"null");
    if(s&&[s.path,s.id,s.card,s.link].every(v=>typeof v==="string"&&v.length>0))
      return {path:s.path,id:s.id,card:s.card,link:s.link};
  } catch { /* Unavailable or malformed profile storage. */ }
}

export function savedRange(before:string,after:string,start:number,end:number) {
  const span=sourceChanges(before,after);
  return {start,end:end+span.end-span.oldEnd};
}

export function restoredSelection(row:Revision,path:string,current:string,start:number,end:number,first:number):CodeSelection|undefined{
  const sel=row.selection;
  if (!sel||sel.path!==row.path||!sel.startColumn||!sel.endColumn||sel.startLine<start||sel.endLine>end||sel.endLine<sel.startLine) return;
  const from=sel.startLine+first-start,to=sel.endLine+first-start;
  const lines=current.split(/\r?\n/);
  if (from<1||to>lines.length||sel.startColumn<1||sel.endColumn<1||
    sel.startColumn>lines[from-1].length+1||sel.endColumn>lines[to-1].length+1) return;
  const body=lines.slice(from-1,to);
  body[body.length-1]=body.at(-1)!.slice(0,sel.endColumn-1);
  body[0]=body[0].slice(sel.startColumn-1);
  if(body.join("\n")!==sel.text.replace(/\r\n?/g,"\n"))return;
  return {...sel,path,startLine:from,endLine:to};
}

export interface MovedChoice {path:string;line:number;exact:boolean}
export async function findMovedSource(bridge:Bridge,project:ProjectInfo,row:Revision,start:number,end:number,valid:()=>boolean) {
  const tree=await bridge.getProjectTree();
  let complete=!tree.truncated;
  const choices:MovedChoice[]=[];
  const needle=row.after.split(/\r?\n/).slice(start-1,end).join("\n");
  const paths=tree.entries.filter(e=>e.kind==="file"&&e.path!==row.path&&isCodePath(e.path,project.codeRoots)&&
    extensionOf(e.path)===extensionOf(row.path));
  let budget=12*1024*1024, count=0;
  for (const file of paths) {
    if(!valid()) return {unique:false,choices:[],complete:false};
    if (count>=80||choices.length>=20) {complete=false;break;}
    if (file.size && file.size>budget) {complete=false;continue;}
    try {
      count++;
      const {content}=await bridge.readProjectFile(file.path);
      budget-=file.size??content.length;
      if (content===row.after) choices.push({path:file.path,line:start,exact:true});
      else if (needle.trim().length>=12)
        for(const line of lineMatches(content,needle).slice(0,20-choices.length)) choices.push({path:file.path,line,exact:false});
    }catch{complete=false;}
  }
  return {choices,unique:complete&&choices.length===1&&choices[0].exact,complete};
}

interface Dependency { path?:string;name:string;beforeLine:number;afterLine:number;original:string;latest:string }
interface Review { location:ReturnType<typeof resumeRange>; dependency?:Dependency; warning?:string }
export async function reviewResume(bridge:Bridge,row:Revision,current:string,start:number,end:number,currentPath=row.path):Promise<Review>{
  const location=resumeRange(row.after,current,start,end);
  const ext=extensionOf(row.path);
  if ((row.after===current&&!row.snapshot) || !bridge.inspectImplementation || !/^(pyi?|c|cc|cpp|cxx|h|hpp|cu|cuh)$/.test(ext)
    || location.status==="ambiguous" || location.status==="unknown") return {location};
  try {
    const [old,now]=await Promise.all([
      bridge.inspectImplementation(ext,row.after,start,end,1),
      bridge.inspectImplementation(ext,current,location.line,location.line+location.latest.split("\n").length-1,1),
    ]);
    if (!old[0]||!now[0]) throw new Error("missing root");
    if (old[0].fingerprint!==now[0].fingerprint) return {location:{...location,status:"changed",matches:[]}};
    const located={...location,status:"located" as const};
    const priorFiles=new Map<string,string>(),newFiles=new Map<string,string>();
    const [left,right]=row.snapshot?await Promise.all([
      expandDependencies(bridge,row.path,old,1,{snapshot:row.snapshot,files:priorFiles}),
      expandDependencies(bridge,currentPath,now,1,{files:newFiles}),
    ]):[old,now];
    const remaining=new Map(right.slice(1).map(part=>[part.name,part]));
    for(const before of left.slice(1)){
      const after=remaining.get(before.name);
      if(!after) return {location:located,warning:"已无法定位直接调用 "+before.name+"，请复核。"};
      remaining.delete(before.name);
      if(before.fingerprint===after.fingerprint) continue;
      return {location:located,dependency:{
        path:after.path,name:before.name,beforeLine:before.start,afterLine:after.start,
        original:(before.path?priorFiles.get(before.path)!:row.after).split(/\r?\n/).slice(before.start-1,before.end).join("\n"),
        latest:(after.path?newFiles.get(after.path)!:current).split(/\r?\n/).slice(after.start-1,after.end).join("\n"),
      }};
    }
    return {location:located,warning:remaining.size?"新增可定位的调用，请复核。":undefined};
  }catch{
    return {location,warning:"本次仅能比较代码文本，直接调用待复核。"};
  }
}
