import {localResearch} from "./researchStore";
import {revisions,type Revision} from "./researchHistory";
import {readTasks,taskSources,type StudyTask} from "./researchTasks";
import type {Goal} from "./researchGoals";
import type {Bridge,ProjectSnapshot,TheoryLinksView} from "./types";
import type {Reference} from "./writing";
import {imagePath,figurePaths} from "./writingAssets";
import {snapshotHash} from "./projectSnapshot";
import {asPatch,sourceChanges} from "./sourceChanges";
import {fencedCode} from "./writingLocation";
import {basename} from "./files";

interface RecordSet {
  snapshot:string;
  history:Revision[];
  tasks:StudyTask[];
  goals:Goal[];
}
export interface ResearchArchive {version:1;sets:RecordSet[]}
export interface Transfer {
  inventory:ProjectSnapshot;
  records:string;
  prior:string|null;
  summary:ReturnType<typeof describeArchive>;
  inheritedChanges:boolean;
}
const plain=(o:unknown)=>o!==null&&typeof o==="object"&&!Array.isArray(o);
const allText=(...values:unknown[])=>values.every(v=>typeof v==="string");
const stamp=/^[a-f\d]{64}$/;
const limited=(text:string)=>{
  if(new TextEncoder().encode(text).byteLength>16*1024*1024)throw new Error("研究记录超过 16 MiB，无法打包。");
  return text;
};

// Portable data never enters the live undo timeline, approval store or tasks.
// Only reviewed, inert excerpts are made available for reuse in the writer.
export function decodeArchive(text:string):ResearchArchive {
  const invalid=new Error("无法识别这份研究记录，请检查格式和版本。");
  let file:ResearchArchive;
  try{file=JSON.parse(limited(text));}catch{throw invalid;}
  if(file?.version!==1||!Array.isArray(file.sets)||file.sets.length>1024)throw invalid;
  let count=0;
  for(const set of file.sets){
    if(!set||typeof set.snapshot!=="string"||!stamp.test(set.snapshot)||
      !Array.isArray(set.history)||!Array.isArray(set.tasks)||!Array.isArray(set.goals))throw invalid;
    count+=set.history.length+set.tasks.length+set.goals.length;
    if(count>20000)throw invalid;
    for(const r of set.history){
      if(!r||!allText(r.id,r.date,r.path,r.before,r.after,r.kind,r.paper,r.reason??"",r.next??"",r.conclusion??"")||
        !r.id||r.status!=="saved"||r.group?.agent)throw invalid;
    }
    for(const t of set.tasks){
      if(!t||!allText(t.id,t.title,t.paper,t.purpose,t.theory,t.notes,t.conclusion,t.next,t.updated)||
        !Array.isArray(t.rows)||!t.rows.every(v=>typeof v==="string"))throw invalid;
    }
    for(const g of set.goals){
      if(!g||!allText(g.id,g.title,g.paper,g.criteria,g.next,g.conclusion)||!Array.isArray(g.steps)||
        g.steps.some(step=>!plain(step)||!allText(step.title,step.detail,step.evidence)))throw invalid;
    }
  }
  return file;
}
export function describeArchive(file:ResearchArchive){
  return file.sets.reduce((n,s)=>({history:n.history+s.history.length,tasks:n.tasks+s.tasks.length,
    goals:n.goals+s.goals.length}),{history:0,tasks:0,goals:0});
}
export function encodeArchive(id:string,rows:Revision[],tasks:StudyTask[],goals:Goal[],prior?:ResearchArchive){
  if(rows.some(r=>r.status==="pending"))throw new Error("仍有写入待核对，请先处理研究记录。");
  const history=rows.filter(r=>r.status==="saved").map(r=>({...r,group:r.group?{...r.group,agent:undefined}:undefined}));
  const sets=prior?.sets.slice()??[];
  if(!sets.length||history.length||tasks.length||goals.length)sets.push({snapshot:id,history,tasks,goals});
  const records=limited(JSON.stringify({version:1,sets},null,2));
  const file=decodeArchive(records);
  return {records,summary:describeArchive(file)};
}

