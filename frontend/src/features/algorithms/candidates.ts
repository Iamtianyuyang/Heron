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

const STOPWORDS = new Set([
  "the", "and", "for", "with", "that", "this", "from", "into", "are", "was",
  "were", "has", "have", "had", "not", "can", "will", "use", "used", "using",
  "its", "our", "their", "they", "them", "then", "than", "when", "where",
  "which", "while", "also", "such", "each", "any", "all", "one", "two",
  "over", "under", "between", "through", "after", "before",
  "def", "return", "class", "self", "import", "none", "true", "false",
  "model", "models", "data", "result", "results", "value", "values",
]);

/**
 * Split text into lowercase matching terms. Latin words of at least three
 * letters only: CJK runs are skipped because character bigrams would produce
 * too many weak matches. shortcut: add CJK n-grams when Chinese theory-to-code
 * suggestions are needed.
 */
export function candidateTerms(text: string): string[] {
  const spaced = text.replace(/([a-z0-9])([A-Z])/g, "$1 $2");
  const terms: string[] = [];
  for (const raw of spaced.toLowerCase().split(/[^a-z0-9]+/)) {
    if (raw.length < 3 || STOPWORDS.has(raw)) {
      continue;
    }
    // Fold simple plurals so "encodings" matches "encoding" and "alphas" "alpha".
    const term =
      raw.length > 3 && raw.endsWith("s") && !raw.endsWith("ss")
        ? raw.slice(0, -1)
        : raw;
    if (!terms.includes(term)) {
      terms.push(term);
    }
  }
  return terms;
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
