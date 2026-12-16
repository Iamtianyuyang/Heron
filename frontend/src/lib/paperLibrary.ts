import { quoteHash, type TheorySelection } from "./theoryAnchors";
import type { TheoryRegion, TheoryLinksView } from "./types";

export interface EditionOrigin {
  paper:string;
  card:string;
  version:string;
  shared?:boolean;
  translated?:boolean;
  checked?:string;
  route?:"quote"|"selection"|"area";
}
export interface EditionGap {paper:string; card:string; checked:string}
export interface Paper {
  id: string;
  name: string;
  title: string;
  authors: string;
  edition: string;
  category: string;
  tags: string;
  favorite: boolean;
  unopened?: boolean;
  /** A native, profile-scoped reference. No absolute path goes in a transferable catalogue. */
  original?: string;
  pages: number;
  page: number;
  added: string;
  candidates: Repository[];
  cards: TheoryRegion[];
  zotero?: string;
  repos?: Array<{ url:string; branch:string; revision:string; role:string; reason:string; tag?:string }>;
  origins?: Record<string,EditionOrigin>;
  missing?: EditionGap[];
  scope?: Record<string,string[]>;
}
export function bibliography(raw: string) {
  const value: unknown = JSON.parse(raw);
  const items = Array.isArray(value) ? value : [value];
  const str = (x: unknown) => typeof x === "string" ? x.trim() : "";
  return items.slice(0,2000).flatMap(entry => {
    const item = entry?.data ?? entry;
    if (!str(item?.title)) return [];
    const authors: string[] = [], tags: string[] = [];
    const people = item.author ?? item.creators;
    if (Array.isArray(people)) for (const p of people) {
      if (p?.creatorType && p.creatorType !== "author") continue;
      const name = str(p?.literal ?? p?.name) || [p?.given ?? p?.firstName,p?.family ?? p?.lastName].map(str).filter(Boolean).join(" ");
      if (name) authors.push(name);
    }
    if (Array.isArray(item.tags)) for (const t of item.tags) if (str(t?.tag ?? t)) tags.push(str(t?.tag ?? t));
    return [{title:str(item.title).slice(0,256),authors:authors.join(", ").slice(0,400),
      tags:(tags.join(", ") || str(item.keyword)).slice(0,256),
      zotero:str(entry.key ?? item.key ?? item.id ?? item.DOI).slice(0,256)}];
  });
}
export interface Repository { url: string; page: number; evidence: string; revision?: string }

export function repositoryLinks(pages: string[]): Repository[] {
  const seen = new Set<string>();
  const results: Repository[] = [];
  for (const [i, text] of pages.entries()) {
    for (const match of text.matchAll(/\b(?:https?:\/\/)?github\.com\/([a-z0-9-]+)\/([\w.-]+)(?:\/(?:commit|tree|blob)\/([\w.-]+))?/gi)) {
      const name = match[2].replace(/[.]+$/, "").replace(/\.git$/i, "");
      if (!name || name === "..") continue;
      const url = "https://github.com/" + match[1] + "/" + name;
      const key = url.toLowerCase() + "@" + (match[3] || "");
      if (seen.has(key)) continue;
      seen.add(key);
      results.push({ url, revision: match[3], page: i + 1,
        evidence: text.slice(Math.max(0, match.index - 44), match.index + match[0].length + 35).trim() });
      if (results.length >= 100) return results;
    }
  }
  return results;
}

export function arxivEdition(text: string) {
  const match = /(?:arxiv\s*:\s*|arxiv\.org\/(?:abs|pdf)\/)(\d{4}\.\d{4,5})(v\d+)?\b/i.exec(text);
  return match ? "arXiv:" + match[1] + (match[2] ?? "") : "";
}

export async function libraryCard(selection: TheorySelection, label: string, summary: string): Promise<TheoryRegion> {
  const now = new Date().toISOString();
  const { start, end } = selection;
  return {
    id: "reg_" + crypto.randomUUID().replaceAll("-", ""), parentId: null,
    theory: { path: "", heading: [], start: { ...start, hash: await quoteHash(start.text) },
      end: { ...end, hash: await quoteHash(end.text) } },
    kind: "definition", label: label.trim() || selection.quote.text.slice(0, 54),
    summary: summary.trim(), muted: false, source: "user", review: "confirmed", color: null,
    createdAt: now, updatedAt: now,
  };
}

export function sameCardLocation(left: TheoryRegion, right: TheoryRegion) {
  if (left.theory.start.hash !== right.theory.start.hash || left.theory.end.hash !== right.theory.end.hash) return false;
  const a = left.theory.area, b = right.theory.area;
  if (!a || !b) return !a && !b;
  return a.digest === b.digest && a.page === b.page && a.left === b.left && a.top === b.top &&
    a.right === b.right && a.bottom === b.bottom;
}

export function attachCards(view: TheoryLinksView, path: string, cards: TheoryRegion[]) {
  if (view.warnings.length || view.skippedRecords) throw new Error("项目有无法读取的关联。请先在复核中处理。");
  const existing = new Map(view.file.regions.map(r => [r.id, r]));
  const picked = new Set(cards.map(card => card.id));
  const additions = cards.filter(card => {
    const prior = existing.get(card.id);
    if (!prior) return true;
    if (prior.theory.path !== path || prior.label !== card.label || prior.summary !== card.summary ||
        !sameCardLocation(prior,card)) {
      throw new Error("项目已修改同一张卡片，未覆盖。请取消勾选冲突卡片后重试。");
    }
    return false;
  }).map(card => {
    const parent = card.parentId;
    const parentId = parent && (picked.has(parent) || existing.get(parent)?.theory.path === path) ? parent : null;
    return { ...card, parentId, theory: { ...card.theory, path } };
  });
  if (!additions.length) return null;
  const schema = additions.some(card => card.theory.area) ? Math.max(4,view.file.schema) : view.file.schema;
  return { ...view.file, schema, regions: [...view.file.regions, ...additions] };
}

export function changedPages(a: string[], b: string[]) {
  const normalize = (s = "") => s.replace(/\s+/g, " ").trim();
  return Array.from({ length: Math.max(a.length, b.length) }, (_, i) => {
    const left = normalize(a[i]), right = normalize(b[i]);
    if (left === right) return null;
    let n = 0;
    while (n < left.length && left[n] === right[n]) n++;
    const start = Math.max(0, n - 60);
    return { page: i + 1, left: left.slice(start, n + 200), right: right.slice(start, n + 200) };
  }).filter(row => row !== null);
}
