import { expect, it } from "vitest";
import { noteBox, noteShift, validNoteLayout } from "../noteLayout";

const view = {width:1060,height:800,margin:240,y:195};
const raw = {x:58,offset:30,width:308,height:180};

it("keeps a moved card on its anchor without crossing the margin or leaving its viewport", () => {
  const moved = noteShift(raw,view,"move",102,23);
  expect(noteBox(moved,view)).toEqual({left:400,top:248,width:308,height:180});
  expect(noteBox(moved,{...view,y:245}).top).toBe(298);
  expect(noteBox(moved,{...view,margin:0,width:250,height:140})).toEqual({left:30,top:6,width:210,height:128});
  expect(noteBox(moved,view)).toEqual({left:400,top:248,width:308,height:180});
});

it("caps resize at the document edges, ignoring malformed local preferences", () => {
  const stretched = noteShift(raw,view,"size",2000,2000);
  const box = noteBox(stretched,view);
  expect(box.left+box.width).toBe(view.width-10);
  expect(box.top+box.height).toBe(view.height-6);
  expect(validNoteLayout(raw)).toBe(true);
  expect(validNoteLayout({ ...raw, offset: null })).toBe(false);
  expect(validNoteLayout({ ...raw, width: Infinity })).toBe(false);
});
