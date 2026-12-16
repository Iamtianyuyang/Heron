import { newGoal, type Goal, type Step, type coverage } from "./researchGoals";
import type { ProjectSnapshot, TheoryLinksFile } from "./types";

export type Tracking="follow"|"frozen"|"reopen";
type Status=ReturnType<typeof coverage>;
export interface Milestone {
  date: string;
  revision: string|null;
  steps: Step[];
  registry: TheoryLinksFile;
  files: Record<string,string>;
  conclusion:string;
  criteria:string;
  outstanding:string[];
  snapshot?:ProjectSnapshot;
  paper?:string;
  title?:string;
  kind?:string;
  next?:string;
  questions?:string;
  requirements?:Pick<Goal,"requireLink"|"requireReview"|"requireResult">;
  status?:{linked:number;reviewed:number;verified:number;total:number;verifiedIds:string[]};
}
function clone<T>(value:T):T {return JSON.parse(JSON.stringify(value));}
export function milestone(goal:Goal,registry:TheoryLinksFile,files:Record<string,string>,result:Status,
  snapshot:ProjectSnapshot|undefined,revision:string|null,date=new Date().toISOString()):Milestone {
  const {steps,paper,kind,title,next,conclusion,criteria,requireLink,requireReview,requireResult}=goal;
  const {linked,reviewed,verified,total,outstanding}=result;
  const verifiedIds=steps.filter((_,i)=>result.rows[i].verified).map(s=>s.id);
  return clone({date,revision:snapshot?snapshot.revision:revision,steps,paper,title,kind,next,conclusion,criteria,
    registry,files,snapshot,outstanding,questions:goal.questions,requirements:{requireLink,requireReview,requireResult},status:{linked,reviewed,verified,total,verifiedIds}});
}
export function fromMilestone(goal:Goal,version:Milestone,branch=false):Goal {
  const basis=branch?newGoal(version.paper??goal.paper):goal;
  return clone({...basis,kind:version.kind??goal.kind,paper:version.paper??goal.paper,
    title:(version.title??goal.title)+(branch?" · 新方向":""),next:version.next??"",questions:version.questions??"",steps:version.steps,
    criteria:version.criteria,conclusion:version.conclusion,...version.requirements,
    milestones:branch?[]:goal.milestones});
}
export function goalProgress(goal:Goal,current:Status){
  const v=goal.milestones[0];
  if (!v) return {label:current.pending+" 待复核",frozen:false,changed:0};
  if (goal.tracking==="frozen") return {label:"固定于完成时版本",frozen:true,changed:0};
  const changed=current.rows.filter(row=>row.stale).length;
  const label=changed? (goal.tracking==="reopen"?"已重开 · ":"") + changed+" 项需复核":
    current.pending?current.pending+" 待复核":current.outstanding.length?"尚有缺项":"已达标";
  return {label,frozen:false,changed};
}
export function difference(a:Milestone,b:Milestone) {
  const prior=new Map(a.steps.map(step=>[step.id,step]));
  const added:string[]=[], changed:string[]=[];
  for (const step of b.steps) {
    const old=prior.get(step.id);
    if(!old) added.push(step.title);
    else if (JSON.stringify(step)!==JSON.stringify(old)) changed.push(step.title);
    prior.delete(step.id);
  }
  const paths=[...new Set([...Object.keys(a.files),...Object.keys(b.files)])].filter(k=>a.files[k]!==b.files[k]);
  return {added,changed,removed:[...prior.values()].map(s=>s.title),paths};
}
export function evidenceAt(v:Milestone,s:Step) {
  if (!s.evidence.trim()) return "未验证";
  if (!v.status) return "旧记录 · "+s.evidence;
  return v.status.verifiedIds.includes(s.id)?s.evidence:"未验证 · 仅有历史依据";
}

const plain=(text:string)=>text.replace(/[\\`*_{}\[\]<>#!|]/g,"\\$&").replace(/[\r\n]+/g," ");
export function evolution(goal:Goal) {
  const parts=["# "+plain(goal.title)+" · 研究演变",""];
  let previous:Milestone|undefined;
  for (const version of [...goal.milestones].reverse()) {
    const s=version.status;
    const paper=version.paper??goal.paper;
    const paperHash=version.snapshot?.files[paper];
    parts.push("## "+version.date,"",plain(paper)+(paperHash?" · "+paperHash.slice(0,12):""));
    if (version.snapshot) parts.push("项目快照 "+version.snapshot.id);
    if (version.revision) parts.push("Git "+plain(version.revision));
    if (s) parts.push("定位 "+s.linked+"/"+s.total+" · 复核 "+s.reviewed+"/"+s.total+" · 验证 "+s.verified+"/"+s.total);
    if (previous) {
      const d=difference(previous,version);
      for (const [name,items] of [["新增",d.added],["变化",d.changed],["移出",d.removed],["源码变化",d.paths]] as const)
        if(items.length) parts.push(name+" · "+items.map(plain).join("、"));
    }
    parts.push("");
    for (const step of version.steps) {
      parts.push("- "+plain(step.title)+" · "+step.intent+" · "+step.completion+" · "+plain(evidenceAt(version,step)));
      if (step.detail) parts.push("  - "+plain(step.detail));
    }
    if (version.outstanding.length) parts.push("当时未满足 · "+version.outstanding.map(plain).join("、"));
    if (version.criteria) parts.push("标准 · "+plain(version.criteria));
    parts.push("",plain(version.conclusion)||"尚无结论","");
    previous=version;
  }
  return parts.join("\n");
}
