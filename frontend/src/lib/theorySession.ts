import { durablePin } from "./researchPins";

const PATH_PREFIX = "heron.theory-path:";
const SCROLL_PREFIX = "heron.theory-scroll:";
const PDF_PREFIX = "heron.pdf-position:";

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

// A sliver of the preceding page may still be on screen. The reader uses that
// page for precise scrolling and the page in its toolbar for the resume label.
interface PdfPosition {
  index: number;
  offset: number;
  page?: number;
}

export function rememberPdfPosition(key: string, position: PdfPosition): void {
  write(PDF_PREFIX + key, JSON.stringify(position));
}

export function readPdfPosition(key: string): PdfPosition | null {
  try {
    const anchor = JSON.parse(read(PDF_PREFIX + key) ?? "null");
    if (!Number.isSafeInteger(anchor?.index) || anchor.index < 0 ||
        !Number.isFinite(anchor.offset) || Math.abs(anchor.offset) > 1) return null;
    const page = Number.isSafeInteger(anchor.page) && anchor.page > 0 ? anchor.page : undefined;
    return { index: anchor.index, offset: anchor.offset, page };
  } catch {
    return null;
  }
}

/** A deliberately chosen return target, independent of the last viewport. */
export interface ReadingPin {
  card: string;
  link?: string;
}

/** Keep one last comparison per project. Each pane owns its own viewport.
 * Only the IDs distinguish implementations of the same passage. */
const CHOICE_PREFIX = "heron.last-comparison:";

export function rememberReadingChoice(root: string, paper: string, source: string, choice: ReadingPin | null): void {
  if (!root || !paper || !source) return;
  const key = CHOICE_PREFIX + root;
  if (!choice) {
    try { window.localStorage.removeItem(key); } catch { /* storage is optional */ }
    return;
  }
  write(key, JSON.stringify({ paper, source, card: choice.card, link: choice.link }));
}

export function readReadingChoice(root: string, paper: string, source: string): ReadingPin | null {
  if (!root || !paper || !source) return null;
  try {
    const saved = JSON.parse(read(CHOICE_PREFIX + root) ?? "null");
    if (saved?.paper !== paper || saved.source !== source || typeof saved.card !== "string" || !saved.card) return null;
    if (saved.link !== undefined && (typeof saved.link !== "string" || !saved.link)) return null;
    return { card: saved.card, link: saved.link };
  } catch {
    return null;
  }
}

const PIN_PREFIX = "heron.reading-pin:";

export function readReadingPin(key: string): ReadingPin | null {
  const saved = durablePin(key);
  if (saved !== undefined) return saved;
  try {
    const pin = JSON.parse(read(PIN_PREFIX + key) ?? "null");
    if (typeof pin?.card !== "string" || !pin.card) return null;
    if (pin.link !== undefined && typeof pin.link !== "string") return null;
    return { card: pin.card, link: pin.link };
  } catch {
    return null;
  }
}

export function saveReadingPin(key: string, pin: ReadingPin | null): boolean {
  try {
    if (pin) window.localStorage.setItem(PIN_PREFIX + key, JSON.stringify(pin));
    else window.localStorage.removeItem(PIN_PREFIX + key);
    return true;
  } catch {
    return false;
  }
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
