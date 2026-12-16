import { expect, it } from "vitest";
import { isInlineAnchor, markerLane, pairParameter, parameterMarks } from "../parameterPairs";
import { addPaperBlock, codeKey } from "../blockMap";
import type { CodeAnchor, TheoryLinksFile } from "../types";

const empty: TheoryLinksFile = {schema:4, regions:[], links:[], evidence:[]};
const q = {text:"t", hash:"q", prefix:"",suffix:"",ordinal:1};
const source = "T = t + t";
const t: CodeAnchor = {path:"a.py",symbol:"t",language:null, start:10,end:10,
  startColumn:5,endColumn:6,snippet:"t",hash:"sha256:t"};
const first = addPaperBlock(empty,{path:"paper.pdf",heading:[],start:q,end:q},"时间步",null);

it("distinguishes the two occurrences, a first-column name and a whole line",()=>{
  expect(isInlineAnchor(t,source)).toBe(true);
  expect(isInlineAnchor({...t,startColumn:1,endColumn:2,snippet:"T",symbol:null},source)).toBe(true);
  expect(isInlineAnchor({...t,startColumn:1,endColumn:source.length+1,snippet:source,symbol:null},source)).toBe(false);
  expect(isInlineAnchor({...t,startColumn:null,endColumn:null},source)).toBe(false);
  expect(isInlineAnchor({...t,end:11},source)).toBe(false);
});

it("creates both endpoints together, reuses the same occurrence and preserves a second one",()=>{
  const second = addPaperBlock(first.file,first.block.theory,"另一个时间步",null);
  const a = pairParameter(second.file,first.block.id,t);
  const b = pairParameter(a.file,second.block.id,t);
  const c = pairParameter(b.file,first.block.id,{...t,startColumn:9,endColumn:10});
  expect(c.file.codeBlocks).toHaveLength(2);
  expect(c.file.links.map(l=>l.code.startColumn)).toEqual([5,5,9]);
  expect(second.file.codeBlocks).toBeUndefined();
  expect(()=>pairParameter(c.file,first.block.id,t)).toThrow(/已有|已经/);
  expect(()=>pairParameter(c.file,"gone",t)).toThrow();
  const marks = parameterMarks(c.file.links.map(link => ({
    id:link.id, regionId:link.regionId!, key:codeKey(link.code), name:link.code.snippet, line:10, tone:2,
  })));
  expect(marks.byLink.get(a.link.id)?.number).toBe(marks.byLink.get(b.link.id)?.number);
  expect(marks.byPaper.get(first.block.id)?.map(m=>m.number)).toEqual([1,2]);
  expect(marks.byLink.get(c.link.id)?.number).toBe(2);
});

it("packs same-line marks vertically and leaves the nearby block port free",()=>{
  const choose = markerLane(200,300,[225]);
  const positions = [choose(225),choose(225),choose(225)];
  expect(positions).toEqual([246,265,284]);
  expect(choose(300)).toBeUndefined();
  const clipped = markerLane(20,80,[]);
  expect(clipped(12)).toBe(29);
  expect(clipped(92)).toBe(71);
});
