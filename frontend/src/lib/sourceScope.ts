import { localResearch } from "./researchStore";

export const roles=["论文基准","当前实现","参考实现","改进分支","依赖仓库"] as const;
export const scopes=["当前实现与论文基准","仅当前实现","全部已授权实现"] as const;
export type SourceScope=typeof scopes[number];
export interface SourceCopy {
  role:string; path:string; imported:string;
  url?:string; branch?:string; tag?:string; revision?:string;
  reason?:string; files?:number; skipped?:number;
  initial?:[string,string][];
  paper?:string;
}

export async function sourceCopies(root:string){
  const items=await localResearch.get<SourceCopy[]>("study",["source-copies",root])??[];
  return items.filter(item=>/^code\/[^.\\/:\x00-\x1f][^\\/:\x00-\x1f]*$/.test(item.path) &&
    roles.some(role=>role===item.role));
}
export async function recordSource(root:string,item:SourceCopy){
  const key=["source-copies",root];
  const saved=await localResearch.get<SourceCopy[]>("study",key);
  const prior=saved??[];
  const next=[...prior.filter(c=>c.path!==item.path),item];
  if(!await localResearch.putIfCurrent("study",key,saved,next))
    throw new Error("源码副本清单已更新，请重新打开项目核对。");
}
export function excludedRoots(copies:SourceCopy[],scope:SourceScope) {
  return copies.filter(c=>scope!==scopes[2] && c.role!=="当前实现" &&
    !(scope===scopes[0] && c.role==="论文基准")).map(c=>c.path);
}
export function groupSources(entries:{file:string}[],copies:SourceCopy[],skip:string[]){
  const groups=new Map<string,{name:string;indices:number[];outside:boolean}>();
  entries.forEach((entry,i)=>{
    const copy=copies.find(c=>entry.file.startsWith(c.path+"/"));
    const path=copy?.path??"code";
    const group=groups.get(path)??{name:copy?[copy.role,copy.path,copy.revision?.slice(0,12)].filter(Boolean).join(" · "):"当前实现 · 项目源码",
      indices:[],outside:skip.includes(path)};
    group.indices.push(i);
    groups.set(path,group);
  });
  return Array.from(groups.values());
}
