import { boxBetween, type Bounds, type Point } from "./blockDrawing";
import { codeKey } from "./blockMap";
import type { TheoryLinksFile } from "./types";

/** The visible editor can choose any link as the representative of a shared block.
 * Index all its aliases, including links to a different paper or source tab. */
export function connectionsByBlock(file?: TheoryLinksFile) {
  const result = new Map<string, string[]>();
  if (!file) return result;
  const papers = new Set(file.regions.filter(r => !r.muted).map(r => r.id));
  const bySource = new Map<string, string[]>();
  for (const link of file.links) {
    if (link.muted || !link.regionId || !papers.has(link.regionId)) continue;
    const paper = result.get(link.regionId) ?? [];
    paper.push(link.id);
    result.set(link.regionId, paper);
    const key = codeKey(link.code);
    const source = bySource.get(key) ?? [];
    source.push(link.id);
    bySource.set(key, source);
    result.set(link.id, source);
  }
  for (const block of file.codeBlocks ?? []) {
    result.set(block.id, bySource.get(codeKey(block.code)) ?? []);
  }
  return result;
}

/** Translate all four edges together. Clipping each corner would shrink the selection. */
export function moveBox(box: Bounds, dx: number, dy: number, outer: Bounds) {
  const x = Math.min(outer.right - box.right, Math.max(outer.left - box.left, dx));
  const y = Math.min(outer.bottom - box.bottom, Math.max(outer.top - box.top, dy));
  return boxBetween({x:box.left+x, y:box.top+y}, {x:box.right+x, y:box.bottom+y}, outer);
}

export function overlap(a: Bounds, b: Bounds, gap = 0) {
  return a.left < b.right + gap && b.left < a.right + gap &&
    a.top < b.bottom + gap && b.top < a.bottom + gap;
}

/** Prefer a superscript next to the actual symbol. Try both ends, then scan
 * nearby gaps in print. A caller can fall back to a margin on dense pages. */
export function nearestBadge(
  word: Bounds, view: Bounds, hits: (box: Bounds) => boolean, width: number,
): Point | undefined {
  const half = width/2;
  const mid = (word.top + word.bottom)/2;
  const right = word.right + 3 + half;
  const left = word.left - 3 - half;
  const ys = [word.top-10, mid, word.bottom+10];
  const xs = [right, word.right-half, word.left+half, (word.left+word.right)/2, left];
  function clear(x:number, y:number) {
    const box = {left:x-half, top:y-8, right:x+half, bottom:y+8};
    return box.left >= view.left && box.top >= view.top && box.right <= view.right &&
      box.bottom <= view.bottom && !overlap(box, word, 1) && !hits(box);
  }
  for (const y of ys) for (const x of xs) if (clear(x,y)) return {x,y};
  let best: Point | undefined;
  let distance = 48;
  for (let i=-10; i<=10; i++) for (let j=-10; j<=10; j++) {
    for (const end of [word.right,word.left]) {
      const x = end+i*4, y = mid+j*4;
      const score = Math.hypot(i*4, j*4) + (end===word.left ? 3 : 0);
      if (score < distance && clear(x,y)) {
        best = {x,y};
        distance = score;
      }
    }
  }
  return best;
}
