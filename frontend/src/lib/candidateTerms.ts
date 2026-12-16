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
