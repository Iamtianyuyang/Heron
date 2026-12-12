import { MAX_REFERENCES_PER_SYMBOL } from "./limits";
import type { InterfaceParameter } from "./model";

export interface ParsedPythonInterface {
  name: string;
  line: number;
  endLine: number;
  signature: string;
  parameters: InterfaceParameter[];
  returns: string | null;
  doc: string;
  summary: string;
  theory: string[];
  validation: string[];
  /** References dropped by the per-symbol cap. */
  referenceSurplus: number;
  isPublic: boolean;
  isMethod: boolean;
}

export interface ParsedPythonModule {
  doc: string;
  summary: string;
  interfaces: ParsedPythonInterface[];
}

interface StringSpan {
  start: number;
  end: number;
  contentStart: number;
  contentEnd: number;
}

interface MaskedSource {
  masked: string;
  spans: StringSpan[];
  lineStarts: number[];
}

function blank(text: string): string {
  return text.replace(/[^\n]/g, " ");
}

function lineStartsOf(source: string): number[] {
  const starts = [0];
  for (let index = 0; index < source.length; index += 1) {
    if (source[index] === "\n") {
      starts.push(index + 1);
    }
  }
  return starts;
}

function offsetToLine(starts: number[], offset: number): number {
  let low = 0;
  let high = starts.length - 1;
  while (low < high) {
    const middle = Math.ceil((low + high) / 2);
    if (starts[middle] <= offset) {
      low = middle;
    } else {
      high = middle - 1;
    }
  }
  return low + 1;
}

function stringPrefixStart(source: string, quoteIndex: number): number {
  let start = quoteIndex;
  let count = 0;
  while (start > 0 && count < 2) {
    const character = source[start - 1];
    if (!/[rRbBfFuU]/.test(character)) {
      break;
    }
    start -= 1;
    count += 1;
  }
  if (start > 0 && /[A-Za-z0-9_]/.test(source[start - 1])) {
    return quoteIndex;
  }
  return start;
}

function readString(
  source: string,
  quoteIndex: number,
): { end: number; contentStart: number; contentEnd: number } {
  const quote = source[quoteIndex];
  const triple = source.startsWith(quote.repeat(3), quoteIndex);
  const delimiter = triple ? quote.repeat(3) : quote;
  const contentStart = quoteIndex + delimiter.length;
  let index = contentStart;
  while (index < source.length) {
    const character = source[index];
    if (character === "\\") {
      index += 2;
      continue;
    }
    if (triple) {
      if (source.startsWith(delimiter, index)) {
        return {
          end: index + delimiter.length,
          contentStart,
          contentEnd: index,
        };
      }
      index += 1;
      continue;
    }
    if (character === quote) {
      return { end: index + 1, contentStart, contentEnd: index };
    }
    if (character === "\n") {
      return { end: index, contentStart, contentEnd: index };
    }
    index += 1;
  }
  return { end: source.length, contentStart, contentEnd: source.length };
}

function maskSource(source: string): MaskedSource {
  const spans: StringSpan[] = [];
  const parts: string[] = [];
  let index = 0;
  let codeStart = 0;
  while (index < source.length) {
    const character = source[index];
    if (character === "#") {
      parts.push(source.slice(codeStart, index));
      let end = source.indexOf("\n", index);
      if (end === -1) {
        end = source.length;
      }
      parts.push(blank(source.slice(index, end)));
      index = end;
      codeStart = end;
      continue;
    }
    if (character === "'" || character === '"') {
      const start = stringPrefixStart(source, index);
      const parsed = readString(source, index);
      parts.push(source.slice(codeStart, start));
      parts.push(blank(source.slice(start, parsed.end)));
      spans.push({
        start,
        end: parsed.end,
        contentStart: parsed.contentStart,
        contentEnd: parsed.contentEnd,
      });
      index = parsed.end;
      codeStart = parsed.end;
      continue;
    }
    index += 1;
  }
  parts.push(source.slice(codeStart));
  return {
    masked: parts.join(""),
    spans,
    lineStarts: lineStartsOf(source),
  };
}

function lineBounds(
  starts: number[],
  length: number,
  line: number,
): { start: number; end: number } {
  const start = starts[line - 1] ?? length;
  const end = starts[line] ?? length;
  return { start, end };
}

function indentWidth(line: string): number {
  let width = 0;
  for (const character of line) {
    if (character === " ") {
      width += 1;
    } else if (character === "\t") {
      width += 4;
    } else {
      break;
    }
  }
  return width;
}

