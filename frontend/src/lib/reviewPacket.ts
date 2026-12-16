import type { TheoryLinksView } from "./types";
import {planDraft,type DraftPart} from "./draftGroups";
import { isReviewSource } from "./files";
import { resolveCodeRange } from "./resolveCodeRange";
import { draftRangesOverlap, keepsOutsideSelection, verifiedColumns } from "./linkColumns";

interface Patch {
  file:string; card:string; linkId:string; paper:string; quote:string;
  before:string; after:string;
}
export interface Proposal {
  format:"heron-draft-v1";
  purpose:string;
  evidence:string;
  changes:Patch[];
  groups?:DraftPart[];
}
export function parseProposal(text:string, view:TheoryLinksView): Proposal {
  if (text.length > 131072 || view.skippedRecords || view.warnings.length) throw new Error("草稿过大或项目关联需要复核。");
  const packet: Proposal = JSON.parse(text);
  if (packet?.format !== "heron-draft-v1" || !Array.isArray(packet.changes) ||
    !packet.changes.length || packet.changes.length > 12 ||
    ![packet.purpose,packet.evidence].every(v => typeof v === "string" && v.trim()))
    throw new Error("请使用 heron_prepare_draft 返回的完整 JSON。");
  const seen = new Set<string>();
  for (const edit of packet.changes) {
    const link = view.file.links.find(l => !l.muted && l.id === edit?.linkId && l.review === "confirmed");
    const card = view.file.regions.find(c => !c.muted && c.id === edit?.card && c.review === "confirmed");
    if (!link || !card || card.id !== link.regionId || link.code.path !== edit.file ||
      edit.paper !== card.theory.path || edit.quote !== card.theory.start.text || seen.has(link.id) ||
      !isReviewSource(edit.file) ||
      typeof edit.before !== "string" || !edit.before.trim() || typeof edit.after !== "string" ||
      edit.before.length > 6000 || edit.after.length > 12000 || edit.before === edit.after)
      throw new Error("草稿与当前项目的已确认关联不一致。请重新读取原文和源码。");
    seen.add(link.id);
  }
  if(packet.groups!==undefined){
    if(!Array.isArray(packet.groups))throw new Error("修改分组无效。");
    planDraft(packet.changes,packet.groups);
  }
  return packet;
}

// For a changed excerpt require an exact registry preimage, unique original
// boundary lines and stable line counts. Never infer an insertion or a move.
function mergeLines(lines:string[], start:number, end:number, snippet:string, edit:Patch) {
  const prior=edit.before.split("\n");
  const incoming=edit.after.replace(/\r\n?/g,"\n").split("\n");
  const local=lines.slice(start-1,end);
  const first=prior[0],last=prior.at(-1)!;
  const counts=new Map(prior.map(s=>[s,0]));
  for (const line of lines) if(counts.has(line)) counts.set(line,counts.get(line)!+1);
  if (snippet.replace(/\r\n?/g,"\n")!==edit.before || prior.length<4 || prior.length!==incoming.length ||
      prior.length!==local.length || prior.length!==end-start+1 ||
      !first.trim() || !last.trim() || first===last || local[0]!==first || local.at(-1)!==last ||
      incoming[0]!==first || incoming.at(-1)!==last ||
      counts.get(first)!==1 || counts.get(last)!==1) return;
  const result=[...local];
  for (let i=1;i<prior.length-1;i++) {
    if (incoming[i]===prior[i]) continue;
    if (local[i]!==prior[i] || !prior[i].trim() || counts.get(prior[i])!==1) return;
    result[i]=incoming[i];
  }
  return result.join("\n");
}

export function applyHunks(disk:string, changes:Patch[], view:TheoryLinksView, merge=true) {
  const newline = disk.includes("\r\n") ? "\r\n" : "\n";
  if (/\r(?!\n)/.test(disk) || newline === "\r\n" && /(^|[^\r])\n/.test(disk)) throw new Error("混合换行，请手动合并。");
  const lines = disk.split(newline);
  const body=lines.join("\n");
  const patches = changes.map(edit => {
    const link = view.file.links.find(l => l.id === edit.linkId)!;
    const r = resolveCodeRange(disk,link.code);
    const excerpt=lines.slice(r.start-1,r.end).join("\n");
    const selection=verifiedColumns(excerpt,link.code,r);
    // Validate even manually pasted drafts against the current linked columns.
    if (selection===null || (selection && (excerpt!==edit.before ||
        !keepsOutsideSelection(excerpt,edit.after,selection))))
      throw new Error("参数选区已变化，或草稿改到了选区外。请重新读取代码，只修改选中的部分。");
    if (r.status!=="stale" && excerpt===edit.before && body.indexOf(edit.before)===body.lastIndexOf(edit.before)) {
      if (selection && r.start===r.end) {
        const suffix=excerpt.length-selection.endColumn+1;
        return {start:r.start,end:r.end,columns:selection,
          replacement:edit.after.slice(selection.startColumn-1,edit.after.length-suffix)};
      }
      return { start:r.start,end:r.end,replacement:edit.after.replace(/\r\n?/g,"\n") };
    }
    const {start,end,snippet}=link.code;
    const replacement=merge && !body.includes(edit.before) && snippet && mergeLines(lines,start,end,snippet,edit);
    if (!replacement) throw new Error("选区冲突或有多处候选，请让 Agent 重新读取最新源码。");
    return { start,end,replacement };
  }).sort((a,b) => b.start-a.start || (b.columns?.startColumn??0)-(a.columns?.startColumn??0));
  // Validate every change against the original file. Then compose right to
  // left so a rename never shifts the offsets of another parameter.
  for (const [i,hunk] of patches.entries()) {
    if (i && draftRangesOverlap(hunk,patches[i-1])) throw new Error("草稿的修改范围重叠，请合并后重试。");
    const row=hunk.start-1;
    if (hunk.columns) {
      const {startColumn,endColumn}=hunk.columns;
      lines[row]=lines[row].slice(0,startColumn-1)+hunk.replacement+lines[row].slice(endColumn-1);
    } else lines.splice(row,hunk.end-row,...hunk.replacement.split("\n"));
  }
  return lines.join(newline);
}
