import type { CodeAnchor } from "./types";
import type { selections } from "./blockMap";
import { suggestPairs } from "./matchTable";

type Group = ReturnType<typeof selections>;

function enclosesCode(a: CodeAnchor, b: CodeAnchor) {
  if (a.path !== b.path) return false;
  const fromA = a.startColumn ?? 0, fromB = b.startColumn ?? 0;
  const toA = a.endColumn ?? Infinity, toB = b.endColumn ?? Infinity;
  return (a.start < b.start || (a.start === b.start && fromA <= fromB))
    && (a.end > b.end || (a.end === b.end && toA >= toB));
}

/** Only group a pair the reader explicitly selected. Never infer a range across a gap. */
export function outerCell({ paper, source }: Group) {
  if (paper.length < 2 || source.length < 2) return null;
  const roots = paper.filter(r => !paper.some(parent => parent.id === r.parentId));
  if (roots.length !== 1) return null;
  const root = roots[0];
  // Reject partial, cyclic and cross-document selections.
  const parents = new Map(paper.map(r => [r.id, r.parentId]));
  for (const r of paper) {
    if (r.theory.path !== root.theory.path) return null;
    let id: string | null | undefined = r.id;
    for (let n = 0; id && id !== root.id && n < parents.size; n++) id = parents.get(id);
    if (id !== root.id) return null;
  }
  const outer = source.filter(a => source.every(b => enclosesCode(a.code, b.code)));
  if (outer.length !== 1) return null;
  const column = source.indexOf(outer[0]);
  return { paperId: root.id, column, key: root.id + ":" + column, saved: outer[0].existing.includes(root.id) };
}

export function suggestCells(group: Group, outerOnly = false) {
  const {paper, source} = group;
  const outer = outerCell(group);
  if (outerOnly) return outer && !outer.saved ? [outer.key] : [];
  const rows = paper.filter(r => r.id !== outer?.paperId);
  const columns = source.map((_,j) => j).filter(j => j !== outer?.column);
  const suggested = new Set(suggestPairs(rows.map(r => r.id), columns));
  const cells = outer && !outer.saved ? [outer.key] : [];
  for (const r of rows) {
    columns.forEach((j, index) => {
      if (suggested.has(r.id + ":" + index) && !source[j].existing.includes(r.id)) cells.push(r.id + ":" + j);
    });
  }
  return cells;
}

