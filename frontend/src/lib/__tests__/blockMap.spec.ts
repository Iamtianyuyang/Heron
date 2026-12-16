import { expect, it } from "vitest";
import {
  addCodeBlock, addPaperBlock, changePaperBlock, codeKey, connectBlocks, disconnectBlocks, relocatePaper, linkSelection, moveWire, planWireMove, removeBlock, resizeCodeBlock, selections,
} from "../blockMap";
import { areaRect, boxBetween, resizePoint, encloses, innermost, pageArea, spreadPorts, wireDrop } from "../blockDrawing";
import { theoryLinksBinding, theoryLinksView } from "../tauriBridge";
import type { TheoryLinksFile, TheoryRange } from "../types";

const empty: TheoryLinksFile = { schema: 4, regions: [], links: [], evidence: [] };
const quote = { text: "", ordinal: 1, prefix: "", suffix: "", hash: "sha256:chart" };
const paper: TheoryRange = {
  path: "papers/sample.pdf", heading: [], start: quote, end: quote,
  area: { page: 3, left: 0, top: 5, right: 50000, bottom: 60000, digest: "a".repeat(64) },
};
const code = {
  path: "code/sample.py", start: 20, end: 20, startColumn: 4, endColumn: 5,
  snippet: "x", hash: "sha256:x", symbol: null, language: null,
};
function blocks() {
  const a = addPaperBlock(empty, paper, "a", null);
  const b = addCodeBlock(a.file, code);
  return { file: b.file, a: { side: "theory" as const, id: a.block.id }, b: { side: "code" as const, id: b.block.id } };
}

it("round-trips an unlinked chart and single-variable block including its columns", () => {
  const { file } = blocks();
  const wire = theoryLinksBinding(file);
  expect(wire.code_blocks?.[0].code.start_column).toBe(4);
  const persisted = JSON.parse(JSON.stringify(wire));
  expect(theoryLinksView({ path: "theory/links.yaml", hash: "", file: persisted, exists: true, warnings: [], skipped_records: 0 }).file).toEqual(file);
});

it("connects in either direction and keeps both endpoints and colors after the last detach", () => {
  const { file, a, b } = blocks();
  const connected = connectBlocks(file, b, a);
  expect(file.links).toEqual([]);
  expect(connected.link.regionId).toBe(a.id);
  expect(connected.link.code).toEqual(code);
  expect(() => connectBlocks(connected.file, a, b)).toThrow(/已经连上/);
  expect(() => connectBlocks(file, b, b)).toThrow(/另一侧/);
  expect(() => removeBlock(connected.file, b)).toThrow(/断开/);
  expect(disconnectBlocks(connected.file, connected.link.id)).toEqual(file);
});

it("preserves other lines on a shared endpoint and does not discard notes or evidence", () => {
  const { file, a, b } = blocks();
  const first = connectBlocks(file, a, b);
  const child = addPaperBlock(first.file, paper, "nested", a.id);
  expect(child.block.color).not.toEqual(child.file.regions[0].color);
  const second = connectBlocks(child.file, b, { side: "theory", id: child.block.id });
  const kept = disconnectBlocks(second.file, first.link.id);
  expect(kept.links).toEqual([second.link]);
  expect(kept.codeBlocks).toHaveLength(1);
  const evidence = [{ linkId: second.link.id, id: "test", path: "test.log", regionId: null, note: "", createdAt: "" }];
  expect(() => disconnectBlocks({ ...kept, evidence }, second.link.id)).toThrow(/证据/);
  expect(() => disconnectBlocks({ ...kept, links: [{ ...second.link, note: "proof" }] }, second.link.id)).toThrow(/笔记/);
  expect(removeBlock(kept, a).regions[0].parentId).toBeNull();
});

it("keeps the same symbol at different columns distinct and guards invalid titles", () => {
  const { file, a } = blocks();
  expect(() => addCodeBlock(file, code)).toThrow(/已有/);
  const shifted = { ...code, startColumn: 6, endColumn: 7 };
  expect(codeKey(shifted)).not.toEqual(codeKey(code));
  expect(addCodeBlock(file, shifted).file.codeBlocks).toHaveLength(2);
  expect(() => changePaperBlock(file, a.id, { label: "长".repeat(70) })).toThrow(/200/);
  expect(changePaperBlock(file, a.id, { label: " x " }).regions[0].label).toBe("x");
});

