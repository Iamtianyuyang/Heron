import { describe, expect, it } from "vitest";
import { outerCell, suggestCells } from "../blockPairs";
import { addCodeBlock, addPaperBlock, selections } from "../blockMap";
import type { TheoryLinksFile } from "../types";

function fixture() {
  const empty: TheoryLinksFile = {schema:4,regions:[],links:[],evidence:[]};
  const quote = { text: "x", ordinal: 1, prefix: "", suffix: "", hash: "sha256:x" };
  const theory = { path:"paper.md",heading:[],start:quote,end:quote };
  const outer = addPaperBlock(empty,theory,"算法",null);
  const inner = addPaperBlock(outer.file,theory,"步骤",outer.block.id);
  const code = { path:"code.py",start:7,end:7,symbol:null,language:null,snippet:"x = y",hash:"sha256:line" };
  const line = addCodeBlock(inner.file,code);
  const term = addCodeBlock(line.file,{...code,startColumn:1,endColumn:2,snippet:"x",hash:"sha256:x"});
  const group = selections(term.file,[
    {side:"theory",id:inner.block.id}, {side:"theory",id:outer.block.id},
    {side:"code",id:line.block.id}, {side:"code",id:term.block.id},
  ]);
  return { group, a:outer.block.id, b:inner.block.id };
}

describe("pair review for nested selections", () => {
  it("keeps parents together even when the two sides were picked in opposite order", () => {
    const { group, a, b } = fixture();
    expect(outerCell(group)).toMatchObject({paperId:a, column:0});
    expect(suggestCells(group)).toEqual([a+":0", b+":1"]);
    expect(suggestCells(group,true)).toEqual([a+":0"]);
    group.source[0].existing.push(a);
    expect(suggestCells(group)).toEqual([b+":1"]);
    expect(suggestCells(group,true)).toEqual([]);
  });
  it("preserves ordered matching across files and disjoint ranges", () => {
    const { group, a, b } = fixture();
    group.source[1].code.path = "other.py";
    expect(outerCell(group)).toBeNull();
    expect(suggestCells(group)).toEqual([b+":0",a+":1"]);
    group.source[1].code.path = "code.py";
    group.source[1].code.start = group.source[1].code.end = 10;
    expect(outerCell(group)).toBeNull();
  });
  it("never invents an enclosing paper block or silently adds an unselected pair", () => {
    const { group, a } = fixture();
    group.paper[0].parentId = null;
    expect(outerCell(group)).toBeNull();
    group.paper.shift();
    expect(suggestCells(group)).toEqual([a+":0",a+":1"]);
    expect(suggestCells(group,true)).toEqual([]);
  });
});

