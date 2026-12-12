/**
 * GitHub-compatible heading slugs.
 *
 * This module is the one frontend implementation of the heading rules, shared
 * by the reference checker (`headingSlugs`) and the document renderer
 * (`frontend/src/lib/markdown.ts`), which derives its heading IDs from
 * `headingText`. The line scanner deliberately mirrors
 * `crates/heron-index/src/slug.rs`, and both suites read the same fixtures
 * (`frontend/src/features/algorithms/__tests__/fixtures/reference-contract.json`).
 * Supported subset: ATX and single-paragraph setext headings at the top level
 * (up to three leading spaces) outside fenced code blocks. Heading text is the
 * inline text defined by `headingText`: link and image labels are kept and
 * destinations dropped, code spans lose their backticks, emphasis markers are
 * dropped only for a matched pair (a lone `_` or `*` stays literal), and raw
 * HTML stays literal because the reader renders Markdown with HTML disabled. Closed ATX trailing hashes are stripped; duplicate headings
 * get GitHub's `-1`, `-2`, ... suffixes; a heading that slugifies to empty
 * renders no ID and has no anchor.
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

/**
 * The plain inline text of a heading. Link and image labels are kept and their
 * destinations dropped; code spans keep their content without backticks;
 * emphasis markers are dropped; raw HTML stays literal because the reader
 * disables HTML. Line breaks collapse to one space and the result is trimmed.
 */
export function headingText(source: string): string {
  return stripInline(source.replace(/\r\n?/g, "\n"))
    .replace(/\n/g, " ")
    .trim();
}

function stripInline(source: string): string {
  let output = "";
  let index = 0;
  while (index < source.length) {
    const character = source[index];
    if (character === "\\" && isAsciiPunctuation(source[index + 1])) {
      output += source[index + 1];
      index += 2;
      continue;
    }
    if (character === "`") {
      const opening = runLength(source, index, "`");
      const close = findRun(source, index + opening, "`", opening);
      if (close === -1) {
        output += source.slice(index, index + opening);
        index += opening;
        continue;
      }
      let code = source.slice(index + opening, close).replace(/\n/g, " ");
      if (
        code.length > 1 &&
        code.startsWith(" ") &&
        code.endsWith(" ") &&
        code.trim() !== ""
      ) {
        code = code.slice(1, -1);
      }
      output += code;
      index = close + opening;
      continue;
    }
    if (character === "!" && source[index + 1] === "[") {
      const link = parseInlineLink(source, index + 1);
      if (link) {
        output += stripInline(link.label);
        index = link.end;
        continue;
      }
      output += "!";
      index += 1;
      continue;
    }
    if (character === "[") {
      const link = parseInlineLink(source, index);
      if (link) {
        output += stripInline(link.label);
        index = link.end;
        continue;
      }
      output += "[";
      index += 1;
      continue;
    }
    if (character === "*" || character === "_") {
      const run = runLength(source, index, character);
      const previous = index > 0 ? source[index - 1] : null;
      const next = index + run < source.length ? source[index + run] : null;
      const leftFlanking =
        next !== null &&
        !isWhitespace(next) &&
        (!isAsciiPunctuation(next) ||
          previous === null ||
          isWhitespace(previous) ||
          isAsciiPunctuation(previous));
      const rightFlanking =
        previous !== null &&
        !isWhitespace(previous) &&
        (!isAsciiPunctuation(previous) ||
          next === null ||
          isWhitespace(next) ||
          isAsciiPunctuation(next));
      // `*` delimiters work intraword; `_` only acts as a delimiter when it is
      // not both left- and right-flanking, so `foo_bar` keeps its underscore.
      const canOpen =
        character === "*"
          ? leftFlanking
          : leftFlanking && !rightFlanking;
      const canClose =
        character === "*"
          ? rightFlanking
          : rightFlanking && !leftFlanking;
      // Only a matched pair is emphasis. A lone or unmatched delimiter run is
      // literal text, so GitHub keeps its underscores (and asterisks) in the
      // slug instead of silently changing existing anchors.
      if (canOpen) {
        const close = findEmphasisClose(
          source,
          index + run,
          character,
          run,
          canClose,
        );
        if (close !== -1) {
          output += stripInline(source.slice(index + run, close));
          index = close + run;
          continue;
        }
      }
      if (canClose) {
        // A run that can only close is a literal closer whose opener was
        // unmatched; keep it verbatim like any other literal run.
      }
      output += source.slice(index, index + run);
      index += run;
      continue;
    }
    output += character;
    index += 1;
  }
  return output;
}

