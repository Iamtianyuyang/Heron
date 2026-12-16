import { expect, it } from "vitest";
import { fitMarginDrop, preferredBox, readMarginPositions, saveMarginPosition, type NoteSurface, fitNoteAt, noteHeight } from "../notePlacement";

const page = { left: 20, right: 820, top: -160, bottom: 1040 };
const view = { left: 10, right: 880, top: 100, bottom: 880 };
const surface: NoteSurface = { page: 4, paper: page, view, anchor: 164, blocked: () => false };
const box = { left: 60, right: 180, top: 200, bottom: 270 };

it("restores PDF positions from page coordinates across scrolling and zoom", () => {
  const saved = saveMarginPosition(box, surface);
  expect(saved).toEqual({ page: 4, x: .05, y: .3, width: .15 });
  const zoomed = { ...surface, paper: { left: 40, right: 1240, top: -230, bottom: 1570 } };
  expect(preferredBox(saved, zoomed)).toEqual({ left: 100, top: 310, width: 180 });
  expect(preferredBox(saved, { ...surface, anchor: 700 })).toEqual({ left: 60, top: 200, width: 120 });
});

it("keeps markdown notes offset from the anchor, including upward moves", () => {
  const area = { ...surface, page: 0, anchor: 320 };
  const saved = saveMarginPosition(box, area);
  expect(saved.y).toBe(-.1);
  expect(preferredBox(saved, { ...area, anchor: 380 }).top).toBe(260);
});

it("only restores finite geometry and does not retain note text in layout state", () => {
  const good = saveMarginPosition(box, surface);
  const entries = readMarginPositions([false, {}, [], ["r",null], ["a",{...good,page:1.2}],
    ["b",{...good,x:2}], ["c",{...good,width:0}], ["d",{...good,y:-.1}], ["e",{...good,y:NaN}],
    ["r",{...good,summary:"never store this"}], ["link-note:c",{...good,page:0,y:-.2}]]);
  expect([...entries]).toEqual([["r",good],["link-note:c",{...good,page:0,y:-.2}]]);
  expect(readMarginPositions({ entries }).size).toBe(0);
});

it("keeps an exact free drop and snaps around printed ink, other notes and viewport edges", () => {
  const height = () => 70;
  const target = { left: 60, top: 200, width: 120 };
  expect(fitMarginDrop(surface, [], target, height)).toEqual(box);
  const beside = fitMarginDrop(surface, [box], target, height)!;
  expect(beside.bottom <= box.top - 8 || beside.top >= box.bottom + 8 || beside.left >= box.right + 8).toBe(true);
  const safe = fitMarginDrop({ ...surface, blocked: b => b.right > 128 && b.left < 710 },
    [], { left: 64, top: -1000, width: 180 }, height)!;
  expect(safe.right).toBeLessThanOrEqual(128);
  expect(safe.left).toBeGreaterThanOrEqual(page.left);
  expect(safe.top).toBeGreaterThanOrEqual(view.top + 8);
  expect(safe.right-safe.left).toBeGreaterThanOrEqual(70);
});

it("falls back without guessing when there is no usable whitespace", () => {
  const wanted = { left: 60, top: 200, width: 120 };
  expect(fitMarginDrop({ ...surface, blocked: () => true }, [], wanted, () => 70)).toBeUndefined();
  expect(fitMarginDrop({ ...surface, view: { ...view, right: 85 } }, [], wanted, () => 70)).toBeUndefined();
  expect(fitMarginDrop(surface, [], wanted, () => 800)).toBeUndefined();
});

it("retains a two-line drop in a small band instead of jumping to the distant full-height slot",()=>{
  const paper={left:0,right:512,top:0,bottom:664};
  const area={page:1,paper,view:{...paper,left:-30,right:540},anchor:86,
    blocked:(r:typeof box)=>r.right>126 || !(r.top>=80&&r.bottom<159 || r.top>=220&&r.bottom<292 || r.top>410)};
  const wanted={left:3,top:226,width:116};
  const preview=fitNoteAt(area,[],wanted,2,{width:116,height:63});
  const placed=fitNoteAt(area,[],wanted,7);
  expect(placed).toEqual(preview);
  expect(placed).toMatchObject({left:3,top:226,lines:2});
  expect(fitNoteAt(area,[],preferredBox(saveMarginPosition(placed!,area),area),7)).toEqual(placed);
});

