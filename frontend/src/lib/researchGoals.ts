import type { Bridge, TheoryLink, TheoryLinksFile, TheoryRegion, CodeAnchor } from "./types";
import { resolveCodeRange } from "./resolveCodeRange";
import { inspectWire, differences, type WireProof, type ScopeDepth } from "./wireReview";
import { digest } from "./researchStore";
import { errorMessage } from "./errors";
import type { Milestone, Tracking } from "./milestones";
import type { CandidateSource } from "./goalCandidates";

export const templates = ["论文精读","数学推导","源码阅读","算法复现","跨框架移植","算法改进","多篇论文对比","技术文章整理"];
export interface Step {
  id: string;
  card: string;
  origin?:CandidateSource;
  title: string;
  intent: "对照原文" | "自定义改进" | "待适配";
  completion: "未判定" | "未实现" | "部分实现" | "已实现";
  reviewed: boolean;
  detail: string;
  evidence: string;
  approved?: string;
  depth?: ScopeDepth;
  reviewedParts?: Record<string,WireProof>;
  priorEvidence?: {date:string;evidence:string;approved?:string}[];
}
export function newStep(card?: TheoryRegion): Step {
  return { id: crypto.randomUUID(), card: card?.id ?? "", title: card?.label ?? "",
    intent: "对照原文", completion: "未判定", depth: 1, reviewed: false, detail: "", evidence: "" };
}
export interface Goal {
  id: string; title: string; paper: string; kind: string; steps: Step[];
  requireLink: boolean; requireReview: boolean; requireResult: boolean;
  criteria: string; conclusion: string; next: string;
  milestones: Milestone[];
  tracking?:Tracking;
  questions?:string;
}
export type CriteriaTemplate = Pick<Goal,"criteria"|"requireLink"|"requireReview"|"requireResult"> & {name:string};
export function customTemplate(name:string, goal:Goal):CriteriaTemplate {
  const { criteria, requireLink, requireReview, requireResult } = goal;
  return { name:name.trim(), criteria, requireLink, requireReview, requireResult };
}
export async function readGoalSources(bridge:Bridge, goal:Goal, links:TheoryLink[]) {
  const sources:Record<string,string>=Object.create(null);
  const ids=new Set(goal.steps.map(step=>step.card));
  const paths=new Set(links.filter(l=>l.regionId && ids.has(l.regionId) && !l.muted && l.review==="confirmed" && (!l.role || l.role==="implements")).map(l=>l.code.path));
  for (const path of paths) {
    try { sources[path]=(await bridge.readProjectFile(path)).content; }
    catch { /* Missing sources remain unverified. */ }
  }
  return sources;
}
export function newGoal(paper: string): Goal {
  return { id: crypto.randomUUID(), title: "", paper, kind: "算法复现", steps: [],
    requireLink:true, requireReview:true, requireResult:true, criteria:"",conclusion:"",next:"",milestones:[], tracking:"follow" };
}
export function codePart(source: string | undefined, code: CodeAnchor) {
  if (source == null) return "";
  const resolved = resolveCodeRange(source, code);
  if (resolved.status === "stale") return "";
  return source.split(/\r?\n/).slice(resolved.start-1,resolved.end).join("\n");
}

