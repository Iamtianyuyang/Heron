import type { ReviewPart, TheoryLink, TheoryRegion } from "./types";
import { resolveCodeRange } from "./resolveCodeRange";
import {expandDependencies,type AnalysisBridge,type EvidenceSources} from "./implementationDependencies";
import type { Step } from "./researchGoals";
import { digest } from "./researchStore";

export type WireTarget = { link: TheoryLink; region: TheoryRegion };
export type ScopeDepth = 0 | 1 | 3;
export interface WireProof {
  binding: string;
  method: "syntax" | "text";
  parts: ReviewPart[];
}
export interface WireRecord extends Pick<Step, "intent" | "completion" | "detail" | "reviewed"> {
  depth: ScopeDepth;
  approved?: WireProof;
  reviewedAt?: string;
  updatedAt: string;
}

export function newWireRecord(): WireRecord {
  return {
    intent: "对照原文", completion: "未判定", detail: "", reviewed: false, depth: 1, updatedAt: "",
  };
}

// A moved line retains its identity. Explicit endpoint changes must be reviewed.
function binding({ link, region }: WireTarget) {
  const { path, start, end, area } = region.theory;
  return JSON.stringify([link.id, region.id, path, start.hash, end.hash, area?.digest, area?.page,
    area?.left, area?.top, area?.right, area?.bottom, link.code.path, link.code.symbol, link.code.hash]);
}

export async function inspectWire(
  target: WireTarget, content: string, depth: ScopeDepth, bridge: AnalysisBridge, sources?:EvidenceSources,
): Promise<WireProof> {
  if (target.link.review !== "confirmed" || target.link.muted || target.region.muted ||
      target.link.role !== "implements" || target.link.regionId !== target.region.id) {
    throw new Error("请先确认这条实现关联");
  }
  const code = target.link.code;
  const range = resolveCodeRange(content, code);
  if (range.status === "stale") throw new Error("原有代码块已变化或有多个匹配。请重新定位，再确认复核。");
  const extension = code.path.split(".").at(-1)?.toLowerCase() ?? "";
  if (bridge.inspectImplementation && /^(pyi?|c|cc|cpp|cxx|h|hpp|cu|cuh)$/.test(extension)) {
    const parts = await bridge.inspectImplementation(extension, content, range.start, range.end, depth);
    if (!parts.length || parts[0].level !== 0) throw new Error("无法核对当前实现");
    return { binding: binding(target), method: "syntax", parts:await expandDependencies(bridge,code.path,parts,depth,sources) };
  }
  const source = content.split(/\r?\n/).slice(range.start - 1, range.end).join("\n");
  const part = {
    name: "", start: range.start, end: range.end, level: 0, fingerprint: await digest(new TextEncoder().encode(source).buffer),
  };
  return { binding: binding(target), method: "text", parts: [part] };
}

export function differences(previous: WireProof, current: WireProof) {
  if (previous.binding !== current.binding) return ["连线端点已变更"];
  if (previous.method !== current.method) return ["复核方式已变更"];
  const prior = new Map(previous.parts.map(part => [part.name, part]));
  const changes: string[] = [];
  for (const part of current.parts) {
    const old = prior.get(part.name);
    prior.delete(part.name);
    if (!old) changes.push("新增调用 " + part.name);
    else if (old.fingerprint !== part.fingerprint || old.level !== part.level) {
      changes.push(part.name ? part.name + " 已变化" : "关联代码已变化");
    }
  }
  for (const name of prior.keys()) changes.push("不再能定位调用 " + name);
  return changes;
}

// The short label deliberately never implies a successful run.
export function wireStatus(record: WireRecord, proof?: WireProof) {
  const changed = record.approved && proof ? differences(record.approved, proof) : [];
  const reviewed = !!(record.reviewed && record.approved && proof && !changed.length);
  const display = !proof || changed.length || !reviewed ? "待复核" :
    record.completion === "未实现" || record.completion === "部分实现" ? record.completion :
    record.intent !== "对照原文" ? record.intent : "已复核";
  return { reviewed, display, changed };
}

export function saveWireRecord(fields: WireRecord, checked: boolean, proof?: WireProof, now = new Date().toISOString()) {
  if (checked && !proof) throw new Error("当前实现未能定位，不能标记为已复核");
  const previous = fields.approved;
  const reviewedAt = checked && (!fields.reviewed || !previous || !proof || differences(previous, proof).length)
    ? now : fields.reviewedAt;
  return { ...fields, detail: fields.detail.trim(), reviewed: checked, approved: checked ? proof : previous,
    reviewedAt, updatedAt: now };
}