function runLength(source: string, start: number, character: string): number {
  let length = 0;
  while (start + length < source.length && source[start + length] === character) {
    length += 1;
  }
  return length;
}

function findEmphasisClose(
  source: string,
  from: number,
  character: string,
  length: number,
  openerCanClose: boolean,
): number {
  let index = from;
  while (index < source.length) {
    if (source[index] === character) {
      const run = runLength(source, index, character);
      const previous = source[index - 1] ?? null;
      const next = index + run < source.length ? source[index + run] : null;
      const leftFlanking =
        next !== null &&
        !isWhitespace(next) &&
        (!isAsciiPunctuation(next) ||
          previous === null ||
          isWhitespace(previous) ||
          isAsciiPunctuation(previous));
      const rightFlanking =
        previous !== null &&
        !isWhitespace(previous) &&
        (!isAsciiPunctuation(previous) ||
          next === null ||
          isWhitespace(next) ||
          isAsciiPunctuation(next));
      const canClose =
        character === "*"
          ? rightFlanking
          : rightFlanking && !leftFlanking;
      // CommonMark's rule of three: a pair whose lengths sum to a multiple of
      // three matches only when both lengths are multiples of three.
      const ruleOfThreeBlocks =
        (length + run) % 3 === 0 &&
        !(length % 3 === 0 && run % 3 === 0);
      if (canClose && run >= length && !ruleOfThreeBlocks) {
        // Consume the trailing `length` characters of the closing run; any
        // surplus stays for later text.
        return index + run - length;
      }
      index += run;
      continue;
    }
    index += 1;
  }
  void openerCanClose;
  return -1;
}

function findRun(
  source: string,
  from: number,
  character: string,
  length: number,
): number {
  let index = from;
  while (index < source.length) {
    if (source[index] === character) {
      const run = runLength(source, index, character);
      if (run === length) {
        return index;
      }
      index += run;
    } else {
      index += 1;
    }
  }
  return -1;
}

function parseInlineLink(
  source: string,
  start: number,
): { label: string; end: number } | null {
  let depth = 0;
  let index = start;
  while (index < source.length) {
    const character = source[index];
    if (character === "\\") {
      index += 2;
      continue;
    }
    if (character === "[") {
      depth += 1;
    } else if (character === "]") {
      depth -= 1;
      if (depth === 0) {
        break;
      }
    }
    index += 1;
  }
  if (index >= source.length || source[index + 1] !== "(") {
    return null;
  }
  const label = source.slice(start + 1, index);
  let parens = 1;
  let end = index + 2;
  while (end < source.length) {
    const character = source[end];
    if (character === "\\") {
      end += 2;
      continue;
    }
    if (character === "(") {
      parens += 1;
    } else if (character === ")") {
      parens -= 1;
      if (parens === 0) {
        return { label, end: end + 1 };
      }
    }
    end += 1;
  }
  return null;
}

function isWhitespace(character: string): boolean {
  return /\s/u.test(character);
}

function isAsciiPunctuation(character: string | null | undefined): boolean {
  if (!character) {
    return false;
  }
  const code = character.charCodeAt(0);
  return (
    (code >= 0x21 && code <= 0x2f) ||
    (code >= 0x3a && code <= 0x40) ||
    (code >= 0x5b && code <= 0x60) ||
    (code >= 0x7b && code <= 0x7e)
  );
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
      headings.push(headingText(atx));
      paragraph = [];
      continue;
    }
    if (isSetextUnderline(line)) {
      if (paragraph.length > 0) {
        headings.push(headingText(paragraph.join(" ")));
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