it("can wrap an existing paper block without mutating the previous tree", () => {
  const { file } = blocks();
  const larger = { ...paper, area: { ...paper.area!, right: 600000, bottom: 800000 } };
  const outer = addPaperBlock(file, larger, "outer", null);
  expect(file.regions[0].parentId).toBeNull();
  expect(outer.file.regions[0].parentId).toBe(outer.block.id);
  const tooSmall = { ...paper, area: { ...paper.area!, bottom: 20 } };
  expect(() => changePaperBlock(outer.file, outer.block.id, { theory: tooSmall })).toThrow(/子块/);
});

it("pairs a noncontiguous group in one immutable replacement or leaves it entirely alone", () => {
  const { file, a, b } = blocks();
  const extra = addCodeBlock(file, { ...code, start: 56, end: 56 });
  const c = { side:"code" as const, id: extra.block.id };
  const first = { paper:a.id, source:b.id };
  const second = { paper:a.id, source:c.id };
  expect(() => linkSelection(extra.file, [first, { ...second, source: "gone" }])).toThrow();
  expect(extra.file.links).toHaveLength(0);
  const result = linkSelection(extra.file, [first, second]);
  expect(result.links).toHaveLength(2);
  const suggested = selections(result.file, [a,b,c,{side:"code", id: result.links[0].id}]);
  expect(suggested.source).toHaveLength(2);
  expect(suggested.source[0].existing).toEqual([a.id]);
  expect(suggested.source[1].existing).toEqual([a.id]);
});

it("resizes a legacy anchor wherever it is shared, without adding standalone blocks or losing annotations", () => {
  const {file, a, b} = blocks();
  const first = connectBlocks(file, a, b);
  const child = addPaperBlock(first.file, paper, "child", a.id);
  const second = connectBlocks(child.file, b, {side:"theory", id:child.block.id});
  const other = { ...second.link, id: "unrelated", code: {...code, start: 29, end: 29} };
  const legacy = { ...second.file, codeBlocks: undefined, links: [{...first.link, note:"keep"},second.link,other] };
  const updated = resizeCodeBlock(legacy, first.link.id, {...code, start:24,end:24});
  expect(updated.links.map(l=>l.code.start)).toEqual([24,24,29]);
  expect(updated.links[0].note).toBe("keep");
  expect(updated.links[2]).toBe(other);
  expect(updated.codeBlocks).toBeUndefined();
  expect(legacy.links[0].code.start).toBe(20);
  expect(() => resizeCodeBlock(legacy,first.link.id,other.code)).toThrow(/已有/);
});

it("updates both wires and the code endpoint together, rejecting a duplicate destination", () => {
  const { file, a, b } = blocks();
  const extra = addCodeBlock(file, { ...code, start: 56, end: 56 });
  const child = addPaperBlock(extra.file,paper,"child",a.id);
  const group = linkSelection(child.file, [{paper:a.id,source:b.id},{paper:child.block.id,source:b.id}]);
  expect(() => resizeCodeBlock(group.file, b.id, extra.block.code)).toThrow(/已有/);
  const next = resizeCodeBlock(group.file, b.id, { ...code, start: 22, end: 22 });
  expect(next.links.map(l => l.code.start)).toEqual([22,22]);
  expect(next.codeBlocks?.[0].code.start).toBe(22);
  expect(group.file.links[0].code.start).toBe(20);
});

