import type { ProjectSnapshot,TheoryLinksView,TheoryRegion } from "./types";
import type { Paper } from "./paperLibrary";
import { canShare,cardCopy,compareCopies,replaceText,type CardCopy } from "./cardSharing";
import { localResearch } from "./researchStore";
import { saveTheoryRegistry } from "./theoryRegistrySave";
import { libraryLocation } from "./paperAdaptation";

export type FollowMode="review"|"follow"|"pin";
export type Modes=Record<string,FollowMode>;
export interface PaperTitle {name:string;title:string;path:string;id:string}
const copiesKey=(root:string,id:string)=>["library-copies",root,id];
const modesKey=(root:string,id:string)=>["card-mode",root,id];
const historyKey=(root:string,id:string,card:string)=>["card-history",root,id,card,new Date().toISOString(),crypto.randomUUID()];

export function modeFor(modes:Modes|undefined,id:string):FollowMode {
  const mode=modes&&Object.hasOwn(modes,id)&&modes[id];
  return mode==="follow"||mode==="pin"?mode:"review";
}
export function readModes(root:string,id:string){
  return localResearch.get<Modes>("study",modesKey(root,id));
}
export async function recordMode(root:string,id:string,old:Modes|undefined,changes:Modes){
  const next={...old,...changes};
  if(!await localResearch.putIfCurrent("study",modesKey(root,id),old,next))
    throw new Error("共享设置已变，请重新打开后核对。");
  window.dispatchEvent(new Event("heron:library-updated"));
  return next;
}
export async function rememberCopies(root:string,p:Paper,cards:TheoryRegion[],
  expected?:{before:Record<string,CardCopy>|undefined}){
  const key=copiesKey(root,p.id);
  const before=expected ? expected.before : await localResearch.get<Record<string,CardCopy>>("study",key);
  const next={...before,...Object.fromEntries(cards.map(c=>[c.id,cardCopy(c)]))};
  if(!await localResearch.putIfCurrent("study",key,before,next))
    throw new Error("共享基准已变。请重新对照项目卡片。");
  window.dispatchEvent(new Event("heron:library-updated"));
}

export function changePlan(p:Paper,root:string,view:TheoryLinksView,base:Record<string,CardCopy>,modes:Modes|undefined) {
  const changes=compareCopies(p,root,libraryLocation(p.id),view,base)
    .filter(pair=>!pair.master.muted && modeFor(modes,pair.master.id)!=="pin");
  const ready=changes.filter(({state,master,copy})=>state==="论文库已更新" && modeFor(modes,master.id)==="follow" &&
    master.review==="confirmed" && copy.review==="confirmed");
  return {changes,ready};
}
export async function checkSharedCards(root:string,digest:string,view:TheoryLinksView,
  valid:()=>boolean,opening:boolean) {
  const key=copiesKey(root,digest);
  const base=await localResearch.get<Record<string,CardCopy>>("study",key);
  if(!base||!Object.keys(base).length||!valid())return 0;
  const p=await localResearch.get<Paper>("library",digest);
  const modes=await readModes(root,digest);
  if(!p||p.id!==digest||!valid())return 0;
  const {changes,ready}=changePlan(p,root,view,base,modes);
  if(!opening||!ready.length)return changes.length;
  let regions=view.file.regions;
  for(const {master,copy} of ready){
    if(!valid())return changes.length;
    await localResearch.put("study",historyKey(root,p.id,master.id),
      {project:cardCopy(copy),library:cardCopy(master),direction:"follow"});
    regions=replaceText(regions,master);
  }
  const [fresh,freshModes,freshBase]=await Promise.all([
    localResearch.get<Paper>("library",digest),readModes(root,digest),
    localResearch.get<Record<string,CardCopy>>("study",key)
  ]);
  if(!valid()||JSON.stringify(fresh?.cards)!==JSON.stringify(p.cards)||JSON.stringify(fresh?.scope)!==JSON.stringify(p.scope)||
    JSON.stringify(modes)!==JSON.stringify(freshModes)||JSON.stringify(base)!==JSON.stringify(freshBase))return changes.length;
  if(!await saveTheoryRegistry({...view.file,regions},root,view))return changes.length;
  const next={...base,...Object.fromEntries(ready.map(({master})=>[master.id,cardCopy(master)]))};
  if(!await localResearch.putIfCurrent("study",key,base,next))throw new Error("共享基准已变。");
  return changes.length-ready.length;
}

// Fork only the reference to a paper and its last common card text.
// Never copy permissions, drafts, implementation notes or the history ledger.
export function inheritedCopies(p:Paper,root:string,to:string,base:Record<string,CardCopy>,
  modes:Modes|undefined,snapshot?:ProjectSnapshot) {
  if(snapshot&&snapshot.files[libraryLocation(p.id)]!==p.id)return;
  const entries=p.cards.filter(c=>!c.muted && Object.hasOwn(base,c.id)&&canShare(p,c.id,root)&&canShare(p,c.id,to));
  if(!entries.length)return;
  const links=Object.fromEntries(entries.map(c=>[c.id,base[c.id]]));
  const prefs=Object.fromEntries(entries.map(c=>{
    const mode=modeFor(modes,c.id);
    return [c.id,snapshot&&mode==="follow"?"review":mode];
  }));
  return {links,prefs};
}
export async function inheritPaperCopies(root:string,to:string,snapshot?:ProjectSnapshot) {
  if(!root||!to||root===to)throw new Error("无法确认研究副本的位置。");
  const range=IDBKeyRange.bound(["paper-title",root],["paper-title",root,[]]);
  const titles=await localResearch.list<PaperTitle>("study",range);
  for(const t of titles){
    if(!/^[a-f0-9]{64}$/.test(t.id)||t.path!==libraryLocation(t.id))continue;
    const paper=await localResearch.get<Paper>("library",t.id);
    const base=await localResearch.get<Record<string,CardCopy>>("study",copiesKey(root,t.id));
    if(!paper||paper.id!==t.id||!base)continue;
    const selected=inheritedCopies(paper,root,to,base,await readModes(root,t.id),snapshot);
    if(!selected)continue;
    for(const [key,value] of [[["paper-title",to,t.path],t],[copiesKey(to,t.id),selected.links],[modesKey(to,t.id),selected.prefs]] as const) {
      if(!await localResearch.putIfCurrent<unknown>("study",[...key],undefined,value))
        throw new Error("副本已有本机共享信息，未覆盖。");
    }
  }
}

