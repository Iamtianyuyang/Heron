import { addCodeBlock, codeKey, connectBlocks } from "./blockMap";
import type { CodeAnchor, TheoryLinksFile } from "./types";

/** Whole lines have columns too. Only sub-line anchors and exact named
 * symbols get a paired mark. Re-evaluate against the resolved line. */
export function isInlineAnchor(code: CodeAnchor, line: string) {
  if (code.start !== code.end || !code.startColumn || !code.endColumn || !code.snippet.trim()) return false;
  return code.startColumn > 1 || code.endColumn <= line.length || code.symbol === code.snippet;
}

/** A single registry replacement means undo will never leave a stray new block. */
export function pairParameter(file: TheoryLinksFile, regionId: string, code: CodeAnchor) {
  const owner = file.regions.find(r => r.id === regionId && !r.muted);
  if (!owner) throw new Error("原文已变化，请重新选择");
  const key = codeKey(code);
  const existing = [...(file.codeBlocks ?? []), ...file.links].find(item => codeKey(item.code) === key);
  const { file:next, block } = existing ? {file,block:existing} : addCodeBlock(file, code, owner.color ?? undefined);
  return connectBlocks(next, {side:"theory", id:regionId}, {side:"code", id:block.id});
}

interface ParameterMatch {
  id: string;
  regionId: string;
  key: string;
  line: number;
  name: string;
  tone: number;
}
export interface ParameterMark extends ParameterMatch { number: number }

/** Derive the labels in registry order, independent of the viewport, CSS zoom and scroll. */
export function parameterMarks(matches: ParameterMatch[]) {
  const byLink = new Map<string,ParameterMark>();
  const byPaper = new Map<string,ParameterMark[]>();
  const unique = new Map<string,ParameterMark>();
  for (const match of matches) {
    const shared = unique.get(match.key);
    const mark = { ...match, number:shared?.number ?? unique.size + 1, tone:shared?.tone ?? match.tone };
    unique.set(match.key,mark);
    byLink.set(match.id,mark);
    const group = byPaper.get(mark.regionId) ?? [];
    if (!group.some(m => m.number === mark.number)) group.push(mark);
    byPaper.set(mark.regionId,group);
  }
  return {byLink,byPaper};
}

/** Number chips stay in a single column beside each pane. Reserve ports
 * before placing chips, so a conventional connection remains draggable. */
export function markerLane(top:number, bottom:number, ports:number[], wires:[number,number][] = []) {
  let space = [{ lo:top + 9, hi:bottom - 9 }];
  function reserve(y:number, clearance:number) {
    space = space.flatMap(({lo,hi}) => [
      {lo,hi:Math.min(hi,y-clearance)},
      {lo:Math.max(lo,y+clearance),hi},
    ].filter(span => span.lo <= span.hi));
  }
  for (const y of ports) reserve(y,21);
  const clearOfPorts = space;
  for (const [a,b] of wires) reserve((a+b)/2, (b-a)/2+12);
  // A dense fan can occupy the whole pane. Keep numbers usable in that case.
  if (!space.length) space = clearOfPorts;
  return (target:number) => {
    let best:number | undefined;
    for (const {lo,hi} of space) {
      const y=Math.min(hi,Math.max(lo,target));
      if (best == null || Math.abs(y-target)<Math.abs(best-target)) best=y;
    }
    if (best != null) reserve(best,19);
    return best;
  };
}
