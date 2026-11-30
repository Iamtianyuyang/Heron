export interface AgentSuggestion {
  /** Exact text copied from the theory document; the user reviews it in place. */
  quote: string;
  /** Project-relative code path. */
  path: string;
  start: number;
  end: number;
  /** Why the agent believes these ranges correspond. */
  evidence: string;
  confidence: number | null;
}

const MAX_SUGGESTIONS = 8;
const MAX_QUOTE = 2000;
const MAX_EVIDENCE = 500;
const MAX_SPAN = 400;

function codeBlockJson(text: string): unknown {
  const blocks = [...text.matchAll(/```(?:json)?\s*\n([\s\S]*?)```/g)];
  if (blocks.length === 0) {
    return null;
  }
  const body = blocks[blocks.length - 1][1];
  try {
    return JSON.parse(body);
  } catch {
    return null;
  }
}

function safeRelative(path: string): boolean {
  if (!path || path.length > 300 || path.startsWith("/") || path.startsWith("\\")) {
    return false;
  }
  if (/^[a-zA-Z]:/.test(path)) {
    return false;
  }
  return !path
    .replace(/\\/g, "/")
    .split("/")
    .some((part) => part === ".." || part === "");
}

function validLine(value: unknown): value is number {
  return typeof value === "number" && Number.isInteger(value) && value >= 1;
}

/**
 * Parse the alignment agent's reply into suggestions. The contract is a fenced
 * JSON block, optionally surrounded by prose:
 * {"suggestions":[{"quote","path","start","end","evidence","confidence"}]}
 * Entries that cannot be safely anchored are dropped rather than repaired; an
 * empty list means the agent found no credible correspondence.
 */
export function parseAgentSuggestions(text: string): AgentSuggestion[] {
  const payload = codeBlockJson(text);
  if (!payload || typeof payload !== "object") {
    return [];
  }
  const list = (payload as { suggestions?: unknown }).suggestions;
  if (!Array.isArray(list)) {
    return [];
  }
  const seen = new Set<string>();
  const suggestions: AgentSuggestion[] = [];
  for (const entry of list) {
    if (!entry || typeof entry !== "object") {
      continue;
    }
    const item = entry as Record<string, unknown>;
    const quote = typeof item.quote === "string" ? item.quote.trim() : "";
    const path = typeof item.path === "string" ? item.path.trim() : "";
    const start = item.start;
    const end = item.end;
    if (
      !quote ||
      quote.length > MAX_QUOTE ||
      !safeRelative(path) ||
      !validLine(start) ||
      !validLine(end) ||
      end < start ||
      end - start > MAX_SPAN
    ) {
      continue;
    }
    const key = `${path}:${start}:${quote.slice(0, 40)}`;
    if (seen.has(key)) {
      continue;
    }
    seen.add(key);
    const evidence =
      typeof item.evidence === "string" ? item.evidence.trim().slice(0, MAX_EVIDENCE) : "";
    const rawConfidence = item.confidence;
    const confidence =
      typeof rawConfidence === "number" && rawConfidence >= 0 && rawConfidence <= 1
        ? rawConfidence
        : null;
    suggestions.push({ quote, path, start, end, evidence, confidence });
    if (suggestions.length >= MAX_SUGGESTIONS) {
      break;
    }
  }
  return suggestions;
}
