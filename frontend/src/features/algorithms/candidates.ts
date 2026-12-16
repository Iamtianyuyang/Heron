import type { CodeLocation } from "../../lib/types";
import { candidateTerms } from "../../lib/candidateTerms";

export interface CandidateInterface {
  name: string;
  line: number;
  endLine: number;
  signature: string;
  doc: string;
  isPublic: boolean;
  isMethod?: boolean;
}

export interface CandidateFile {
  path: string;
  module: {
    doc: string;
    summary: string;
    interfaces: CandidateInterface[];
  };
}

export interface CodeCandidate {
  path: string;
  start: number;
  end: number;
  symbol: string;
  score: number;
  isMethod: boolean;
  /** Which overlap produced the hit, e.g. "名称: noise, schedule". */
  reason: string;
}

function scoreTerms(terms: Set<string>, text: string, weight: number) {
  const hits: string[] = [];
  for (const term of candidateTerms(text)) {
    if (terms.has(term) && !hits.includes(term)) {
      hits.push(term);
    }
  }
  return { score: hits.length * weight, hits };
}

function isTestPath(path: string): boolean {
  const lower = path.toLowerCase();
  if (/\/(tests?|__tests__)\//.test(lower)) {
    return true;
  }
  const name = lower.split("/").pop() ?? "";
  return (
    /^test_.*\.py$/.test(name) ||
    /_test\.py$/.test(name) ||
    /\.(test|spec)\./.test(name)
  );
}

/**
 * Rank code interfaces that plausibly implement a theory selection, using
 * name, docstring, and file-path overlap. Deterministic and explainable: the
 * reason names the shared terms; no candidate means the selection offers no
 * usable terms.
 */
export function suggestCodeCandidates(
  selection: string,
  files: CandidateFile[],
  limit = 5,
): CodeCandidate[] {
  const terms = new Set(candidateTerms(selection));
  if (terms.size === 0) {
    return [];
  }
  const candidates: CodeCandidate[] = [];
  for (const file of files) {
    if (isTestPath(file.path)) {
      continue;
    }
    const pathHit = scoreTerms(terms, file.path, 2);
    const moduleHit = scoreTerms(terms, file.module.doc, 1);
    for (const item of file.module.interfaces) {
      if (!item.isPublic) {
        continue;
      }
      const nameHit = scoreTerms(terms, item.name, 2);
      const docHit = scoreTerms(terms, `${item.signature} ${item.doc}`, 1);
      const docTerms = new Set([...docHit.hits, ...moduleHit.hits]);
      // Multiple docstring terms make a passage-shaped match, not a name echo.
      const coverage = docTerms.size >= 3 ? 2 : 0;
      const score =
        nameHit.score + docHit.score + pathHit.score + moduleHit.score + coverage;
      if (score === 0) {
        continue;
      }
      const parts: string[] = [];
      if (nameHit.hits.length) {
        parts.push(`名称: ${nameHit.hits.slice(0, 3).join(", ")}`);
      }
      const docHits = [...new Set([...docHit.hits, ...moduleHit.hits])];
      if (docHits.length) {
        parts.push(`文档: ${docHits.slice(0, 3).join(", ")}`);
      }
      if (pathHit.hits.length) {
        parts.push(`路径: ${pathHit.hits.slice(0, 2).join(", ")}`);
      }
      candidates.push({
        path: file.path,
        start: item.line,
        end: item.endLine,
        symbol: item.name,
        score,
        isMethod: item.isMethod ?? false,
        reason: parts.join("；"),
      });
    }
  }
  candidates.sort(
    (left, right) =>
      right.score - left.score ||
      Number(left.isMethod) - Number(right.isMethod) ||
      left.path.localeCompare(right.path) ||
      left.start - right.start,
  );
  return candidates.slice(0, limit);
}

/**
 * Normalize codebase-memory-mcp locations for the candidate UI. Paths and
 * ranges come from the external index; callers still open and verify them.
 */
export function memoryCandidates(locations: readonly CodeLocation[]): CodeCandidate[] {
  const candidates: CodeCandidate[] = [];
  for (const location of locations) {
    const path = (location.path ?? "").trim();
    const start = Number.isFinite(location.startLine)
      ? Math.max(1, Math.trunc(location.startLine))
      : 0;
    if (!path || !start) continue;
    const end = Math.max(
      start,
      Number.isFinite(location.endLine) ? Math.trunc(location.endLine) : start,
    );
    const symbol = (location.symbol ?? "").trim() || path.split("/").pop() || path;
    candidates.push({
      path,
      start,
      end,
      symbol,
      score: Number.isFinite(location.score) ? location.score : 0,
      isMethod: (location.kind ?? "").toLowerCase() === "method",
      reason: (location.reason ?? "").trim() || "codebase-memory-mcp",
    });
  }
  return candidates;
}

/** Keep the default engine's candidates first, then fill gaps with local ones. */
export function mergeCodeCandidates(
  primary: readonly CodeCandidate[],
  fallback: readonly CodeCandidate[],
  limit = 5,
): CodeCandidate[] {
  const cap = Math.max(1, Math.min(8, Math.trunc(limit) || 5));
  const merged: CodeCandidate[] = [];
  const overlaps = (left: CodeCandidate, right: CodeCandidate) =>
    left.path === right.path &&
    (left.symbol.toLowerCase() === right.symbol.toLowerCase() ||
      (left.start <= right.end && right.start <= left.end));
  for (const candidate of [...primary, ...fallback]) {
    if (merged.some((existing) => overlaps(existing, candidate))) continue;
    merged.push(candidate);
    if (merged.length >= cap) break;
  }
  return merged;
}
