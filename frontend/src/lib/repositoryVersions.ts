import type { Bridge } from "./types";
import type { Paper } from "./paperLibrary";
import { githubName, type RepositoryPreview } from "./researchNetwork";
import { errorMessage } from "./errors";

export type RepoVersion=NonNullable<Paper["repos"]>[number];
export const repoKey=(r:RepoVersion)=>r.url.toLowerCase()+"@"+r.revision;
export const sha=/^[a-f0-9]{40}$/;
export const sections={commits:"提交",tags:"标签",branches:"分支"} as const;
export type VersionSection=keyof typeof sections;
export interface UpstreamFile {
  filename:string;
  previous_filename?:string;
  status:string;
  additions:number;
  deletions:number;
}
export interface UpstreamCheck {
  key:string;
  repo:string;
  revision:string;
  branch:string;
  head?:string;
  checked:string;
  status?:"identical"|"ahead"|"behind"|"diverged";
  ahead?:number;
  behind?:number;
  files?:UpstreamFile[];
  partial?:boolean;
  error?:string;
}
export const statusText={identical:"与所选提交一致",ahead:"上游有新提交",behind:"上游版本较早",diverged:"两条历史已分叉"};
const count=(x:unknown)=>typeof x==="number"&&Number.isSafeInteger(x)&&x>=0;
export const sizeOfPage=30;
export function nextPages(data:RepositoryPreview) {
  const next=(k:VersionSection)=>!data[k]?1:data[k].length===sizeOfPage?2:0;
  return {branches:next("branches"),tags:next("tags"),commits:next("commits")};
}

export async function loadVersions(bridge:Bridge,preview:RepositoryPreview,section:VersionSection,page:number){
  const repo=githubName(preview.repository.full_name);
  if(!repo||!bridge.lookupResearch||!Object.hasOwn(sections,section)||!Number.isInteger(page)||page<1||page>10000)
    throw new Error("仓库或页码无效。");
  const rows:unknown=JSON.parse(await bridge.lookupResearch("github-page:"+repo+":"+section,page));
  if(!Array.isArray(rows)||rows.length>sizeOfPage||rows.some(row=>section==="commits"
    ?!sha.test(row?.sha)||typeof row?.commit?.message!=="string"
    :!row?.name||typeof row.name!=="string"||!sha.test(row?.commit?.sha)))
    throw new Error("版本列表不完整，请重新预览。");
  const identity=(item:{sha?:string;name?:string})=>section==="commits"?item.sha:item.name;
  const entries=new Map((preview[section]??[]).map(r=>[identity(r),r]));
  for(const row of rows){
    // Branches may move as pages are loaded. Never change a user's selection.
    const existing=entries.get(identity(row));
    if(existing && "commit" in existing && "sha" in existing.commit && existing.commit.sha!==row.commit.sha)
      throw new Error("分支或标签已变化，请重新预览后选择。");
    entries.set(identity(row),row);
  }
  return {data:{...preview,[section]:[...entries.values()]} as RepositoryPreview,next:rows.length===sizeOfPage?page+1:0};
}

export function projectFrameworks(data:RepositoryPreview) {
  const files=data.contents?.map(c=>c.name).join("\n")??"";
  const input=files+"\n"+(data.readme??"");
  return ([
    ["PyTorch",/\b(?:py)?torch(?:vision)?\b/i],["TensorFlow",/\btensorflow\b/i],["JAX",/\bjax\b/i],
    ["Keras",/\bkeras\b/i],["NumPy",/\bnumpy\b/i],["Transformers",/\btransformers\b/i],
    ["PaddlePaddle",/\bpaddlepaddle\b/i],["Rust",/\bCargo\.toml\b/i],["Go",/\bgo\.mod\b/i],
  ] as const).filter(([,pattern])=>pattern.test(input)).map(([name])=>name);
}

function changes(value:unknown,start:string,end:string) {
  const d=value as {status:NonNullable<UpstreamCheck["status"]>;base_commit:{sha:string};head:string;
    ahead_by:number;behind_by:number;files:UpstreamFile[];partial:boolean};
  if(!d||!Object.hasOwn(statusText,d.status)||d.base_commit?.sha!==start||d.head!==end||
    !count(d.ahead_by)||!count(d.behind_by)||!Array.isArray(d.files)||d.files.length>300||
    d.files.some(f=>!f||typeof f.filename!=="string"||typeof f.status!=="string"||
      !count(f.additions)||!count(f.deletions)||(f.previous_filename!==undefined&&typeof f.previous_filename!=="string")))
    throw new Error("未能确认本次比较，原提交保持不变。");
  const files=d.files.map(({filename,previous_filename,status,additions,deletions})=>({filename,previous_filename,status,additions,deletions}));
  return {status:d.status,ahead:d.ahead_by,behind:d.behind_by,partial:!!d.partial||files.length>=300,files};
}

// Per invocation only. Two revisions on one branch must share a single observed
// head, even if the remote receives new commits during the comparison.
export async function checkVersions(bridge:Bridge,records:RepoVersion[],valid:()=>boolean,
  progress:(rows:UpstreamCheck[])=>void=()=>{}) {
  if(!bridge.lookupResearch)throw new Error("当前环境无法查询公开仓库。");
  const heads=new Map<string,string>();
  const results:UpstreamCheck[]=[];
  for(const r of records){
    if(!valid())break;
    const repo=githubName(r.url);
    const row:UpstreamCheck={key:repoKey(r),revision:r.revision,repo:repo??"",branch:r.branch||"",checked:new Date().toISOString()};
    try{
      if(!repo||!sha.test(r.revision)||typeof row.branch!=="string"||row.branch.includes(":"))throw new Error("清单缺少有效的仓库或提交。");
      const query="github-tip:"+repo+":"+row.branch;
      if(!heads.has(query)){
        const tip=JSON.parse(await bridge.lookupResearch(query,0));
        if(!sha.test(tip?.sha))throw new Error("未能获取最新提交。");
        heads.set(query,tip.sha);
      }
      if(!valid())break;
      const head=row.head=heads.get(query)!;
      if(head===row.revision)row.status="identical";
      else{
        const data=JSON.parse(await bridge.lookupResearch("github-diff:"+repo+":"+row.revision+":"+head,0));
        Object.assign(row,changes(data,row.revision,head));
      }
    }catch(e){row.error=errorMessage(e);}
    if(!valid())break;
    results.push(row);
    progress([...results]);
  }
  return results;
}