function firstBodyLine(
  masked: string,
  starts: number[],
  fromLine: number,
): { line: number; indent: number } | null {
  for (let line = fromLine; line <= starts.length; line += 1) {
    const { start, end } = lineBounds(starts, masked.length, line);
    if (start >= masked.length) {
      break;
    }
    const text = masked.slice(start, end);
    if (text.trim() !== "") {
      return { line, indent: indentWidth(text) };
    }
  }
  return null;
}

function matchingParen(masked: string, open: number): number {
  let depth = 0;
  for (let index = open; index < masked.length; index += 1) {
    const character = masked[index];
    if (character === "(") {
      depth += 1;
    } else if (character === ")") {
      depth -= 1;
      if (depth === 0) {
        return index;
      }
    }
  }
  return -1;
}

function skipWhitespace(text: string, from: number): number {
  let index = from;
  while (index < text.length && /\s/.test(text[index])) {
    index += 1;
  }
  return index;
}

function topLevelColon(text: string, from: number): number {
  let depth = 0;
  for (let index = from; index < text.length; index += 1) {
    const character = text[index];
    if (character === "(" || character === "[" || character === "{") {
      depth += 1;
    } else if (character === ")" || character === "]" || character === "}") {
      depth -= 1;
    } else if (character === ":" && depth === 0) {
      return index;
    }
  }
  return -1;
}

function splitTopLevel(text: string, separator: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let start = 0;
  let quote: string | null = null;
  let triple = false;
  let escaped = false;
  for (let index = 0; index < text.length; index += 1) {
    const character = text[index];
    if (escaped) {
      escaped = false;
      continue;
    }
    if (quote) {
      if (character === "\\") {
        escaped = true;
      } else if (
        triple
          ? text.startsWith(quote.repeat(3), index)
          : character === quote
      ) {
        if (triple) {
          index += 2;
        }
        quote = null;
      }
      continue;
    }
    if (character === "'" || character === '"') {
      quote = character;
      triple = text.startsWith(character.repeat(3), index);
      if (triple) {
        index += 2;
      }
      continue;
    }
    if (character === "(" || character === "[" || character === "{") {
      depth += 1;
    } else if (character === ")" || character === "]" || character === "}") {
      depth -= 1;
    } else if (character === separator && depth === 0) {
      parts.push(text.slice(start, index));
      start = index + 1;
    }
  }
  parts.push(text.slice(start));
  return parts;
}

function splitFirstTopLevel(
  text: string,
  separator: string,
): { before: string; after: string | null } {
  const parts = splitTopLevel(text, separator);
  if (parts.length === 1) {
    return { before: text, after: null };
  }
  return {
    before: parts[0],
    after: parts.slice(1).join(separator),
  };
}

export function compactWhitespace(value: string): string {
  return value.replace(/\s+/g, " ").trim();
}

export function parseParameters(raw: string): InterfaceParameter[] {
  const parameters: InterfaceParameter[] = [];
  let keywordOnly = false;
  for (const part of splitTopLevel(raw, ",")) {
    let text = part.trim();
    if (text === "" || text === "/") {
      continue;
    }
    if (text === "*") {
      keywordOnly = true;
      continue;
    }
    let kind: InterfaceParameter["kind"] = keywordOnly
      ? "keyword-only"
      : "positional";
    if (text.startsWith("**")) {
      kind = "keyword-variadic";
      text = text.slice(2).trim();
    } else if (text.startsWith("*")) {
      kind = "variadic";
      text = text.slice(1).trim();
      keywordOnly = true;
    }
    const defaultSplit = splitFirstTopLevel(text, "=");
    const nameSplit = splitFirstTopLevel(defaultSplit.before, ":");
    const name = nameSplit.before.trim();
    if (!name) {
      continue;
    }
    const annotation = nameSplit.after?.trim() ?? "";
    const defaultValue = defaultSplit.after?.trim() ?? null;
    parameters.push({
      name,
      annotation: annotation === "" ? null : annotation,
      defaultValue,
      required:
        defaultValue === null &&
        kind !== "variadic" &&
        kind !== "keyword-variadic",
      kind,
    });
  }
  return parameters;
}

