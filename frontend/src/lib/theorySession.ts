const PATH_PREFIX = "heron.theory-path:";
const SCROLL_PREFIX = "heron.theory-scroll:";

function read(key: string): string | null {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

function write(key: string, value: string): void {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    // Private windows or blocked storage keep the session-only behavior.
  }
}

/** Last opened theory document for a project root. */
export function readTheoryPath(root: string | null): string | null {
  if (!root) return null;
  return read(`${PATH_PREFIX}${root}`);
}

export function rememberTheoryPath(root: string | null, path: string): void {
  if (!root) return;
  write(`${PATH_PREFIX}${root}`, path);
}

/** Saved Markdown scroll offset for the project::document key. */
export function readTheoryScroll(key: string): number | null {
  const raw = read(`${SCROLL_PREFIX}${key}`);
  const value = raw === null ? Number.NaN : Number(raw);
  return Number.isFinite(value) && value >= 0 ? value : null;
}

export function rememberTheoryScroll(key: string, top: number): void {
  if (!Number.isFinite(top) || top < 0) return;
  write(`${SCROLL_PREFIX}${key}`, String(Math.round(top)));
}
