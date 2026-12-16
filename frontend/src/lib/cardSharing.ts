import { sameCardLocation, type Paper } from "./paperLibrary";
import type { TheoryLinksView, TheoryRegion } from "./types";

export function canShare(p: Paper,id: string,root?: string) {
  const paths = p.scope?.[id];
  return !paths || !!root && paths.includes(root);
}
export function changeScope(p: Paper,id:string,mode:string,root?:string) {
  const scope = {...p.scope};
  if (mode === "keep") return scope;
  if (mode === "ask") delete scope[id];
  else if (mode === "private") scope[id]=[];
  else if (mode === "project" && root) scope[id]=[root];
  else if (mode === "add" && root) scope[id]=[...new Set([...(scope[id]??[]),root])];
  else if (mode === "remove" && root && scope[id]) scope[id]=scope[id].filter(r=>r!==root);
  else throw new Error("请先选择共享项目。");
  return scope;
}

export interface CardCopy {
  label:string; summary:string; updatedAt:string;
}
export function cardCopy(card:TheoryRegion):CardCopy {
  return {label:card.label,summary:card.summary,updatedAt:card.updatedAt};
}
export function differs(a:CardCopy,b:CardCopy) {
  return a.label!==b.label || a.summary!==b.summary;
}

export function compareCopies(p:Paper,root:string,path:string,view:TheoryLinksView,base:Record<string,CardCopy>) {
  if (view.warnings.length || view.skippedRecords) throw new Error("项目有关联尚未读出，请先复核。");
  return p.cards.flatMap(master=>{
    if (!canShare(p,master.id,root)) return [];
    const copy=view.file.regions.find(r=>r.id===master.id && !r.muted && r.theory.path===path);
    if (!copy) return [];
    const moved = !sameCardLocation(master,copy);
    if (!moved && !differs(master,copy)) return [];
    const old=base[master.id];
    const state=moved ? "锚点不同" : !old ? "缺少共同版本" : !differs(master,old) ?
      "项目已修改" : !differs(copy,old) ? "论文库已更新" : "两边均有修改";
    return [{master,copy,state,moved}];
  });
}
export function replaceText(cards:TheoryRegion[],input:TheoryRegion) {
  return cards.map(c=>c.id!==input.id ? c : {
    ...c,label:input.label,summary:input.summary,updatedAt:new Date().toISOString(),
  });
}
