/**
 * GitHub-compatible heading slugs.
 *
 * This module is the one frontend implementation of the heading rules. The
 * line scanner deliberately mirrors `crates/heron-index/src/slug.rs`, and both
 * suites read the same fixtures
 * (`frontend/src/features/algorithms/__tests__/fixtures/reference-contract.json`).
 * Supported subset: ATX and single-paragraph setext headings at the top level
 * (up to three leading spaces) outside fenced code blocks. Closed ATX trailing
 * hashes are stripped; duplicate headings get GitHub's `-1`, `-2`, ...
 * suffixes; a heading that slugifies to empty has no anchor.
 */

export function slugifyHeading(text: string): string {
  let slug = "";
  for (const character of text.trim().toLowerCase()) {
    if (/[\p{L}\p{N}_-]/u.test(character)) {
      slug += character;
    } else if (/\s/u.test(character)) {
      slug += "-";
    }
  }
  return slug;
}

/** One stateful slugger, matching github-slugger's collision handling. */
export function createHeadingSlugger(): (text: string) => string {
  const occurrences = new Map<string, number>();
  return (text) => {
    const base = slugifyHeading(text);
    if (base === "") {
      return base;
    }
    let result = base;
    while (occurrences.has(result)) {
      const count = (occurrences.get(base) ?? 0) + 1;
      occurrences.set(base, count);
      result = `${base}-${count}`;
    }
    occurrences.set(result, 0);
    return result;
  };
}

export function headingSlugs(markdown: string): Set<string> {
  const slug = createHeadingSlugger();
  const slugs = new Set<string>();
  for (const text of headingTexts(markdown)) {
    const value = slug(text);
    if (value !== "") {
      slugs.add(value);
    }
  }
  return slugs;
}

function headingTexts(markdown: string): string[] {
  const headings: string[] = [];
  let fence: { character: string; length: number } | null = null;
  let paragraph: string[] = [];
  for (const line of markdown.split(/\r?\n/)) {
    if (fence) {
      if (closesFence(line, fence.character, fence.length)) {
        fence = null;
      }
      continue;
    }
    const open = opensFence(line);
    if (open) {
      fence = open;
      paragraph = [];
      continue;
    }
    const atx = atxHeading(line);
    if (atx !== null) {
      headings.push(atx);
      paragraph = [];
      continue;
    }
    if (isSetextUnderline(line)) {
      if (paragraph.length > 0) {
        headings.push(paragraph.join(" "));
        paragraph = [];
      }
      continue;
    }
    const trimmed = line.trim();
    if (trimmed === "" || leadingSpaces(line) > 3 || startsBlock(trimmed)) {
      paragraph = [];
      continue;
    }
    paragraph.push(trimmed);
  }
  return headings;
}

function leadingSpaces(line: string): number {
  let count = 0;
  while (count < line.length && line[count] === " ") {
    count += 1;
  }
  return count;
}

function opensFence(
  line: string,
): { character: string; length: number } | null {
  const indent = leadingSpaces(line);
  if (indent > 3) {
    return null;
  }
  const rest = line.slice(indent);
  const character = rest[0];
  if (character !== "`" && character !== "~") {
    return null;
  }
  let length = 0;
  while (length < rest.length && rest[length] === character) {
    length += 1;
  }
  if (length < 3) {
    return null;
  }
  const info = rest.slice(length);
  if (character === "`" && info.includes("`")) {
    return null;
  }
  return { character, length };
}

function closesFence(
  line: string,
  character: string,
  openLength: number,
): boolean {
  const indent = leadingSpaces(line);
  if (indent > 3) {
    return false;
  }
  const rest = line.slice(indent);
  let length = 0;
  while (length < rest.length && rest[length] === character) {
    length += 1;
  }
  return length >= openLength && rest.slice(length).trim() === "";
}

function atxHeading(line: string): string | null {
  const indent = leadingSpaces(line);
  if (indent > 3) {
    return null;
  }
  const rest = line.slice(indent);
  let hashes = 0;
  while (hashes < rest.length && rest[hashes] === "#") {
    hashes += 1;
  }
  if (hashes === 0 || hashes > 6) {
    return null;
  }
  const after = rest.slice(hashes);
  if (after !== "" && !after.startsWith(" ") && !after.startsWith("\t")) {
    return null;
  }
  return stripClosingHashes(after.trim());
}

function stripClosingHashes(content: string): string {
  const trimmed = content.trimEnd();
  let hashes = 0;
  while (
    hashes < trimmed.length &&
    trimmed[trimmed.length - 1 - hashes] === "#"
  ) {
    hashes += 1;
  }
  if (hashes === 0) {
    return trimmed;
  }
  const rest = trimmed.slice(0, trimmed.length - hashes);
  if (rest === "" || rest.endsWith(" ") || rest.endsWith("\t")) {
    return rest.trimEnd();
  }
  return trimmed;
}

function isSetextUnderline(line: string): boolean {
  const indent = leadingSpaces(line);
  if (indent > 3) {
    return false;
  }
  const rest = line.slice(indent).trimEnd();
  if (rest === "") {
    return false;
  }
  const first = rest[0];
  if (first !== "=" && first !== "-") {
    return false;
  }
  for (const character of rest) {
    if (character !== first) {
      return false;
    }
  }
  return true;
}

function startsBlock(trimmed: string): boolean {
  return (
    trimmed.startsWith(">") ||
    trimmed.startsWith("|") ||
    /^[-*+](\s|$)/.test(trimmed) ||
    /^\d+\. /.test(trimmed)
  );
}
