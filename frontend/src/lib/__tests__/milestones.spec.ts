import { it, expect } from "vitest";
import { coverage, newGoal, newStep } from "../researchGoals";
import { difference, evolution, fromMilestone, goalProgress, milestone, evidenceAt } from "../milestones";
import type { ProjectSnapshot, TheoryLinksFile } from "../types";
function fixture() {
  const goal=newGoal("papers/sample.pdf");
  goal.title="sampling";
  const s=newStep(); s.title="sample"; s.approved="old"; s.evidence="yesterday";s.reviewed=true;
  goal.steps.push(s);
  const file={links:[],regions:[],schema:4} as unknown as TheoryLinksFile;
  const check=coverage(goal,[],{});
  const snap:ProjectSnapshot={id:"tree",bytes:1024,revision:null,branch:null,dirty:false,files:{"papers/sample.pdf":"pdf-digest"}};
  goal.milestones.push(milestone(goal,file,{"code/m.py":"a"},check,snap,null));
  return {goal,check,file,snap};
}
it("can freeze a goal or show affected steps or reopen it without mutating the last accepted version",()=>{
  const {goal,check}=fixture();
  const old=goal.milestones[0];
  expect(goalProgress(goal,check).label).toBe("1 项需复核");
  goal.tracking="reopen";
  expect(goalProgress(goal,check).label).toContain("已重开");
  goal.tracking="frozen";
  expect(goalProgress(goal,check)).toMatchObject({changed:0,frozen:true});
  goal.steps[0].evidence="other";
  expect(old.steps[0].evidence).toBe("yesterday");
  expect(evidenceAt(old,old.steps[0])).toContain("未验证");
  const next=fromMilestone(goal,old,true);
  next.steps[0].title="not shared";
  expect(next.id).not.toEqual(goal.id);
  expect(next.milestones).toEqual([]);
  expect(old.steps[0].title).toBe("sample");
  expect(fromMilestone(goal,old).steps[0].evidence).toBe("yesterday");
});
it("compares versioned context and writes the report in chronological order without quoting invalid evidence",()=>{
  const {goal,check,file,snap}=fixture();
  goal.steps[0].detail="changed";
  goal.conclusion="iteration two";
  goal.milestones.unshift(milestone(goal,file,{"code/m.py":"b"},check,snap,null,"2040-01-01"));
  expect(difference(goal.milestones[1],goal.milestones[0])).toMatchObject({changed:["sample"],paths:["code/m.py"]});
  const result=evolution(goal);
  expect(result).not.toContain("yesterday");
  expect(result).toContain("iteration two");
  expect(result.indexOf("pdf-digest")).toBeLessThan(result.indexOf("2040-01-01"));
})
