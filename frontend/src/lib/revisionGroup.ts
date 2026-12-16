import { localResearch } from "./researchStore";
import { revision, type Revision } from "./researchHistory";
import { editableText,writeProjectText } from "./projectText";
import type { Bridge, ProjectInfo } from "./types";

export function revisionGroup(row: Revision, all: Revision[]) {
  const group = row.group;
  if (!group || row.status !== "saved") return [];
  const matches = all.filter(r => r.group?.id === group.id && r.status === "saved");
  return matches.length === group.files.length && group.files.every(f => matches.some(r => r.path === f)) ? matches : [];
}

export function reversedGroup(project: ProjectInfo, rows: Revision[]) {
  const id = crypto.randomUUID();
  return rows.map(r => ({
    ...revision(project,r.path,r.after,r.before,r.paper,r.line,"restore"),
    reason: "回退整组 · " + r.reason, card:r.card, link:r.link, registry:r.registry,
    group:{ ...r.group!, id, reverts:r.group!.id, outcome:undefined, reviewAt:undefined },
  }));
}

async function exclusive<T>(root:string,action:()=>Promise<T>,recovery=false):Promise<T>{
  if(typeof navigator==="undefined"||!navigator.locks){
    if(recovery)throw new Error("当前环境无法独占核对修改组，已保持未确认。");
    return action();
  }
  return navigator.locks.request("heron:group:"+root,{ifAvailable:true},async lock=>{
    if(!lock)throw new Error("另一个窗口正在处理该项目的修改组，请稍后重试。");
    return action();
  });
}

export type Recovery="applied"|"unchanged"|"rolled-back"|"mixed"|"changed";
export function groupState(rows:Revision[],disk:Map<string,string>):Recovery{
  const group=rows[0]?.group;
  if(!group||!rows.length||rows.length!==group.files.length||
    new Set(rows.map(r=>r.path.toLowerCase())).size!==rows.length||
    !group.files.every(file=>rows.some(r=>r.path===file))||
    !rows.every(r=>r.group?.id===group.id&&r.status==="pending"&&r.before!==r.after&&
      typeof r.before==="string"&&typeof r.after==="string"&&editableText(r.path)))return "changed";
  let applied=0;
  for(const r of rows){
    const content=disk.get(r.path);
    if(content===r.after)applied++;
    else if(content!==r.before)return "changed";
  }
  return applied===0?"unchanged":applied===rows.length?"applied":"mixed";
}

// On reopening, infer only the journal state. A partially applied batch
// needs explicit review. Never auto-apply pending edits after a crash.
export async function recoverGroup(bridge:Bridge,root:string,rows:Revision[],
  guard:(path:string)=>boolean,undoPartial=false):Promise<Recovery>{
  return exclusive(root,async()=>{
    const disk=new Map<string,string>();
    const inspect=async():Promise<Recovery>=>{
      for(const row of rows){
        if(!guard(row.path)||!editableText(row.path))return "changed";
        disk.set(row.path,(await bridge.readProjectFile(row.path)).content);
      }
      if(rows.some(r=>!guard(r.path)))return "changed";
      return groupState(rows,disk);
    };
    let status=await inspect();
    if(status==="changed")return status;
    if(status==="mixed"){
      if(!undoPartial)return status;
      if(!await localResearch.reconcileHistory(root,rows,rows))throw new Error("记录有变化，请重新核对。");
      for(const row of [...rows].reverse()){
        if(disk.get(row.path)!==row.after)continue;
        if(!guard(row.path))throw new Error("编辑已变化，请重新核对。");
        await writeProjectText(bridge,root,row.path,row.after,row.before);
        window.dispatchEvent(new CustomEvent("heron:source-written",{detail:{root,path:row.path}}));
      }
      if(await inspect()!=="unchanged")throw new Error("磁盘已变化，请逐一核对。");
      status="rolled-back";
    }
    const recovery={decision:status,at:new Date().toISOString()} as const;
    const next:Revision[]=rows.map(r=>({...r,status:status==="applied"?"saved":"failed",
      group:{...r.group!,recovery}}));
    if(!await localResearch.reconcileHistory(root,rows,next))throw new Error("记录有变化，请重新核对。");
    return status;
  },true);
}

// Store the entire undo set in one transaction before the first disk write.
// Each replacement compares bytes again. Compensation has the same guard,
// so a later external edit can never be erased to force a rollback.
export async function writeGroup(bridge: Bridge, root: string, rows: Revision[], guard: (path:string)=>boolean) {
  return exclusive(root,()=>writeNow(bridge,root,rows,guard));
}
async function writeNow(bridge: Bridge, root: string, rows: Revision[], guard: (path:string)=>boolean) {
  const paths = rows.map(row=>row.path.toLowerCase());
  if (!rows.length || new Set(paths).size !== rows.length) throw new Error("每个文件只能在一组中写入一次。");
  for (const row of rows) {
    if (!guard(row.path) || row.before === row.after || (await bridge.readProjectFile(row.path)).content !== row.before)
      throw new Error(row.path+" 已变化或存在未保存的编辑，请重新核对整组。");
  }
  await localResearch.putHistory(root,rows);
  const done: Revision[] = [];
  try {
    for (const row of rows) {
      if (!guard(row.path)) throw new Error("项目或草稿已变化。");
      await writeProjectText(bridge,root,row.path,row.before,row.after);
      done.push(row);
    }
  } catch (error) {
    const uncertain: string[] = [];
    for (const row of rows) row.status="failed";
    for (const row of done.reverse()) {
      try {
        if (!guard(row.path)) throw new Error();
        await writeProjectText(bridge,root,row.path,row.after,row.before);
      } catch {
        row.status="pending";
        uncertain.push(row.path);
      }
    }
    await localResearch.putHistory(root,rows).catch(()=>{ /* original pending entries remain */ });
    if (uncertain.length) throw new Error("整组写入中断。以下文件已变化，无法自动回退，请用研究记录逐个核对："+uncertain.join("、"));
    throw error;
  }
  for (const row of rows) row.status="saved";
  let recorded = true;
  try { await localResearch.putHistory(root,rows); } catch { recorded=false; }
  for (const row of rows) window.dispatchEvent(new CustomEvent("heron:source-written", {detail:{root,path:row.path}}));
  return recorded;
}

