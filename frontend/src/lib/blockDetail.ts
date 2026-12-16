import { addPaperBlock } from "./blockMap";
import { areaRect, boxBetween, encloses, glyphsInBox, pageArea, type Bounds, type Point } from "./blockDrawing";
import type { PageArea, TheoryLinksFile, TheoryRange, TheoryRegion } from "./types";

export interface Glyph {
  box: PageArea;
  value: string;
}

const width = (b: Bounds) => b.right - b.left;
const height = (b: Bounds) => b.bottom - b.top;
export const samePage = (a: PageArea, b: PageArea) => a.digest === b.digest && a.page === b.page;
const clip = (parent: PageArea, b: Bounds): PageArea => ({
  ...parent, left: Math.max(b.left, parent.left), right: Math.min(b.right,parent.right),
  top: Math.max(b.top,parent.top), bottom: Math.min(b.bottom,parent.bottom),
});
const sameBox = (a: PageArea,b: PageArea) => samePage(a,b) && encloses(a,b,1) && encloses(b,a,1);

export function paperGlyphs(page: HTMLElement, parent: PageArea): Glyph[] {
  const layer = page.querySelector<HTMLElement>(".pdf-text");
  if (!layer) return [];
  const pageRect = page.getBoundingClientRect();
  const glyphs: Glyph[] = [];
  for (const item of glyphsInBox(layer,areaRect(parent,pageRect))) {
    // Switching to manual selection is preferable to advertising partial text.
    if (glyphs.length >= 1200) return [];
    const box = clip(parent,pageArea(item.rect,pageRect,parent.page,parent.digest));
    if (width(box)>0 && height(box)>0) glyphs.push({ box, value: item.glyph });
  }
  return glyphs;
}

export function atPoint(parent: PageArea, viewport: Bounds, point: Point): Point {
  const ratio = (v: number) => Math.min(1, Math.max(0, v));
  return {
    x: parent.left + Math.round(width(parent)*ratio((point.x-viewport.left)/Math.max(1,width(viewport)))),
    y: parent.top + Math.round(height(parent)*ratio((point.y-viewport.top)/Math.max(1,height(viewport)))),
  };
}

export function detailStyle(parent: PageArea, b: Bounds) {
  return {
    left: (b.left-parent.left)*100/width(parent)+"%",
    top: (b.top-parent.top)*100/height(parent)+"%",
    width: width(b)*100/width(parent)+"%",
    height: height(b)*100/height(parent)+"%",
  };
}

export function spanOf(glyphs: Glyph[]): PageArea | undefined {
  if (!glyphs.length) return;
  const box = { ...glyphs[0].box };
  for (const {box:next} of glyphs) {
    if (!samePage(box,next)) return;
    box.left=Math.min(box.left,next.left);
    box.top=Math.min(box.top,next.top);
    box.right=Math.max(box.right,next.right);
    box.bottom=Math.max(box.bottom,next.bottom);
  }
  return box;
}

export function detailFromPointer(
  parent: PageArea, from: Point, to: Point, glyphs: Glyph[], tap: boolean,
): PageArea | undefined {
  if (tap) {
    // Superscripts and base letters can share a hit area. Take the smaller.
    return glyphs.map(g=>g.box).filter(b=>from.x>=b.left && from.x<=b.right && from.y>=b.top && from.y<=b.bottom)
      .sort((a,b)=>width(a)*height(a)-width(b)*height(b))[0];
  }
  const bounds=boxBetween(from,to,parent);
  const selected=glyphs.filter(({box:b})=>{
    const x=(b.left+b.right)/2, y=(b.top+b.bottom)/2;
    return x>=bounds.left && x<=bounds.right && y>=bounds.top && y<=bounds.bottom;
  });
  if (selected.length) return spanOf(selected);
  if (bounds.width>1 && bounds.height>1) return clip(parent,bounds);
}

// Only traverse explicit children on the same page. A coincident annotation
// in another branch, paper, or edition must not claim the new symbol.
export function detailParent(regions: TheoryRegion[], id: string, area: PageArea): string {
  const root=regions.find(r=>r.id===id && !r.muted);
  const outer=root?.theory.area;
  if (!root || !outer || !samePage(outer,area) || !encloses(outer,area) || width(area)<1 || height(area)<1) {
    throw new Error("位置已变化，请重新选中原来的框。");
  }
  if (sameBox(outer,area)) throw new Error("请选择外框内的一部分。");
  const seen=new Set([id]);
  let parent=id;
  while (true) {
    const children=regions.filter(r=>r.parentId===parent && !r.muted && r.theory.path===root.theory.path &&
      r.theory.area && samePage(r.theory.area,area) && encloses(r.theory.area,area));
    if (!children.length) return parent;
    if (children.some(r=>sameBox(r.theory.area!,area))) throw new Error("这个位置已有子块，请直接选中。");
    if (children.length!==1 || seen.has(children[0].id)) throw new Error("存在重叠的外框，请先选择要细分的子块。");
    parent=children[0].id;
    seen.add(parent);
  }
}

export function insertDetail(file: TheoryLinksFile,id: string,theory: TheoryRange,label: string,quoteArea?:PageArea) {
  if (!theory.area || !file.regions.some(r=>r.id===id && r.theory.path===theory.path)) {
    throw new Error("原文位置已切换，请重新选择。");
  }
  // Measured bounds can validate a legacy quote but never override a saved
  // rectangle. addPaperBlock receives the unchanged, persisted parent.
  const regions = quoteArea ? file.regions.map(r => r.id === id && !r.theory.area
    ? {...r,theory:{...r.theory,area:quoteArea}} : r) : file.regions;
  const parent=detailParent(regions,id,theory.area);
  const title=label.trim();
  if (!title || new TextEncoder().encode(title).length>200) throw new Error("请填写块名，最长 200 字节。");
  return addPaperBlock(file,theory,title,parent);
}
