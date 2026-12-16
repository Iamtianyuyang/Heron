import type { Goal } from "./researchGoals";
import type { Revision } from "./researchHistory";
import type { TaskBook } from "./researchTasks";

export type ActivityRequest =
  | {kind:"task";id:string}
  | {kind:"entry";id:string}
  | {kind:"new";id:string};
export interface HistoryPointer {id:string;path:string}
export type ReturnTarget = {
  card:string;link?:string;paper:string;entry:HistoryPointer;
};
export interface GoalCheckpoint {
  id:string;title:string;paper:string;questions:string;next:string;
  kind:string;steps:number;lastMilestone?:string;
}

// Preserve the goal as it was when the checkpoint was made. Do not embed
// the goal's milestones (each may refer to an entire project snapshot).
export function goalCheckpoint(goal:Goal):GoalCheckpoint{
  return {id:goal.id,title:goal.title,paper:goal.paper,kind:goal.kind,
    steps:goal.steps.length,questions:goal.questions??"",next:goal.next,
    lastMilestone:goal.milestones[0]?.date};
}

export function selectedGoal(goals:Goal[],paper:string,id:string){
  if (!paper || !id) return;
  return goals.find(g=>g.id===id && g.paper===paper);
}

export function activityForGoal(goal:Goal,book:TaskBook|undefined,history:Revision[]) {
  const tasks=book?.items.filter(t=>t.goal===goal.id&&t.paper===goal.paper)??[];
  const belongs=new Set(tasks.map(t=>t.id));
  const collected=new Set(tasks.flatMap(t=>t.rows));
  // A snapshot has its own immutable goal. Refiling a task later changes
  // the live list of saves, never a checkpoint's original association.
  const ordered=history.filter(row=>row.status==="saved").sort((a,b)=>b.id.localeCompare(a.id));
  const checkpoints=ordered.filter(r=>r.kind==="snapshot" && r.paper===goal.paper &&
    r.goal?.id===goal.id && r.goal.paper===goal.paper);
  const edits=ordered.filter(r=>r.kind!=="snapshot" && r.before!==r.after &&
    (collected.has(r.id) || !!r.task && belongs.has(r.task)));
  return {tasks,checkpoints,edits};
}
