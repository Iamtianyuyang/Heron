import { expect, it, vi } from "vitest";
import type { Bridge, TheoryLinksFile } from "../types";
import { newStep,newGoal,inspectGoal,coverage,approveStep } from "../researchGoals";

const file = {
  schema:4,
  regions:[{id:"r",label:"sample",theory:{path:"paper.pdf",start:{hash:"a"},end:{hash:"b"}}}],
  links:[{id:"wire",role:"implements",regionId:"r",review:"confirmed",
    code:{path:"code/model.py",start:1,end:1,snippet:"x = step()",hash:"a"}}],
} as TheoryLinksFile;

function study() {
  const goal=newGoal("paper.pdf");
  const step=newStep(file.regions[0]);
  goal.steps.push(step);
  let content="x = step()\ndef step():\n  return 1";
  const inspect=vi.fn(async(_:string,value:string,start:number,end:number,depth:number)=>{
    if (value.includes("syntax error")) throw new Error("invalid syntax");
    const root={name:"",level:0,start,end,fingerprint:"step call"};
    const helper={name:"step",level:1,start:start+1,end:end+2,fingerprint:value.includes("return 2")?"two":"one"};
    return depth?[root,helper]:[root];
  });
  const bridge={readProjectFile:async()=>({content}),inspectImplementation:inspect} as unknown as Bridge;
  async function read() {
    const {sources,proofs}=await inspectGoal(bridge,goal,file);
    return coverage(goal,file.links,sources,proofs).rows[0];
  }
  return {read,goal,step,inspect,update:(value:string)=>{content=value;}};
}

it("checks direct dependencies, excludes formatting and separates historical result evidence",async()=>{
  const {step,read,update,inspect}=study();
  const first=await read();
  expect(first.blocked).toBe(false);
  expect(first.parts[0].proof?.names).toEqual(["step"]);
  expect(inspect.mock.calls[0][4]).toBe(1);
  approveStep(step,first.fingerprint,first.parts);
  step.evidence="report.txt";step.intent="自定义改进";step.detail="retain the existing objective";
  update("# shift\nx=step()\ndef step():\n    return 1");
  expect(await read()).toMatchObject({verified:true,label:"自定义改进"});
  update("x = step()\ndef step():\n  return 2");
  const changed=await read();
  expect(changed).toMatchObject({label:"待复核",verified:false,reviewed:false,blocked:false});
  expect(changed.changed).toEqual(["step 已变化"]);
  expect(step.evidence).toBe("report.txt");
  approveStep(step,changed.fingerprint);
  expect(step).toMatchObject({intent:"自定义改进",evidence:"",detail:"retain the existing objective"});
  expect(step.priorEvidence?.[0].evidence).toBe("report.txt");
  expect((await read()).verified).toBe(false);
});
it("blocks a failed check, missing location and out-of-date scopes",async()=>{
  const {step,read,update,inspect}=study();
  step.depth=0;
  approveStep(step,(await read()).fingerprint);
  update("x = step()\ndef step():\n  return 2");
  expect((await read()).reviewed).toBe(true);
  step.depth=3;
  expect((await read()).reviewed).toBe(false);
  expect(inspect.mock.calls.at(-1)?.[4]).toBe(3);
  update("x = step()\nsyntax error");
  expect(await read()).toMatchObject({blocked:true,reviewed:false,located:true});
  update("unrelated");
  expect(await read()).toMatchObject({blocked:true,reviewed:false,located:false});
});
