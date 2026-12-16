import {describe,expect,it} from "vitest";
import {evidenceHints,diffPrompt,explained,stillCited} from "../implementationEvidence";
const row=(line:number,quote:string)=>({line,path:"code/sample.py",quote});
const inputs=[
  [row(10,"x = z.reshape(batch_size, -1)"),row(11,"return x / maximum(z, 1e-9)")],
  [row(31,"y = x.view(x.shape)"),row(32,"return y / z")],
];
describe("implementation comparison evidence",()=>{
  it("locates source clues without claiming that an implementation ran",()=>{
    expect(evidenceHints(inputs[0],"数值稳定性",inputs[1])).toEqual([inputs[0][1]]);
    expect(evidenceHints(inputs[1],"数值稳定性",inputs[0])).toEqual([]);
    expect(evidenceHints(inputs[0],"形状与维度",inputs[1])).toEqual([inputs[0][0]]);
    expect(evidenceHints([row(100,"# eps=3")],"数值稳定性",inputs[0])).toEqual([]);
    expect(diffPrompt("variance","数值稳定性",inputs)).toContain("不要假定已运行");
  });
  it("resolves both quoted lines from disk data, never from an assistant claim",()=>{
    const data={left:11,right:32,text:"compare denominators",file:"arbitrary",quote:"fake"};
    const run=(value:unknown)=>explained(JSON.stringify(value),"数值稳定性",inputs);
    const draft=run(data);
    expect(draft.left).toEqual(inputs[0][1]);
    expect(draft.right).toEqual(inputs[1][1]);
    expect(stillCited(draft,inputs)).toBe(true);
    expect(stillCited(draft,[[row(11,"changed")],inputs[1]])).toBe(false);
    for(const bad of [{left:19},{right:11},{left:10.1},{right:"31"},{text:""}])expect(()=>run({...data,...bad})).toThrow();
  });
});
