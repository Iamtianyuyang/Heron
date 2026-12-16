import {jobValid} from "../../frontend/src/lib/mcpChannel.ts";
import {ProjectError} from "./project.mjs";

const unavailable=()=>new ProjectError("No active desktop task for this connection.");
const invalid=()=>new ProjectError("Return an unmodified proposal, review draft or a short heron-batch-v1 report for this task.");
export function jobs(dirty){
  let task,progress,revision;
  const offsets=new Map();
  const complete=new Set();
  const blank=new Set();
  function clear(){
    task=progress=revision=undefined;
    offsets.clear();
    complete.clear();
    blank.clear();
    dirty();
  }
  function expire(){
    if(task&&task.expires<=Date.now())clear();
  }
  function accept(request){
    expire();
    if(!request){
      if(task)clear();
      return;
    }
    if(!jobValid(request))return;
    if(task?.id===request.id)return;
    clear();
    task=request;
    progress={id:task.id,stage:"queued",page:0,pages:0,complete:0,empty:0};
  }
  function snapshot(){
    expire();
    return progress;
  }
  function take(){
    if(!snapshot()||progress.stage==="returned")throw unavailable();
    progress={...progress,stage:"reading"};
    dirty();
    return task;
  }
  // Count only successful contiguous reads for this paper revision. Reading
  // the last chunk first or reading the same page twice earns no extra credit.
  function read(id,offset,{file,page,pages,text,nextOffset,digest}){
    if(!snapshot()||task.id!==id||task.paper!==file||progress.stage!=="reading")return;
    if(revision!==digest){
      revision=digest;
      offsets.clear();complete.clear();blank.clear();
    }
    if(!complete.has(page)&&(offsets.get(page)??0)===offset){
      if(nextOffset===null){
        complete.add(page);
        if(!offset&&!text.trim())blank.add(page);
      }else offsets.set(page,nextOffset);
    }
    progress={...progress,page,pages,complete:complete.size,empty:blank.size};
    dirty();
  }
  function submit({taskId,result}){
    if(!snapshot()||task.id!==taskId||progress.stage!=="reading")throw unavailable();
    if(Buffer.byteLength(result)>65536)throw invalid();
    let packet;
    try{packet=JSON.parse(result);}catch{throw invalid();}
    if(!packet||Buffer.byteLength(JSON.stringify(packet))>65536)throw invalid();
    if(packet.format==="heron-draft-v1"){
      if(!Array.isArray(packet.changes)||!packet.changes.length)throw invalid();
    }else{
      const groups=packet.format==="heron-batch-v1"?packet.groups:[packet];
      if(!Array.isArray(groups)||groups.length>24||
        !groups.length&&!(typeof packet.report==="string"&&packet.report.trim())||
        groups.some(g=>g?.format!=="heron-candidates-v1"||!Array.isArray(g.candidates)||
          !g.candidates.length||task.regionId&&g.regionId!==task.regionId||task.paper&&g.paper!==task.paper))throw invalid();
    }
    progress={...progress,stage:"returned",result:packet};
    dirty();
    return {status:"queued-for-review",taskId};
  }
  return {accept,snapshot,take,submit,read,clear};
}
