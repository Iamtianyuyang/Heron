import {expect, it} from "vitest";
import { coversInk, inkBands, layoutNotes, placeMarginNote } from "../marginNotes";
import { noteHeight } from "../notePlacement";
import type { TheoryRegion } from "../types";

const page = {left:30, top:-120, right:830, bottom:980};
const view = {left:25, top:10, right:850, bottom:710};
function pageInk(left=38,right=168) {
  const pixels = new Uint8ClampedArray(200*275*4).fill(255);
  for(let y=0;y<275;y++) for(let x=left;x<right;x++) {
    pixels[(y*200+x)*4+2] = 0;
  }
  return inkBands(pixels,200,275);
}
function editBitmap(bands:ReturnType<typeof pageInk>, edit:(bits:Uint8Array,stride:number)=>void) {
  const stride=Math.ceil(bands.width/2);
  edit(bands.bits!,stride);
  bands.prefix=undefined;
  bands.sum=undefined;
  bands.freeRun=undefined;
}

it("rejects a single ink sample in a blank gap, also at the edge of an odd-sized raster",()=>{
  const rgba=new Uint8ClampedArray(101*81*4).fill(255);
  rgba[(80*101+100)*4]=0;
  rgba[(40*101+50)*4+1]=130;
  const bands=inkBands(rgba,101,81);
  const sheet={left:15,right:419,top:20,bottom:344};
  expect(coversInk({left:200,right:240,top:165,bottom:195},sheet,bands)).toBe(true);
  expect(coversInk({left:390,right:419,top:330,bottom:344},sheet,bands)).toBe(true);
  expect(coversInk({left:170,right:205,top:165,bottom:195},sheet,bands)).toBe(false);
  expect(coversInk({left:170,right:205,top:165,bottom:195},sheet,{...bands,bits:undefined})).toBe(true);
});

it("uses rendered ink including images, not the presence of selectable text",()=>{
  const bands=pageInk();
  const pos=placeMarginNote(85,page,view,bands,[],4)!;
  expect(pos.left).toBeGreaterThan(30);
  expect(pos.top).toEqual(85);
  expect(pos.right).toBeLessThan(30+38*4);
  expect(pos.bottom).toBeLessThan(710);
  expect(placeMarginNote(85,page,view,pageInk(0,199),[],4)).toBeUndefined();
  expect(placeMarginNote(85,page,view,pageInk(5,160),[],4)!.left).toBeGreaterThan(30+160*4);
});
it("prefers a wide readable blank and keeps a narrow-margin summary complete",()=>{
  const bands=pageInk();
  // Remove a real horizontal band from both the extent profile and bitmap.
  for(let y=50;y<111;y++){bands.left[y]=200;bands.right[y]=0;}
  editBitmap(bands,(bits,stride)=>{
    for(let row=25;row<56;row++)for(let x=0;x<stride;x++){
      const index=row*stride+x;bits[index>>3]&=~(1<<(index&7));
    }
  });
  const summary="用融合内核在片上分块完成缩放点积和 softmax，避免把完整注意力矩阵写回 HBM。";
  const wide=placeMarginNote(130,page,view,bands,[],10,true,summary)!;
  expect(wide.right-wide.left).toBe(204);
  expect(wide.lines).toBeLessThan(7);
  expect(wide.bottom-wide.top).toBe(noteHeight(wide.lines));
  expect(coversInk(wide,page,bands,4)).toBe(false);

  const narrowPage={left:271,right:809,top:148,bottom:844};
  const narrowViewport={left:265,right:827,top:122,bottom:837};
  const narrow=placeMarginNote(226,narrowPage,narrowViewport,pageInk(35,165),[],10,true,summary)!;
  expect(narrow.right-narrow.left).toBeLessThan(100);
  expect(narrow.lines).toBeGreaterThan(7);
  expect(narrow.lines).toBeLessThanOrEqual(14);
  expect(noteHeight(narrow.lines)).toBeGreaterThan(153);
  expect(coversInk(narrow,narrowPage,pageInk(35,165),4)).toBe(false);
});
it("turns a dense paper into a full-width callout between printed lines instead of a vertical strip",()=>{
  const bands=pageInk();
  for(let y=70;y<85;y++){bands.left[y]=200;bands.right[y]=0;}
  editBitmap(bands,(bits,stride)=>{
    for(let row=35;row<43;row++)for(let x=0;x<stride;x++){
      const index=row*stride+x;bits[index>>3]&=~(1<<(index&7));
    }
  });
  const summary="用融合内核在片上分块完成缩放点积和 softmax，避免把完整注意力矩阵写回 HBM。";
  const note=placeMarginNote(180,page,view,bands,[],9,true,summary)!;
  expect(note.inline).toBe(true);
  expect(note.lines).toBe(1);
  expect(note.right-note.left).toBeGreaterThan(500);
  expect(note.bottom-note.top).toBe(24);
  expect(coversInk(note,page,bands,0)).toBe(false);
});
it("stacks simultaneous notes and avoids drawings, links and the cropped part of a page",()=>{
  const bands=pageInk();
  const first=placeMarginNote(56,page,view,bands,[],3)!;
  const second=placeMarginNote(61,page,view,bands,[first],4)!;
  expect(second.top>=first.bottom+6 || second.left>first.right).toBe(true);
  const stacked=placeMarginNote(61,page,view,bands,[first],4,true)!;
  expect(stacked.left).toBe(first.left);
  expect(stacked.top).toBeGreaterThanOrEqual(first.bottom+8);
  const left={left:40,top:0,right:180,bottom:800};
  const third=placeMarginNote(12,page,view,bands,[left],3)!;
  expect(third.left).toBeGreaterThan(30+168*4);
  const cropped={...view,left:165,right:695};
  expect(placeMarginNote(85,page,cropped,bands,[],3)).toBeUndefined();
  const low=placeMarginNote(688,page,view,bands,[],5)!;
  expect(low.bottom).toBeLessThanOrEqual(view.bottom);
  expect(low.top).toBeGreaterThan(550);
});
it("never leaves a page to fit a long note or overprints a nearby graph",()=>{
  const short={...page,top:15,bottom:41};
  expect(placeMarginNote(20,short,view,pageInk(),[],8)).toBeUndefined();
  const bands=pageInk();
  bands.left[60]=0;
  editBitmap(bands,(bits,stride)=>{
    for(let x=0;x<168;x++){const index=30*stride+x;bits[index>>3]|=1<<(index&7);}
  });
  const note=placeMarginNote(90,page,view,bands,[],8)!;
  expect(note.top>120 || note.left>30+168*4).toBe(true);
});

