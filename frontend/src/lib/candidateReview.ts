import type { Bridge, TheoryLinksView } from "./types";
import { isReviewSource } from "./files";
import { codeAnchorFromSelection } from "./codeAnchors";

export interface Suggestion {
  suggestion?:string;
  file:string; start:number; excerpt:string; evidence:string; mapping:string; uncertainty:string;
}
export interface Candidates {
  endQuote?:string;startHash?:string;endHash?:string;ordinal?:number;
  format:"heron-candidates-v1"; regionId:string; paper:string; quote:string; candidates:Suggestion[];
}
export interface ReviewBatch {format:"heron-batch-v1";groups:Candidates[];report?:string}
export function candidateBatch(raw:string,view:TheoryLinksView):ReviewBatch|undefined{
  if(raw.length>131072)throw new Error("请分批返回候选。");
  const packet=JSON.parse(raw) as ReviewBatch;
  if(packet?.format!=="heron-batch-v1")return;
  if(!Array.isArray(packet.groups)||packet.groups.length>24||
    packet.report!==undefined&&(typeof packet.report!=="string"||packet.report.length>8192)||
    !packet.groups.length&&!packet.report?.trim())throw new Error("批量报告为空或过长。");
  for(const group of packet.groups)if(!candidatePacket(JSON.stringify(group),view))
    throw new Error("报告中包含无法识别的建议。");
  return packet;
}
export function candidatePacket(raw:string,view:TheoryLinksView) {
  if (raw.length>131072 || view.skippedRecords || view.warnings.length) throw new Error("候选过大或项目关联需要复核。");
  const data:Candidates=JSON.parse(raw);
  if (data?.format!=="heron-candidates-v1") return;
  const card=view.file.regions.find(c=>!c.muted && c.id===data.regionId);
  if (!card || data.paper!==card.theory.path || data.quote!==card.theory.start.text ||
    data.startHash!==undefined&&data.startHash!==card.theory.start.hash ||
    data.endHash!==undefined&&data.endHash!==card.theory.end?.hash ||
    data.endQuote!==undefined&&data.endQuote!==card.theory.end?.text ||
    data.ordinal!==undefined&&data.ordinal!==card.theory.start.ordinal ||
    !Array.isArray(data.candidates) || data.candidates.length<1 || data.candidates.length>12)
    throw new Error("原文已变化或无法确认候选来源。");
  for (const c of data.candidates) {
    if (!c || [c.file,c.excerpt,c.mapping,c.evidence,c.uncertainty].some(v=>typeof v!=="string") ||
      c.suggestion!==undefined&&(typeof c.suggestion!=="string"||c.suggestion.length>1024) ||
      !isReviewSource(c.file) || !Number.isSafeInteger(c.start) || c.start<1 ||
      !c.excerpt.trim() || !c.evidence.trim() || c.evidence.length>1024 || c.mapping.length>512 || c.uncertainty.length>512 ||
      new TextEncoder().encode(c.excerpt).length>4000) throw new Error("候选位置或依据不完整。");
  }
  return data;
}

export async function candidateLinks(data:Candidates, indices:number[], view:TheoryLinksView,
  bridge:Bridge, hasDraft:(path:string)=>boolean) {
  const card=view.file.regions.find(c=>!c.muted && c.id===data.regionId);
  if (!card || !indices.length || !candidatePacket(JSON.stringify(data),view)) throw new Error("请核对待确认的关联。");
  const links=[...view.file.links];
  for (const i of new Set(indices)) {
    const entry=data.candidates[i];
    if (!entry || hasDraft(entry.file)) throw new Error("选中的实现有未保存的修改。");
    const {file:path,start:startLine}=entry;
    const body=(await bridge.readProjectFile(path)).content.split(/\r\n?|\n/);
    const text=entry.excerpt.replace(/\r\n?/g,"\n");
    const endLine=startLine+text.split("\n").length-1;
    if (endLine>body.length || body.slice(startLine-1,endLine).join("\n")!==text)
      throw new Error(path+" 的原文不符，请让 Agent 重新读取。");
    if (links.some(l=>l.regionId===card.id && l.code.path===path && l.code.start===startLine && l.code.end===endLine && !l.muted))
      throw new Error("该位置已有对应关系，请取消重复的候选。");
    const code=await codeAnchorFromSelection({path,startLine,endLine,text,startColumn:1,endColumn:body[endLine-1].length+1});
    const now=new Date().toISOString();
    links.push({id:"lnk_"+crypto.randomUUID().replaceAll("-",""),regionId:card.id,role:"implements",
      theory:{path:data.paper,heading:card.theory.heading,quote:card.theory.start},code,
      note:[entry.evidence,entry.mapping,entry.uncertainty && "待核实 · "+entry.uncertainty,
        entry.suggestion&&"修改建议 · "+entry.suggestion].filter(Boolean).join("\n"),
      source:"agent",review:"confirmed",muted:false,createdAt:now,updatedAt:now});
  }
  return {...view.file,links};
}