export async function readArchive(bridge:Bridge,root:string){
  if(!bridge.readArchiveRecords)throw new Error("当前版本无法读取研究包。");
  const result=await bridge.readArchiveRecords(root);
  if(!result)return;
  if(await snapshotHash(result.records)!==result.checksum)throw new Error("研究记录校验失败。");
  return {file:decodeArchive(result.records),checksum:result.checksum,changed:result.changed};
}
export async function portableRecords(root:string,id:string,prior?:ResearchArchive) {
  const [rows,tasks,goals]=await Promise.all([revisions(root),readTasks(root),localResearch.get<Goal[]>("study",["goals",root])]);
  return encodeArchive(id,rows,tasks?.items??[],goals??[],prior);
}
export async function prepareTransfer(bridge:Bridge,root:string,view:TheoryLinksView,hasDraft:(p:string)=>boolean,
  file:string,saved:string|null):Promise<Transfer>{
  if(!bridge.captureProjectSnapshot)throw new Error("当前环境无法导出项目。");
  const prior=await readArchive(bridge,root);
  const inventory=await bridge.captureProjectSnapshot(root,true);
  const files=inventory.files;
  const draft=Object.keys(files).find(hasDraft);
  if(draft)throw new Error(draft+" 还有未保存的草稿。");
  if((files[view.path]??"")!==(view.exists?view.hash.replace(/^sha256:/,""):""))
    throw new Error("关联记录已在外部改变，请重新打开研究面板。");
  if(file&&(saved==null||await snapshotHash(saved)!==files[file]))
    throw new Error("文稿已在外部变化，请核对后再导出。");
  for(const path of figurePaths(saved??"")){
    if(files["theory/"+path]!==imagePath.exec(path)?.[1])throw new Error("当前文稿内的图片缺失或变化，请重新核对。");
  }
  for(const [path,hash] of Object.entries(files)){
    const match=path.startsWith("theory/")&&imagePath.exec(path.slice(7));
    if(match&&hash!==match[1])throw new Error("图片校验失败 "+path);
  }
  const payload=await portableRecords(root,inventory.id,prior?.file);
  return {inventory,...payload,prior:prior?.checksum??null,inheritedChanges:prior?.changed??false};
}
export async function publishTransfer(bridge:Bridge,root:string,plan:Transfer,name:string,local:boolean,hasDraft:(path:string)=>boolean){
  if(!bridge.exportProjectArchive)throw new Error("当前版本无法导出研究包。");
  if(Object.keys(plan.inventory.files).some(hasDraft))throw new Error("还有未保存的草稿，请重新预览。");
  const prior=plan.prior?await readArchive(bridge,root):undefined;
  const fresh=await portableRecords(root,plan.inventory.id,prior?.file);
  if((prior?.checksum??null)!==plan.prior||fresh.records!==plan.records)
    throw new Error("研究记录有变化，请重新预览。");
  return bridge.exportProjectArchive(root,plan.inventory.id,name.trim(),local,plan.prior,plan.records);
}

export function archiveSources(file:ResearchArchive,checksum:string):Reference[]{
  const sources:Reference[]=[];
  const add=(title:string,body:string,path:string)=>{
    // Never use a portable id as a live task, project path or action target.
    const id="archive/"+checksum+"/"+sources.length;
    sources.push({id,path,type:"history",version:checksum,title:"归档 · "+title,text:body});
  };
  for(const set of file.sets){
    for(const t of set.tasks) {
      const row=taskSources({active:"",items:[{...t,rows:["archive"]}]})[0];
      add(t.title,row.text,t.paper);
    }
    for(const g of set.goals) {
      add(g.title,["## "+g.title,g.criteria,...g.steps.map(s=>[s.title,s.detail,s.evidence].filter(Boolean).join(" · ")),
        g.conclusion,g.next].filter(Boolean).join("\n\n"),g.paper);
    }
    for(const r of set.history) {
      const notes=[r.reason,r.conclusion,r.next].filter(Boolean).join("\n\n");
      let patch="";
      if(r.kind!=="snapshot"&&r.before!==r.after){
        if(r.before.length+r.after.length>400000)patch="变更较长，请在 records.json 中查看完整内容。";
        else patch=fencedCode(asPatch(sourceChanges(r.before,r.after)));
      }
      add(basename(r.path)+" · "+r.date,[notes,patch].filter(Boolean).join("\n\n")||"项目快照",r.path);
    }
  }
  return sources;
}
const archiveKey=(root:string)=>["archive-records",root];
export async function importedSources(root:string){
  const ref=await localResearch.get<{checksum:string;records:string}>("study",archiveKey(root));
  if(!ref||await snapshotHash(ref.records)!==ref.checksum)return [];
  return archiveSources(decodeArchive(ref.records),ref.checksum);
}
export async function adoptArchive(bridge:Bridge,root:string,checksum:string){
  const data=await readArchive(bridge,root);
  if(!data||data.checksum!==checksum)throw new Error("研究包已变更，请重新读取。");
  const key=archiveKey(root);
  const before=await localResearch.get<{checksum:string}>("study",key);
  if(before&&before.checksum!==data.checksum)throw new Error("已有其他归档，保留现有记录。");
  const value={checksum,records:JSON.stringify(data.file,null,2)};
  if(await snapshotHash(value.records)!==checksum)throw new Error("记录格式已变化，请保留原始文件。");
  if(!await localResearch.putIfCurrent("study",key,before,value))
    throw new Error("其他窗口更新了记录，请重新打开。");
  return archiveSources(data.file,checksum);
}