it("uses a 79px printed margin without covering a single printed glyph",()=>{
  const narrow={left:271,right:809,top:148,bottom:844};
  const viewport={left:265,right:827,top:122,bottom:837};
  const result=placeMarginNote(226,narrow,viewport,pageInk(35,165),[],4,true);
  expect(result?.left).toBeGreaterThan(271);
  expect(result?.right).toBeLessThan(366);
  expect(result?.top).toBeLessThan(290);
});

it("uses free space beside a Markdown column narrower than a full note",()=>{
  const viewport=new DOMRect(0,0,1000,640);
  const reader=document.createElement("div");
  const column=document.createElement("article");
  column.className="doc-markdown";
  column.getBoundingClientRect=()=>new DOMRect(165,0,670,640);
  reader.appendChild(column);
  const cards=new Map([["r",{summary:"A short note"} as TheoryRegion]]);
  const result=layoutNotes(reader,viewport,viewport,[{id:"r",page:0,y:65}],cards);
  expect(result.overflow).toEqual([]);
  expect(result.placed[0].box).toMatchObject({left:33,top:65});
  expect(result.placed[0].box.right).toBeLessThanOrEqual(157);
});

it("finds a blank band above or below a chart even when the edge profile at the anchor is full",()=>{
  const bands=pageInk(0,200);
  for(let y=71;y<110;y++){
    bands.left[y]=200;bands.right[y]=0;
  }
  editBitmap(bands,(bits,stride)=>{
    for(let row=35;row<55;row++)for(let x=0;x<stride;x++){
      const index=row*stride+x;bits[index>>3]&=~(1<<(index&7));
    }
  });
  const result=placeMarginNote(101,page,view,bands,[],3,true);
  expect(result?.top).toBeGreaterThanOrEqual(164);
  expect(result?.bottom).toBeLessThan(320);
});