it("moves either end of one wire without creating, losing or silently merging a neighboring wire", () => {
  const {file,a,b} = blocks();
  const original = connectBlocks(file,a,b);
  const neighbor = addPaperBlock(original.file,paper,"other",null);
  const c = {side:"theory" as const, id:neighbor.block.id};
  const extra = addCodeBlock(neighbor.file,{...code,start:11,end:11});
  const d = {side:"code" as const, id:extra.block.id};
  const second = connectBlocks(extra.file,c,d);
  expect(planWireMove(second.file,original.link.id,d).allowed).toBe(true);
  const moved = moveWire(second.file,original.link.id,d);
  expect(planWireMove(moved.file,moved.link.id,c)).toMatchObject({allowed:false,hint:"目标已有关联"});
  expect(planWireMove(moved.file,moved.link.id,d)).toMatchObject({allowed:false,hint:"当前端点"});
  expect(planWireMove({...second.file,links:[{...original.link,note:"review"}]},original.link.id,c))
    .toMatchObject({allowed:false,hint:"请先处理备注"});
  expect(moved.file.links).toEqual([moved.link,second.link]);
  expect(moved.link.id).toBe(original.link.id);
  expect(moved.link.code.start).toBe(11);
  expect(moved.file.codeBlocks).toHaveLength(2);
  expect(() => moveWire(moved.file,moved.link.id,c)).toThrow(/已有连线/);
  expect(() => moveWire(moved.file,moved.link.id,d)).toThrow(/当前端点/);
  const other = moveWire(second.file,original.link.id,c);
  expect(other.link.regionId).toBe(c.id);
  expect(other.link.code).toEqual(code);
  expect(other.file.links[1]).toEqual(second.link);
  expect(second.file.links[0]).toEqual(original.link);
  expect(() => moveWire({...second.file,links:[{...original.link,note:"review"}]},original.link.id,c)).toThrow(/笔记/);
  // Before independently selectable blocks, a wire could own the only copy of its code anchor.
  const legacy = moveWire({...second.file,codeBlocks:[extra.block]},original.link.id,d);
  expect(legacy.file.codeBlocks?.some(block => block.code === original.link.code)).toBe(true);
});

const bounds = { left: 5, top: 20, bottom: 420, right: 305, width: 300, height: 400 };
it("clips a reversed drag to the original page and projects into a new viewport", () => {
  const box = boxBetween({x:155,y:220},{x:-10,y:120},bounds);
  const area = pageArea(box,bounds,2,"version");
  expect(area).toMatchObject({ left: 0, top: 250000, bottom: 500000, right: 500000 });
  expect(areaRect(area,bounds)).toEqual(box);
  expect(areaRect(area,{...bounds,width:600,height:800})).toMatchObject({ width:300, height:200, top:220 });
});

it("keeps a dragged corner under the pointer without inverting the box or crossing its family", () => {
  const corner = {x:120, y:220};
  const origin = {x:126, y:218};
  const fixed = {x:35, y:67};
  const inner = {left:60, right:90, top:80, bottom:170};
  expect(resizePoint(fixed, corner, origin, {x:142,y:240},bounds)).toEqual({x:136,y:242});
  expect(resizePoint(fixed, corner, origin, {x:-20,y:900},bounds,"x",inner)).toEqual({x:90,y:220});
  expect(resizePoint(corner, fixed, fixed, {x:199,y:999},bounds,undefined,inner)).toEqual({x:60,y:80});
  expect(resizePoint(corner, fixed, fixed, {x:199,y:999},bounds)).toEqual({x:116,y:216});
  expect(resizePoint(fixed, corner, origin, {x:900,y:900},bounds)).toEqual({x:305,y:420});
});

it("accepts a near miss only outside a block, with direct hits taking priority", () => {
  const parent = {rect:bounds};
  const child = {rect:boxBetween({x:35,y:120},{x:285,y:180},bounds)};
  expect(wireDrop([parent,child], {x:1, y:72}, "left")).toBe(parent);
  expect(wireDrop([parent,child], {x:38, y:113}, "left")).toBe(parent);
  expect(wireDrop([parent,child], {x:118, y:114}, "left")).toBe(parent);
  expect(wireDrop([parent,child], {x:38, y:14}, "left")).toBe(parent);
  expect(wireDrop([parent,child], {x:38, y:9}, "left")).toBeUndefined();
});

it("picks the symbol under the pointer before a neighboring glyph's edge", () => {
  const x={rect:boxBetween({x:55,y:120},{x:62,y:130},bounds)};
  const t={rect:boxBetween({x:63,y:120},{x:69,y:130},bounds)};
  expect(wireDrop([x,t], {x:64,y:125}, "right")).toBe(t);
  expect(wireDrop([t,x], {x:61,y:125}, "left")).toBe(x);
});

