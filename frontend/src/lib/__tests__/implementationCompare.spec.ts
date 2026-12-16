import { it, expect, vi } from "vitest";
import { inspectComparison, lineEvidence, optionsFor, readPair } from "../implementationCompare";
import type { TheoryLink, TheoryRegion } from "../types";

const region={id:"r",theory:{path:"p.pdf",start:{hash:"a"},end:{hash:"b"}}} as TheoryRegion;
const link=(id:string):TheoryLink=>({
  id,regionId:"r",review:"confirmed",role:"implements",
  code:{symbol:null,language:"python",path:"code/model.py",start:1,end:1,snippet:"x = scale(v)",hash:"a"},
} as TheoryLink);

it("isolates the chosen block, including two ranges in one file, and separates draft suggestions",()=>{
  const a=link("a"),b=link("b"),c=link("c");
  b.code.start=b.code.end=12;
  const choices=optionsFor("r",[
    a,b,c,{...a,id:"p",review:"draft"},{...b,id:"q",role:"validates"},
    {...link("other"),regionId:"s"},{...link("archived"),muted:true},
  ]);
  expect(choices.links.map(l=>l.id)).toEqual(["a","b"]);
  expect(choices.suggestions).toBe(1);
});
it("reads a file once per comparison and marks moved, stale and unreadable independently",async()=>{
  const a=link("a"), b=link("b");
  b.code.snippet="no_longer_here";
  const read=vi.fn(async()=>"\nx = scale(v)");
  const [left,right]=await readPair([a,b],read);
  expect(read).toHaveBeenCalledTimes(1);
  expect(left).toMatchObject({start:2,end:2,text:"x = scale(v)",moved:true});
  expect(right.error).toMatch(/重新定位/);
  b.code.path="code/missing.py";
  const result=await readPair([a,b],async path=>path===b.code.path?Promise.reject(new Error("不可读")):"x = scale(v)");
  expect(result[0].error).toBeFalsy();
  expect(result[1].error).toContain("不可读");
  expect(result[1].text).toBe("");
});
it("retains selection columns when a variable moved and reports actual line numbers",async()=>{
  const a=link("a");
  Object.assign(a.code,{startColumn:1,endColumn:2,snippet:"x",symbol:"x"});
  const pair=await readPair([a,link("b")],async()=>"foo = x");
  expect(pair[0]).toMatchObject({column:7,endColumn:8,text:"foo = x"});
  expect(lineEvidence({text:"a\nb\nc",start:100},{text:"a\nk\nc",start:5})).toMatchObject({kind:"changed",left:101,right:6});
  expect(lineEvidence({text:"a",start:100},{text:"a\nk",start:5})).toMatchObject({kind:"changed",left:null,right:6});
  expect(lineEvidence({text:"a",start:1},{text:"a",start:10}).kind).toBe("same");
});
it("keeps the source order of statically resolved calls and never asserts runtime equivalence",async()=>{
  const a=link("a");
  const [side]=await readPair([a,a],async()=>"x = scale(v)\ndef last():\n  pass\ndef scale(v):\n  return v");
  const parse=vi.fn(async()=>[
    {name:"",start:1,end:1,level:0,fingerprint:"a"},
    {name:"scale",start:4,end:5,level:1,fingerprint:"b"},
    {name:"last",start:2,end:3,level:1,fingerprint:"c"},
  ]);
  const result=await inspectComparison(side,region,{inspectImplementation:parse},1);
  expect(result.parts.map(p=>p.name)).toEqual(["","scale","last"]);
  expect(parse).toHaveBeenCalledWith("py",side.content,1,1,1);
});
