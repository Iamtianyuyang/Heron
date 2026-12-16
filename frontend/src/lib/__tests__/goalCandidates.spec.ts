import {expect,it} from "vitest";
import type {TheoryRegion} from "../types";
import {acceptCandidates,splitStep,suggestSteps} from "../goalCandidates";
import {newStep} from "../researchGoals";

const pages=["1 Introduction\n2 Background\nEarly noise model","3 Diffusion models and denoising autoencoders\n3.1 Forward process\n3.2 Reverse process",
  "Algorithm 1 Training\nAlgorithm 2 Sampling\n1 I):\n3.4 Simplified training objective","4 Experiments\n4.1 Results\nAlgorithm 3 Sending","References\nAlgorithm 3"];
const card={id:"c",label:"反向采样",summary:"DDPM",theory:{start:{text:"Algorithm 2 Sampling"}}} as TheoryRegion;
it("retrieves original sections and algorithm captions and preserves the provenance of an existing block",()=>{
 const rows=suggestSteps(pages,"sha",[card],"复现反向采样",null,true);
 expect(rows.map(r=>r.title)).toEqual(["3.1 Forward process","3.2 Reverse process","Algorithm 1 Training","反向采样","3.4 Simplified training objective"]);
 expect(rows[3]).toMatchObject({card:"c",origin:{page:3,line:2,quote:"Algorithm 2 Sampling",digest:"sha"}});
 expect(suggestSteps(pages,"sha",[card],"复现反向采样")).toHaveLength(1);
 expect(suggestSteps(["1 Introduction","3 Methods\n3.1 Encoder","4 Results"],"x",[],"Encoder")).toHaveLength(1);
});
it("can use Chinese Markdown and never adds unchecked or repeated steps",()=>{
 const rows=suggestSteps(["# 我的笔记\n## 方法\n### 编码\n### 解码\n## 结果\n### 数据"],"sha",[],"",null,true);
 expect(rows.map(r=>r.title)).toEqual(["方法","编码","解码"]);
 const before=newStep(card);
 before.approved="old";before.reviewed=true;before.evidence="private";
 const children=acceptCandidates([before],[rows[1],rows[1]]);
 expect(children).toHaveLength(1);
 expect(children[0].card).toBe("");
 expect(splitStep(before)).toMatchObject({card:"c",title:"",reviewed:false,evidence:""});
 expect(splitStep(before).approved).toBeUndefined();
 expect(acceptCandidates([before],suggestSteps(pages,"sha",[card],"采样"))).toHaveLength(0);
});
it("refuses stale PDF rectangle positions and a blank document",()=>{
 const c={...card,theory:{...card.theory,area:{page:2,digest:"old"}}} as TheoryRegion;
 expect(suggestSteps(pages,"new",[c],"采样").some(r=>r.card)).toBe(false);
 expect(suggestSteps([""],"empty",[],"")).toHaveLength(0);
 expect(suggestSteps(["Algorithm 2 Sampling","Algorithm 2 Sampling"],"new",[card],"采样").some(r=>r.card)).toBe(false);
});