export function cleanDocstring(value: string): string {
  const normalized = value.replace(/\r\n?/g, "\n");
  const lines = normalized.split("\n");
  while (lines.length > 0 && lines[0].trim() === "") {
    lines.shift();
  }
  if (lines.length === 0) {
    return "";
  }
  lines[0] = lines[0].trimEnd();
  const rest = lines
    .slice(1)
    .filter((line) => line.trim() !== "")
    .map((line) => line.replace(/\t/g, "    "));
  const indent =
    rest.length === 0
      ? 0
      : Math.min(
          ...rest.map((line) => {
            const match = /^ */.exec(line);
            return match ? match[0].length : 0;
          }),
        );
  const cleaned = lines.map((line, index) => {
    if (index === 0) {
      return line;
    }
    const expanded = line.replace(/\t/g, "    ");
    let remove = 0;
    while (remove < indent && expanded[remove] === " ") {
      remove += 1;
    }
    return expanded.slice(remove);
  });
  return cleaned.join("\n").trim();
}

export function docSummary(doc: string): string {
  const paragraph = doc.split(/\n\s*\n/, 1)[0] ?? "";
  return compactWhitespace(paragraph);
}

export interface ParsedReferences {
  theory: string[];
  validation: string[];
  /** References dropped by the per-symbol cap. */
  surplus: number;
}

export function parseReferences(doc: string): ParsedReferences {
  const theory: string[] = [];
  const validation: string[] = [];
  for (const line of doc.split("\n")) {
    const text = line.trim();
    if (text.startsWith("Theory:")) {
      theory.push(...splitReferences(text.slice("Theory:".length)));
    } else if (text.startsWith("Validation:")) {
      validation.push(
        ...splitReferences(text.slice("Validation:".length)),
      );
    }
  }
  const total = theory.length + validation.length;
  if (total <= MAX_REFERENCES_PER_SYMBOL) {
    return { theory, validation, surplus: 0 };
  }
  // Mirror the backend indexer: keep theory references first, then fill the
  // remaining budget with validation references, and drop the rest.
  const keptTheory = theory.slice(0, MAX_REFERENCES_PER_SYMBOL);
  const keptValidation = validation.slice(
    0,
    MAX_REFERENCES_PER_SYMBOL - keptTheory.length,
  );
  return {
    theory: keptTheory,
    validation: keptValidation,
    surplus: total - MAX_REFERENCES_PER_SYMBOL,
  };
}

function splitReferences(value: string): string[] {
  return value
    .split(",")
    .map((item) => item.trim())
    .filter((item) => item !== "");
}

function firstDocstringSpan(
  spans: StringSpan[],
  masked: string,
  from: number,
): StringSpan | null {
  for (const span of spans) {
    if (span.start < from) {
      continue;
    }
    if (masked.slice(from, span.start).trim() === "") {
      return span;
    }
    return null;
  }
  return null;
}

function parseDefinition(
  source: string,
  masked: string,
  spans: StringSpan[],
  lineStarts: number[],
  line: number,
  defMatch: RegExpExecArray,
  prefix: string,
  isMethod: boolean,
): ParsedPythonInterface | null {
  const defOffset = lineBounds(lineStarts, source.length, line).start;
  const open = masked.indexOf("(", defOffset + defMatch.index);
  if (open === -1) {
    return null;
  }
  const close = matchingParen(masked, open);
  if (close === -1) {
    return null;
  }
  const paramsRaw = source.slice(open + 1, close);
  let cursor = skipWhitespace(masked, close + 1);
  let returns: string | null = null;
  if (masked.startsWith("->", cursor)) {
    const arrow = cursor + 2;
    const colon = topLevelColon(masked, arrow);
    if (colon !== -1) {
      returns = compactWhitespace(source.slice(arrow, colon)) || null;
      cursor = colon;
    }
  }
  const colon = cursor < masked.length && masked[cursor] === ":"
    ? cursor
    : topLevelColon(masked, cursor);
  const docSpan =
    colon === -1 ? null : firstDocstringSpan(spans, masked, colon + 1);
  const doc = docSpan
    ? cleanDocstring(source.slice(docSpan.contentStart, docSpan.contentEnd))
    : "";
  const references = parseReferences(doc);
  const defIndent = indentWidth(
    masked.slice(
      lineBounds(lineStarts, source.length, line).start,
      lineBounds(lineStarts, source.length, line).end,
    ),
  );
  const bodyLine = colon === -1 ? line : offsetToLine(lineStarts, colon);
  let endLine = offsetToLine(lineStarts, Math.max(colon, 0));
  for (let next = bodyLine + 1; next <= lineStarts.length; next += 1) {
    const bounds = lineBounds(lineStarts, masked.length, next);
    if (bounds.start >= masked.length) {
      endLine = offsetToLine(lineStarts, Math.max(masked.length - 1, 0));
      break;
    }
    const text = masked.slice(bounds.start, bounds.end);
    if (text.trim() === "") {
      endLine = next;
      continue;
    }
    if (indentWidth(text) <= defIndent) {
      endLine = next - 1;
      break;
    }
    endLine = next;
  }
  const name = defMatch[1];
  const allParameters = parseParameters(paramsRaw);
  const receiverRemoved =
    isMethod &&
    allParameters.length > 0 &&
    (allParameters[0].name === "self" || allParameters[0].name === "cls");
  const parameters = receiverRemoved
    ? allParameters.slice(1)
    : allParameters;
  const signatureParams = receiverRemoved
    ? splitTopLevel(paramsRaw, ",").slice(1).join(",")
    : paramsRaw;
  return {
    name: `${prefix}${name}`,
    line,
    endLine,
    signature: `(${compactWhitespace(signatureParams)})${
      returns ? ` -> ${returns}` : ""
    }`,
    parameters,
    returns,
    doc,
    summary: docSummary(doc),
    theory: references.theory,
    validation: references.validation,
    referenceSurplus: references.surplus,
    isPublic: !name.startsWith("_"),
    isMethod,
  };
}

