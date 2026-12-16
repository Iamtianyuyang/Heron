import { codeAnchorFromSelection, resolveCodeRange } from "./codeAnchors";
import type { Bridge, CodeSelection, TheoryLink, TheoryLinksView } from "./types";

export interface Definition {
  id: string;
  symbol: string;
  meaning: string;
  dimensions: string;
  variable: string;
  scope: string;
  paper: string;
  ids: string[];
  /** Existing records stay local to the positions explicitly confirmed. */
  policy?: "only" | "suggest" | "inherit";
  boundary?: "paper" | "section" | "block" | "implementation";
  ignored?: string[];
}
export function suggestPairs(ids: string[], sources: readonly unknown[]) {
  if (!ids.length || !sources.length) return [];
  return ids.flatMap((id, i) => sources.flatMap((_, j) =>
    i === j || ids.length === 1 || sources.length === 1 ? [id + ":" + j] : []));
}

export async function matchSelections(view: TheoryLinksView, cells: string[], sources: CodeSelection[], bridge: Bridge) {
  if (view.skippedRecords || view.warnings.length) throw new Error("项目有未读的关联，请先复核。");
  const links = [...view.file.links];
  const cache = new Map<string, string>();
  for (const cell of new Set(cells)) {
    const split = cell.lastIndexOf(":");
    const region = view.file.regions.find(r => r.id === cell.slice(0, split));
    const selection = sources[Number(cell.slice(split + 1))];
    if (!region || !selection?.text.trim()) throw new Error("选区已失效，请重新选择。");
    const code = await codeAnchorFromSelection(selection);
    if (!cache.has(code.path)) cache.set(code.path, (await bridge.readProjectFile(code.path)).content);
    if (resolveCodeRange(cache.get(code.path)!, code).status !== "exact") throw new Error("源码已变化或尚未保存，请重新选取。");
    if (links.some(item => item.regionId === region.id && item.code.path === code.path && item.code.start === code.start &&
        item.code.startColumn === code.startColumn && item.code.hash === code.hash)) continue;
    const now = new Date().toISOString();
    const link: TheoryLink = {
      id: "lnk_" + crypto.randomUUID().replaceAll("-", ""), regionId: region.id, role: "implements",
      theory: { path: region.theory.path, heading: region.theory.heading, quote: region.theory.start },
      code, note: "", source: "user", review: "confirmed", muted: false, createdAt: now, updatedAt: now,
    };
    links.push(link);
  }
  if (links.length === view.file.links.length) throw new Error("所选配对已存在。");
  return { ...view.file, links };
}
