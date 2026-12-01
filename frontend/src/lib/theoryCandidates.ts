import { candidateTerms } from "../features/algorithms/candidates";
import type { TheoryRegion } from "./types";

export interface TheoryCandidate {
  region: TheoryRegion;
  quote: string;
  matchedTerms: string[];
  reason: string;
}

/** Local, explainable matching over real saved regions; never invent a semantic match. */
export function suggestTheoryCandidates(text: string, regions: TheoryRegion[]): TheoryCandidate[] {
  const terms = candidateTerms(text);
  if (!terms.length) return [];
  return regions.filter(region => !region.muted).flatMap(region => {
    const haystack = `${region.label} ${region.summary} ${region.theory.start.text} ${region.theory.end.text}`.toLowerCase();
    const matchedTerms = terms.filter(term => haystack.includes(term));
    if (!matchedTerms.length || (matchedTerms.length === 1 && matchedTerms[0].length < 5)) return [];
    const source = region.theory.start.text.trim();
    return [{
      region,
      quote: source.length > 160 ? `${source.slice(0, 160)}…` : source,
      matchedTerms,
      reason: `匹配标识符：${matchedTerms.slice(0, 4).join("、")}`,
      score: matchedTerms.reduce((score, term) => score + term.length, 0),
    }];
  }).sort((a, b) => b.score - a.score).slice(0, 5).map(({ score: _score, ...candidate }) => candidate);
}
