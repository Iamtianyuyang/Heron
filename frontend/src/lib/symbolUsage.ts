import type { Definition } from "./matchTable";
import type { TheoryLink, TheoryLinksFile, TheoryRegion } from "./types";

type Usage = {
  region: TheoryRegion;
  links: TheoryLink[];
  status: "confirmed" | "suggested" | "inherited" | "ambiguous" | "ignored";
  reason: string;
};

const identifier = /[\p{L}\p{M}\p{N}_$]/u;

/** Use literal tokens, including mathematical punctuation. Do not turn user input into a regexp. */
export function* termOffsets(text: string, needle: string) {
  if (!needle.trim()) return;
  const characters = Array.from(needle);
  const before = identifier.test(characters[0]);
  const after = identifier.test(characters[characters.length - 1]);
  for (let i = text.indexOf(needle); i !== -1; i = text.indexOf(needle, i + 1)) {
    if (before && i && identifier.test(Array.from(text.slice(Math.max(0, i - 2), i)).at(-1) ?? "")) continue;
    const end = i + needle.length;
    if (after && end < text.length && identifier.test(String.fromCodePoint(text.codePointAt(end)!))) continue;
    yield i;
  }
}

export function hasTerm(text: string, needle: string) {
  return !termOffsets(text, needle).next().done;
}

function within(term: Definition, region: TheoryRegion, links: TheoryLink[], anchors: TheoryRegion[],
    byId: Map<string, TheoryRegion>, byRegion: Map<string, TheoryLink[]>) {
  if (!anchors.length) return false;
  const matchesVersion = (anchor: TheoryRegion) =>
    !anchor.theory.area || !region.theory.area || anchor.theory.area.digest === region.theory.area.digest;
  const eligible = anchors.filter(matchesVersion);
  if (!eligible.length) return false;
  switch (term.boundary) {
    case "section": return region.theory.heading.length > 0 && eligible.some(a => a.theory.heading.length &&
      a.theory.heading.every((h, i) => h === region.theory.heading[i]));
    case "block": {
      let cursor = region.parentId;
      const seen = new Set<string>();
      while (cursor && !seen.has(cursor)) {
        if (eligible.some(a => a.id === cursor)) return true;
        seen.add(cursor);
        cursor = byId.get(cursor)?.parentId ?? null;
      }
      return false;
    }
    case "implementation": return eligible.some(a => (byRegion.get(a.id) ?? []).some(origin =>
      origin.code.symbol && links.some(l => l.code.path === origin.code.path && l.code.symbol === origin.code.symbol)
    ));
    default: return true;
  }
}

/** Suggestions never mutate the registry. Inheritance is evaluated on demand, so conflicts take effect immediately. */
export function termUses(terms: Definition[], file: TheoryLinksFile, paper: string) {
  const byId = new Map(file.regions.filter(r => !r.muted && r.theory.path === paper).map(r => [r.id, r]));
  const byRegion = new Map<string, TheoryLink[]>();
  for (const link of file.links) {
    if (!link.regionId || link.muted || !byId.has(link.regionId)) continue;
    const links = byRegion.get(link.regionId) ?? [];
    links.push(link);
    byRegion.set(link.regionId, links);
  }
  const result = new Map<string, Usage[]>();
  const matches = new Map<string, Usage[]>();
  for (const term of terms) {
    if (term.paper !== paper) continue;
    const confirmed = new Set(term.ids);
    const anchors = term.ids.flatMap(id => byId.get(id) ?? []);
    const usages: Usage[] = [];
    result.set(term.id, usages);
    for (const region of byId.values()) {
      const links = byRegion.get(region.id) ?? [];
      let status: Usage["status"] = "confirmed";
      let reason = "已确认";
      if (!confirmed.has(region.id)) {
        if (!term.policy || term.policy === "only" || !within(term, region, links, anchors, byId, byRegion)) continue;
        const symbol = [region.theory.start.text,region.theory.end.text].some(text => hasTerm(text,term.symbol));
        const variable = !!term.variable && links.some(l => l.review === "confirmed" && hasTerm(l.code.snippet,term.variable));
        if (!symbol && !variable) continue;
        reason = symbol && variable ? "原文和变量相符" : symbol ? "原文含同名符号" : "实现含同名变量";
        const ignored = term.ignored?.includes(region.id);
        status = ignored ? "ignored" :
          term.policy === "inherit" && symbol && region.review === "confirmed" ? "inherited" : "suggested";
      }
      const item = { region, links, status, reason };
      usages.push(item);
      if (status === "ignored") continue;
      const key = JSON.stringify([term.symbol,region.id]);
      const group = matches.get(key) ?? [];
      group.push(item);
      matches.set(key, group);
    }
  }
  for (const group of matches.values()) {
    if (group.length < 2) continue;
    for (const item of group) {
      if (item.status === "confirmed") continue;
      item.status = "ambiguous";
      item.reason = "此处有多条同名释义，需单独确认";
    }
  }
  return result;
}