const DEF_PATTERN = /^\s*(?:async\s+)?def\s+([A-Za-z_]\w*)\s*\(/;
const CLASS_PATTERN = /^\s*class\s+([A-Za-z_]\w*)/;
const FUNCTION_DEFINITION_PATTERN =
  /^\s*(?:async\s+)?def\s+([\p{L}_][\p{L}\p{N}_]*)\s*\(/u;

/**
 * The first line where `name` is defined as a function. The scan runs over the
 * masked source, so a `def` inside a string or comment never counts. This
 * matches the backend's tree-sitter discovery for the supported subset:
 * top-level, nested, method, and decorated definitions whose `def` header
 * starts on one line.
 */
export function functionDefinitionLine(
  source: string,
  name: string,
): number | null {
  const { masked, lineStarts } = maskSource(source);
  for (let line = 1; line <= lineStarts.length; line += 1) {
    const { start, end } = lineBounds(lineStarts, masked.length, line);
    if (start >= masked.length) {
      break;
    }
    const match = FUNCTION_DEFINITION_PATTERN.exec(masked.slice(start, end));
    if (match && match[1] === name) {
      return line;
    }
  }
  return null;
}

export function parsePythonModule(source: string): ParsedPythonModule {
  const { masked, spans, lineStarts } = maskSource(source);
  const moduleSpan = firstDocstringSpan(spans, masked, 0);
  const moduleDoc = moduleSpan
    ? cleanDocstring(source.slice(moduleSpan.contentStart, moduleSpan.contentEnd))
    : "";
  const interfaces: ParsedPythonInterface[] = [];
  const totalLines = lineStarts.length;
  for (let line = 1; line <= totalLines; line += 1) {
    const bounds = lineBounds(lineStarts, masked.length, line);
    if (bounds.start >= masked.length) {
      break;
    }
    const text = masked.slice(bounds.start, bounds.end);
    if (text.trim() === "" || indentWidth(text) !== 0) {
      continue;
    }
    const defMatch = DEF_PATTERN.exec(text);
    if (defMatch) {
      const parsed = parseDefinition(
        source,
        masked,
        spans,
        lineStarts,
        line,
        defMatch,
        "",
        false,
      );
      if (parsed) {
        interfaces.push(parsed);
      }
      continue;
    }
    const classMatch = CLASS_PATTERN.exec(text);
    if (!classMatch) {
      continue;
    }
    const body = firstBodyLine(masked, lineStarts, line + 1);
    if (!body || body.indent === 0) {
      continue;
    }
    for (let methodLine = body.line; methodLine <= totalLines; methodLine += 1) {
      const methodBounds = lineBounds(lineStarts, masked.length, methodLine);
      if (methodBounds.start >= masked.length) {
        break;
      }
      const methodText = masked.slice(methodBounds.start, methodBounds.end);
      if (methodText.trim() === "") {
        continue;
      }
      const methodIndent = indentWidth(methodText);
      if (methodIndent < body.indent) {
        break;
      }
      if (methodIndent !== body.indent) {
        continue;
      }
      const methodMatch = DEF_PATTERN.exec(methodText);
      if (!methodMatch) {
        continue;
      }
      const parsed = parseDefinition(
        source,
        masked,
        spans,
        lineStarts,
        methodLine,
        methodMatch,
        `${classMatch[1]}.`,
        true,
      );
      if (parsed) {
        interfaces.push(parsed);
      }
    }
  }
  interfaces.sort((left, right) => left.line - right.line);
  return {
    doc: moduleDoc,
    summary: docSummary(moduleDoc),
    interfaces,
  };
}