it("keeps a visible manual drop out of invisible header and footer whitespace",()=>{
  const paper={left:20,right:420,top:-200,bottom:320};
  const view={left:0,right:446,top:0,bottom:200};
  const area={page:1,paper,view,anchor:65,
    blocked:(r:typeof box)=>r.right>55 && r.left<385 && r.bottom>-100 && r.top<220};
  const target={left:28,top:65,width:96};
  expect(fitNoteAt({...area,view:{...view,top:paper.top,bottom:paper.bottom}},[],target,2,undefined,view)).toBeUndefined();
  expect(fitNoteAt({...area,blocked:()=>false},[],target,4)).toMatchObject({top:65,lines:4});
});

it("keeps the full annotation, not only its edge, inside the scrolling viewport",()=>{
  const paper={left:20,right:820,top:25,bottom:1016};
  const view={left:259,right:1078,top:122,bottom:977};
  const area={page:4,paper,view,anchor:319,blocked:()=>false};
  // The stored old point is mostly hidden behind the header. It must snap
  // down into view instead of leaving the controls and centre unreachable.
  const fit=fitNoteAt(area,[],{left:981,top:33,width:70},10,undefined,view)!;
  expect(fit.top).toBeGreaterThanOrEqual(view.top+8);
  expect(fit.bottom).toBeLessThanOrEqual(view.bottom-8);
  expect(fit.lines).toBe(10);
});

it("round-trips a horizontal callout without shrinking it during a drag",()=>{
  const area={...surface,inline:true,blocked:()=>false};
  const callout={left:100,right:684,top:230,bottom:254};
  const saved=saveMarginPosition(callout,area);
  expect(saved.inline).toBe(true);
  expect(readMarginPositions([["note",saved]]).get("note")).toEqual(saved);
  const restored=fitNoteAt(area,[],preferredBox(saved,area),1,{width:584,height:24});
  expect(restored).toMatchObject({left:100,top:230,lines:1,inline:true});
  expect(restored!.right-restored!.left).toBe(584);
  expect(restored!.bottom-restored!.top).toBe(24);
  const snapped=fitNoteAt({...area,blocked:box=>box.top<500},[],{left:100,top:230,width:584},1,{width:584,height:24})!;
  expect(snapped).toMatchObject({left:100,lines:1,inline:true});
  expect(snapped.top).toBeGreaterThanOrEqual(500);
  expect(snapped.right-snapped.left).toBe(584);
  expect(snapped.bottom-snapped.top).toBe(24);
});

it("finds a narrow clear row for a wide callout after the pointer moves far from its drop",()=>{
  const area={...surface,inline:true,blocked:(candidate:typeof box)=>
    !((candidate.top>=250 && candidate.bottom<=274) ||
      (candidate.top>=650 && candidate.bottom<=674))};
  const dragged=fitNoteAt(area,[],{left:100,top:320,width:584},1,{width:584,height:24})!;
  expect(dragged).toMatchObject({left:100,top:250,lines:1,inline:true});
  expect(dragged.right-dragged.left).toBe(584);
  expect(dragged.bottom-dragged.top).toBe(24);
  const below=fitNoteAt(area,[],{left:100,top:610,width:584},1,{width:584,height:24})!;
  expect(below).toMatchObject({left:100,top:650,lines:1,inline:true});
  expect(below.right-below.left).toBe(584);
});

it("keeps a complete ordinary research note taller than seven lines in a narrow margin",()=>{
  const paper={left:271,right:809,top:148,bottom:844};
  const area={page:4,paper,view:{left:265,right:827,top:122,bottom:837},anchor:226,blocked:()=>false};
  const target={left:281,top:226,width:70};
  const placed=fitNoteAt(area,[],target,10)!;
  expect(placed.lines).toBe(10);
  expect(placed.bottom-placed.top).toBe(noteHeight(10));
  expect(placed.bottom-placed.top).toBeGreaterThan(153);
});