it("accepts either half of a port, including a child jack outside its rectangle", () => {
  const parent = { rect: bounds, portY: 180 };
  const child = { rect: boxBetween({x:62,y:210},{x:214,y:230},bounds), portY: 220 };
  for (const order of [[parent,child],[child,parent]]) {
    expect(wireDrop(order,{x:54,y:219},"left")).toBe(child);
    expect(wireDrop(order,{x:222,y:224},"right")).toBe(child);
    expect(wireDrop(order,{x:54,y:208},"left")).toBe(parent);
    expect(wireDrop(order,{x:120,y:218},"left")).toBe(child);
    expect(wireDrop(order,{x:bounds.left-1,y:180},"left")).toBe(parent);
    expect(wireDrop(order,{x:bounds.left-15,y:180},"left")).toBeUndefined();
  }
});

it("chooses the innermost box regardless of painting order and makes room for its port", () => {
  const parent = { rect: bounds, portY: 0 };
  const child = { rect: boxBetween({x:5,y:200},{x:296,y:240},bounds), portY: 0 };
  expect(encloses(parent.rect, child.rect)).toBe(true);
  for (const order of [[child,parent],[parent,child]]) {
    expect(innermost(order,{x:50,y:220})).toBe(child);
    expect(innermost(order,{x:50,y:222+40})).toBe(parent);
    spreadPorts(order,"left");
    expect(Math.abs(parent.portY-child.portY)).toBeGreaterThanOrEqual(24);
  }
});

it("transfers a protected connection's note and evidence to the passage only on explicit detach",()=>{
  const {file,a,b}=blocks();
  const {file:initial,link}=connectBlocks(file,a,b);
  const input = {...initial,links:[{...link,note:"parameter note"}],
    evidence:[{id:"proof",linkId:link.id,regionId:null,path:"test.log",note:"log",createdAt:""}]};
  expect(()=>disconnectBlocks(input,link.id)).toThrow();
  const result=disconnectBlocks(input,link.id,true);
  expect(result.links).toHaveLength(0);
  expect(result.codeBlocks).toEqual(input.codeBlocks);
  expect(result.regions[0].summary).toContain("parameter note");
  expect(result.evidence?.[0]).toEqual({...input.evidence[0],linkId:null,regionId:a.id});
  expect(input.regions[0].summary).toBe("");
  const tooLong={...input,regions:[{...input.regions[0],summary:"长".repeat(665)}]};
  expect(()=>disconnectBlocks(tooLong,link.id,true)).toThrow(/过长|超出/);
});

it("translates a nested paper family in one edit and refreshes each linked quotation",async()=>{
  const {file,a,b}=blocks();
  const child=addPaperBlock(file,{...paper,area:{...paper.area!,left:100,top:100,right:150,bottom:150}},"x",a.id);
  const connected=connectBlocks(child.file,{side:"theory",id:child.block.id},b);
  const target={...paper.area!,left:200,top:205,right:50200,bottom:60200};
  const after=await relocatePaper(connected.file,a.id,paper.area!,target,async area=>({
    ...paper,area,start:{...quote,text:"at "+area.left},
  }));
  expect(after.regions[0].theory.area).toEqual(target);
  expect(after.regions[1].theory.area).toEqual({...target,left:300,top:300,right:350,bottom:350});
  expect(after.regions[1].parentId).toBe(a.id);
  expect(after.links[0].theory.quote.text).toBe("at 300");
  expect(connected.file.links[0].theory.quote.text).toBe("");
  await expect(relocatePaper(connected.file,child.block.id,child.block.theory.area!,target,async area=>({...paper,area}))).rejects.toThrow();
  await expect(relocatePaper(connected.file,a.id,paper.area!,{...target,page:4},async area=>({...paper,area}))).rejects.toThrow();
});

it("does not print the same mirrored text twice when disconnected",()=>{
  const {file,a,b}=blocks();
  const {file:f,link}=connectBlocks(file,a,b);
  f.links[0].note=f.regions[0].summary="shared";
  expect(disconnectBlocks(f,link.id,true).regions[0].summary).toBe("shared");
});