export function definitionsByRegion(terms: Definition[], file: TheoryLinksFile, paper: string) {
  const usage = termUses(terms, file, paper);
  const byRegion = new Map<string, string[]>();
  for (const term of terms) {
    const rows = usage.get(term.id) ?? [];
    const active = new Map(rows.filter(item => item.status === "confirmed").map(item => [item.region.id, item]));
    const origin = term.ids.map(id => active.get(id)).find(Boolean);
    for (const item of rows) {
      if (item.status !== "confirmed" && item.status !== "inherited") continue;
      const id = item.region.id;
      const details = [term.symbol, term.variable ? "↔ " + term.variable : "", term.dimensions, term.scope].filter(Boolean);
      const label = item.status === "inherited" ? " · 沿用" : "";
      const previous = byRegion.get(id) ?? [];
      previous.push(details.join(" ") + label + "\n" + term.meaning +
        (origin && origin.region.id !== id ? "\n最初标注于 " + origin.region.label : ""));
      byRegion.set(id, previous);
    }
  }
  return byRegion;
}

export type ScreenBox = { top:number; left:number; right:number; bottom:number };

/** Prefer free space beside the block, then above or below it on the same page. */
export function termPlacement(view: ScreenBox, block: ScreenBox, port: ScreenBox) {
  const gap = 10;
  const width = Math.min(316, view.right - view.left - 2 * gap);
  const height = Math.min(152, view.bottom - view.top - 2 * gap);
  if (width < 170 || height < 56) return null;
  const center = (port.left + port.right) / 2;
  const left = Math.max(view.left + gap, Math.min(view.right - width - gap, center - width / 2));
  const top = Math.max(view.top + gap, Math.min(view.bottom - height - gap, port.top));
  if (block.left - view.left >= width + 2 * gap) {
    return { left: block.left - width - gap, top, width, maxHeight: height, above:false };
  }
  if (view.right - block.right >= width + 2 * gap) {
    return { left: block.right + gap, top, width, maxHeight: height, above:false };
  }
  const below = view.bottom - block.bottom - 2 * gap;
  const above = block.top - view.top - 2 * gap;
  if (below >= 80 && (below >= height || below >= above)) {
    return { left, top:block.bottom + gap, width, maxHeight:Math.min(height,below), above:false };
  }
  if (above >= 80) return { left, top:block.top - gap, width, maxHeight:Math.min(height,above), above:true };
  // An oversized block may fill the viewport. Preserve its active port.
  const flip = view.bottom - port.bottom < height + 2 * gap && port.top - view.top > view.bottom - port.bottom;
  return { left, top:flip ? port.top - gap : port.bottom + gap, width, above:flip,
    maxHeight:Math.min(height,(flip ? port.top - view.top : view.bottom - port.bottom) - 2 * gap) };
}

