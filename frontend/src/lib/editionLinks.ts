import { cardCopy,canShare,differs,type CardCopy } from "./cardSharing";
import { libraryLocation } from "./paperAdaptation";
import { sameCardLocation,type Paper } from "./paperLibrary";
import type { TheoryLinksView,TheoryRegion } from "./types";

export interface EditionEvent {
  time:string;
  paper:string;
  card:string;
  other?:string;
  action:"共享解释"|"迁入副本"|"独立保留"|"原文缺失"|"编辑"|"同步解释";
  prior?:CardCopy;
  next?:CardCopy;
}
interface EditionCard {paper:Paper;card:TheoryRegion}
const key=(paper:string,id:string)=>JSON.stringify([paper,id]);
const permissions=(paper:Paper,id:string)=>JSON.stringify(paper.scope?.[id]?.slice().sort()??null);

function sharedEdges(library:Paper[]){
  const cards=new Map<string,EditionCard>();
  for(const p of library)for(const card of p.cards)if(!card.muted)cards.set(key(p.id,card.id),{paper:p,card});
  const edges=[];
  for(const entry of cards.values()){
    const {paper,card}=entry;
    const origin=paper.origins?.[card.id];
    if(!origin?.shared || origin.paper===paper.id)continue;
    const parent=cards.get(key(origin.paper,origin.card));
    if(parent)edges.push({parent,child:entry});
  }
  return edges;
}
export function relatedExplanations(library:Paper[],paper:string,card:string) {
  const edges=sharedEdges(library);
  const queue=[key(paper,card)];
  const found=new Map<string,EditionCard>();
  for(const id of queue){
    for(const {parent,child} of edges){
      const from=key(parent.paper.id,parent.card.id);
      const to=key(child.paper.id,child.card.id);
      if(id!==from && id!==to)continue;
      const target=id===from?to:from;
      if(target===queue[0]||found.has(target))continue;
      found.set(target,id===from?child:parent);
      queue.push(target);
    }
  }
  return [...found.values()];
}
export function migratedPaper(old:Paper,next:Paper,source:TheoryRegion,copy:TheoryRegion,
  options:{shared:boolean; translated:boolean; route:"quote"|"selection"|"area"},time:string){
  if(old.id===next.id||source.muted||!old.cards.some(c=>c.id===source.id) ||
    next.cards.some(c=>c.id===copy.id)||Object.values(next.origins??{}).some(o=>o.paper===old.id&&o.card===source.id))
    throw new Error("这张卡片已迁入或原文已改变。");
  if(options.shared&&differs(source,copy))throw new Error("两版解释不同，请先明确采用的内容。");
  const origin={paper:old.id,card:source.id,version:source.updatedAt,checked:time,...options};
  const origins={...next.origins,[copy.id]:origin};
  const scope={...next.scope};
  if(old.scope?.[source.id])scope[copy.id]=[...old.scope[source.id]];
  const missing=next.missing?.filter(gap=>gap.paper!==old.id||gap.card!==source.id);
  return {...next,cards:[...next.cards,copy],scope,origins,missing};
}

export function planEditions(library:Paper[],next:Paper,time:string){
  const prior=library.find(p=>p.id===next.id);
  if(!prior)throw new Error("请重新打开论文库。");
  const writes=new Map<string,Paper>([[next.id,next]]);
  const events:EditionEvent[]=[];
  const id=next.id;
  const remember=(card:string,action:EditionEvent["action"],other?:string,old?:TheoryRegion,current?:TheoryRegion)=>{
    events.push({time,paper:id,card,action,other,prior:old&&cardCopy(old),next:current&&cardCopy(current)});
  };
  for(const gap of next.missing??[])if(!prior.missing?.some(g=>g.paper===gap.paper&&g.card===gap.card))
    remember(gap.card,"原文缺失",gap.paper);
  for(const card of next.cards){
    const origin=next.origins?.[card.id],old=prior.origins?.[card.id];
    if(origin&&!old)remember(card.id,origin.shared?"共享解释":"迁入副本",origin.paper,undefined,card);
    else if(old?.shared&&!origin?.shared)remember(card.id,"独立保留",old.paper,card);
  }

  const current=(p:Paper)=>writes.get(p.id)??p;
  const fresh=(item:EditionCard)=>current(item.paper).cards.find(c=>c.id===item.card.id&&!c.muted);
  // A location or permission edit is specific to one edition. Sever that
  // edge before text propagation, even when both edits are in one save.
  for(const {child,parent} of sharedEdges(library)){
    const left=fresh(parent),right=fresh(child);
    const p=current(child.paper);
    const from=p.origins?.[child.card.id];
    if(!from?.shared)continue;
    if(left&&right&&sameCardLocation(parent.card,left)&&sameCardLocation(child.card,right)&&
       permissions(current(parent.paper),left.id)===permissions(p,right.id))continue;
    writes.set(p.id,{...p,origins:{...p.origins,[child.card.id]:{...from,shared:false,checked:time}}});
    events.push({time,paper:p.id,card:child.card.id,other:parent.paper.id,action:"独立保留",prior:cardCopy(child.card)});
  }

  for(const c of next.cards){
    const old=prior.cards.find(candidate=>candidate.id===c.id);
    if(!old||c.muted||!differs(old,c))continue;
    const other=relatedExplanations(library.map(current),id,c.id);
    if(other.length || next.origins?.[c.id])remember(c.id,"编辑",next.origins?.[c.id]?.paper,old,c);
    for(const target of other){
      const p=current(target.paper);
      const t=target.card;
      if(differs(t,old)||permissions(p,t.id)!==permissions(next,c.id))
        throw new Error("关联解释已经分开修改，请独立保留后再编辑。");
      const updated={...t,label:c.label,summary:c.summary,updatedAt:time};
      writes.set(p.id,{...p,cards:p.cards.map(row=>row.id===t.id?updated:row)});
      events.push({time,paper:p.id,card:t.id,other:id,action:"同步解释",prior:cardCopy(t),next:cardCopy(updated)});
    }
  }
  return {writes:[...writes.values()],events};
}

// Never search project folders or use cross-project code to populate the panel.
export function affectedImplementations(old:Paper,root:string,view:TheoryLinksView){
  if(view.skippedRecords || view.warnings.length)return [];
  const path=libraryLocation(old.id);
  const allowed=old.cards.filter(c=>!c.muted&&canShare(old,c.id,root)&&
    view.file.regions.some(r=>r.id===c.id&&!r.muted&&r.theory.path===path&&sameCardLocation(c,r)));
  const ids=new Set(allowed.map(c=>c.id));
  return view.file.links.filter(l=>l.regionId&&ids.has(l.regionId)&&l.role==="implements"&&!l.muted&&
    l.review==="confirmed"&&l.theory.path===path).map(l=>({
      card:l.regionId!,path:l.code.path,start:l.code.start,end:l.code.end,id:l.id
    }));
}
