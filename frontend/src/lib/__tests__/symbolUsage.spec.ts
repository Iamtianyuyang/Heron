import { expect, it } from "vitest";
import type { Definition } from "../matchTable";
import { definitionsByRegion, hasTerm, termPlacement, termUses } from "../symbolUsage";
import { addPaperBlock, addCodeBlock, connectBlocks } from "../blockMap";
import type { TheoryLinksFile, TheoryRange } from "../types";

const empty: TheoryLinksFile = { schema:4, regions:[], links:[], evidence:[] };
const paper = "method.md";
function range(text: string, heading = ["Method"]): TheoryRange {
  const anchor = {text,ordinal:1,prefix:"",suffix:"",hash:"hash"};
  return { path:paper, heading, start:anchor, end:anchor };
}
function build() {
  const a = addPaperBlock(empty,range("β + 1"),"variance",null);
  const b = addPaperBlock(a.file,range("2 · β",["Method","Noise"]),"step",a.block.id);
  const c = addPaperBlock(b.file,range("β",["Appendix"]),"appendix",null);
  const d = addPaperBlock(c.file,range("other"),"implementation",null);
  const e = addCodeBlock(d.file,{path:"path.py",start:4,end:4,snippet:"level = beta",symbol:"step",language:"python",hash:"hash"});
  const link = (id: string, file: TheoryLinksFile) => connectBlocks(file,{side:"theory",id},{side:"code",id:e.block.id}).file;
  const file = link(d.block.id,link(a.block.id,e.file));
  const term: Definition = {id:"beta",symbol:"β",variable:"beta",scope:"Method",meaning:"variance",
    dimensions:"scalar",paper,ids:[a.block.id],policy:"suggest",boundary:"section"};
  return {term,file,a:a.block.id,b:b.block.id,c:c.block.id,d:d.block.id};
}
it("recognizes exact mathematical symbols and identifiers without matching substrings or patterns", () => {
  expect(hasTerm("f(β) = 2", "β")).toBe(true);
  expect(hasTerm("β0", "β")).toBe(false);
  expect(hasTerm("Δβ", "β")).toBe(false);
  expect(hasTerm("x_start + longer_x", "x")).toBe(false);
  expect(hasTerm("a .* b", ".*")).toBe(true);
  expect(hasTerm("a b", ".*")).toBe(false);
  expect(hasTerm("𝛽₂","𝛽")).toBe(false);
});
it("only shows confirmed definitions, retaining legacy records as manual", () => {
  const {term,file,a,b,d} = build();
  const initial=JSON.stringify(file);
  expect(termUses([term],file,paper).get(term.id)?.map(u => u.region.id)).toEqual([a,b,d]);
  expect([...definitionsByRegion([term],file,paper).keys()]).toEqual([a]);
  expect(termUses([{...term,policy:undefined}],file,paper).get(term.id)).toHaveLength(1);
  expect(termUses([term],file,"other.md").size).toBe(0);
  expect(JSON.stringify(file)).toBe(initial);
});
it("inherits inside the selected context, requiring manual review of a variable-only hit", () => {
  const {term,file,a,b,d} = build();
  term.policy = "inherit";
  expect([...definitionsByRegion([term],file,paper).keys()]).toEqual([a,b]);
  expect(definitionsByRegion([term],file,paper).get(b)?.[0]).toContain("variance");
  term.boundary="implementation";
  const usage=termUses([term],file,paper).get(term.id)!;
  expect(usage.map(u => [u.region.id,u.status])).toEqual([[a,"confirmed"],[d,"suggested"]]);
  term.boundary="block";
  expect(termUses([term],file,paper).get(term.id)?.map(u=>u.region.id)).toEqual([a,b]);
  term.ignored=[b];
  expect(definitionsByRegion([term],file,paper).has(b)).toBe(false);
});
it("pauses inherited definitions for conflicting contexts without changing confirmed notes", () => {
  const {term,file,a,b,c} = build();
  term.policy="inherit";
  term.boundary="paper";
  const second={...term,id:"redefined",ids:[c],meaning:"velocity"};
  const uses=termUses([term,second],file,paper);
  expect(uses.get(term.id)?.find(u=>u.region.id===b)?.status).toBe("ambiguous");
  const descriptions=definitionsByRegion([term,second],file,paper);
  expect(descriptions.has(b)).toBe(false);
  expect(descriptions.get(a)).toHaveLength(1);
  expect(descriptions.get(c)?.[0]).toContain("velocity");
});

it("reports the first confirmed anchor even if the next one comes earlier in the article", () => {
  const {term,file,a,c} = build();
  term.ids = [c,a];
  const hints=definitionsByRegion([term],file,paper);
  expect(hints.get(a)?.[0]).toContain("最初标注于 appendix");
  expect(hints.get(c)?.[0]).not.toContain("最初标注于");
});

it("keeps the preview within the pane and off the active block when there is room", () => {
  const view = {left:250,right:1100,top:124,bottom:900};
  const port = {left:850,right:870,top:230,bottom:250};
  const box = {left:680,right:868,top:165,bottom:400};
  const left = termPlacement(view,box,port)!;
  expect(left.left).toBeGreaterThanOrEqual(view.left);
  expect(left.left + left.width).toBeLessThan(box.left);
  const below = termPlacement(view,{...box,left:255},port)!;
  expect(below.top).toBeGreaterThan(box.bottom);
  const above = termPlacement(view,{...box,left:255,top:605,bottom:840},{...port,top:710,bottom:730})!;
  expect(above.above).toBe(true);
  expect(above.top).toBeLessThan(605);
  expect(above.top-above.maxHeight).toBeGreaterThan(view.top);
});