// Conservative local check for named, uniquely defined Python helpers.
// Dynamic calls, multiple definitions and imports aren't asserted as resolved.
export function directHelpers(source: string, part: string) {
  const lines = source.split(/\r?\n/);
  const helpers: Record<string,string[]> = Object.create(null);
  for (const [i,line] of lines.entries()) {
    const signature = /^(\s*)(?:async\s+)?def\s+([a-zA-Z_]\w*)\s*\(/.exec(line);
    if (!signature || !new RegExp("\\b" + signature[2] + "\\s*\\(").test(part)) continue;
    let end = i + 1;
    while (end < lines.length && (!lines[end].trim() || lines[end].search(/\S/) > signature[1].length)) end++;
    (helpers[signature[2]] ??= []).push(lines.slice(i,end).join("\n").trimEnd());
  }
  return Object.values(helpers).filter(items => items.length === 1 && !part.includes(items[0])).flat();
}
export interface StepProof {
  method: "syntax"|"text"|"unavailable";
  signature?:string;
  names:string[];
  proof?:WireProof;
  warning?:string;
}
export type GoalProofs = ReadonlyMap<string,StepProof>;
export function reviewKey(step:Step,id:string) { return (step.depth??1)+":"+id; }

export async function inspectGoal(bridge:Bridge,goal:Goal,file:TheoryLinksFile) {
  const sources=await readGoalSources(bridge,goal,file.links);
  const proofs=new Map<string,StepProof>();
  const cards=new Map(file.regions.map(c=>[c.id,c]));
  for (const step of goal.steps) {
    const region=cards.get(step.card);
    for (const link of implementations(step,file.links)) {
      const key=reviewKey(step,link.id);
      if (proofs.has(key)) continue;
      try {
        if (!region || region.theory.path!==goal.paper || region.muted) throw new Error("原文已移走或被隐藏。");
        const source=sources[link.code.path];
        if (source===undefined) throw new Error("未能读取这份实现。");
        const proof=await inspectWire({region,link},source,step.depth??1,bridge);
        const pieces=proof.parts.map(p=>[p.name,p.level,p.fingerprint]);
        const compact=JSON.stringify([proof.binding,proof.method,step.depth??1,pieces]);
        proofs.set(key,{
          method:proof.method,proof,names:proof.parts.slice(1).map(p=>p.name),
          signature:await digest(new TextEncoder().encode(compact).buffer),
        });
      } catch (e) {
        proofs.set(key,{method:"unavailable",names:[],warning:errorMessage(e)});
      }
    }
  }
  return {sources,proofs};
}

function implementations(step:Step,links:TheoryLink[]) {
  return links.filter(l=>l.regionId && l.regionId===step.card && !l.muted &&
    l.review==="confirmed" && (!l.role || l.role==="implements"));
}

interface CheckedPart {id:string; proof?:StepProof}
export function approveStep(step:Step, fingerprint:string, parts:CheckedPart[]=[]) {
  if (step.approved!==fingerprint && step.evidence.trim()) {
    step.priorEvidence=[{date:new Date().toISOString(),evidence:step.evidence,approved:step.approved},...(step.priorEvidence??[])];
    step.evidence="";
  }
  step.reviewedParts=Object.fromEntries(parts.flatMap(p=>p.proof?.proof ? [[p.id,p.proof.proof]] : []));
  step.approved=fingerprint;
  step.reviewed=true;
}

export function assess(step: Step, links: TheoryLink[], sources: Record<string,string>, proofs?:GoalProofs) {
  const confirmed=implementations(step,links);
  const parts = confirmed.map(l => {
    const text = sources[l.code.path];
    const part = codePart(text,l.code);
    const proof=proofs?.get(reviewKey(step,l.id));
    return { id:l.id, part, proof };
  });
  // Keep legacy records readable. Existing approvals are never promoted to
  // syntax checks implicitly. Missing analyses block re-approval.
  const legacy = !proofs || step.approved?.startsWith("[");
  const classic = legacy ? JSON.stringify(parts.map(({id,part},i)=>{
    const path=confirmed[i].code.path;
    return {id,part,helpers:part && path.endsWith(".py") ? directHelpers(sources[path],part) : []};
  })) : "";
  const fingerprint = proofs ? "v2:"+JSON.stringify(parts.map(p=>[p.id,p.proof?.signature]).sort(([a],[b])=>(a??"").localeCompare(b??""))) : classic;
  const located = parts.some(p => p.part);
  const blocked = parts.some(p=>!p.part || (!!proofs && !p.proof?.signature));
  const matches=!!step.approved && (step.approved===fingerprint || (!!classic && step.approved===classic));
  const stale = blocked || !!step.approved && !matches;
  const reviewed = located && !stale && step.reviewed && matches;
  const verified = reviewed && !!step.evidence.trim();
  const label = stale ? "待复核" : step.intent !== "对照原文" ? step.intent :
    step.completion === "未判定" ? reviewed ? "已复核" : located ? "待复核" : "待定位" :
    step.completion !== "已实现" ? step.completion : reviewed ? "已确认" : "待复核";
  const changed = new Set<string>();
  if (stale && step.approved) {
    const previous = new Map(Object.entries(step.reviewedParts??{}));
    for (const p of parts) {
      const old=previous.get(p.id);
      previous.delete(p.id);
      if (!p.proof?.proof) changed.add(p.proof?.warning??"暂时无法定位实现");
      else if (old) for (const reason of differences(old,p.proof.proof)) changed.add(reason);
      else if (step.reviewedParts) changed.add("新增了实现连线");
    }
    if (previous.size) changed.add("原有实现连线已移走或未确认");
    if (!changed.size) changed.add("复核范围或核对方式已变化");
  }
  return {fingerprint, located, blocked, stale, reviewed, verified, label, confirmed, parts,changed:[...changed]};
}
export function coverage(goal: Goal, links: TheoryLink[], sources: Record<string,string>, proofs?: GoalProofs) {
  const rows = goal.steps.map(step => assess(step,links,sources,proofs));
  const linked = rows.filter(s => s.located).length;
  const reviewed = rows.filter(s => s.reviewed).length;
  const verified = rows.filter(s => s.verified).length;
  const pending = rows.filter(s => !s.reviewed).length;
  const total = rows.length;
  const outstanding = [
    !total && "缺少研究步骤",
    goal.requireLink && linked < total && "还有未定位的步骤",
    goal.requireReview && reviewed < total && "实现尚未全部复核",
    goal.requireResult && goal.steps.some(step => step.completion !== "已实现") && "实现尚未完成",
    goal.requireResult && verified < total && "缺少有效的结果证据",
    !goal.conclusion.trim() && "还没有研究结论",
  ].filter((s): s is string => !!s);
  return { linked, reviewed, verified, pending, total, rows, outstanding };
}
