import {expect,it} from "vitest";
import {activityForGoal,goalCheckpoint,selectedGoal} from "../goalActivity";
import {newGoal} from "../researchGoals";
import {newTask} from "../researchTasks";
import type {Revision} from "../researchHistory";

const a={...newGoal("paper.pdf"),title:"Read the loop",questions:"Which variance?",next:"Review beta"};
const b={...newGoal(a.paper),title:"Review training"};
const task={...newTask(a.paper),goal:a.id,rows:["manual","both"]};
const other={...newTask(b.paper),goal:b.id};
const edit=(id:string,partial:Partial<Revision>={})=>({
  id,kind:"save",paper:a.paper,status:"saved",before:"current",after:"edited",...partial
} as Revision);
it("keeps a checkpoint independent of later goal edits and milestones",()=>{
  const copy={...a};
  const snap=goalCheckpoint(copy);
  copy.questions="new question";
  expect(snap.questions).toBe(a.questions);
  expect(snap).not.toHaveProperty("milestones");
  expect(selectedGoal([a,b],a.paper,b.id)).toBe(b);
  expect(selectedGoal([a],"other.pdf",a.id)).toBeUndefined();
});
it("deduplicates task edits, excludes incomplete writes and never reassigns a historical checkpoint",()=>{
  const rows=[
    edit("manual"),edit("both",{task:task.id}),edit("automatic",{task:task.id}),
    edit("pending",{task:task.id,status:"pending"}),edit("noop",{task:task.id,before:"edited"}),
    edit("unrelated",{task:other.id}),edit("checkpoint",{kind:"snapshot",goal:goalCheckpoint(a)}),
    edit("other-ck",{kind:"snapshot",task:task.id,goal:goalCheckpoint(b)}),
    edit("wrong",{kind:"snapshot",paper:"x.pdf",goal:goalCheckpoint(a)}),
  ];
  const book={active:other.id,items:[task,other]};
  const seen=activityForGoal(a,book,rows);
  expect(seen.tasks).toEqual([task]);
  expect(seen.edits.map(r=>r.id).sort()).toEqual(["automatic","both","manual"]);
  expect(seen.checkpoints.map(r=>r.id)).toEqual(["checkpoint"]);
  expect(activityForGoal(a,undefined,rows).checkpoints).toEqual(seen.checkpoints);
  expect(activityForGoal(b,book,rows).edits.map(r=>r.id)).toEqual(["unrelated"]);
});
