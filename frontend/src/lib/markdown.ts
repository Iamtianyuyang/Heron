import MarkdownIt from "markdown-it";
import type {
  Env,
  MarkdownIt as MarkdownItInstance,
  StateCore,
} from "markdown-it";
import katex from "katex";
import { createHeadingSlugger, headingText, slugifyHeading } from "./headingSlugs";

export { slugifyHeading };

export interface DocHeading {
  level: number;
  text: string;
  id: string;
}

export type DocLinkKind =
  | "external"
  | "anchor"
  | "doc"
  | "code"
  | "project"
  | "missing";

export interface DocLink {
  href: string;
  kind: DocLinkKind;
  path: string | null;
  anchor: string | null;
  startLine: number | null;
  endLine: number | null;
  missing: boolean;
}

export interface DocumentRender {
  html: string;
  headings: DocHeading[];
  links: DocLink[];
}

export interface CodeAssociation {
  path: string;
  startLine: number | null;
  endLine: number | null;
  missing: boolean;
  count: number;
}

interface DocEnv extends Env {
  docPath: string;
  knownPaths: Set<string>;
  headings: DocHeading[];
  links: DocLink[];
}

const SAFE_PROTOCOL = /^(https?|mailto):/i;
const SCHEME = /^[a-z][a-z0-9+.-]*:/i;
// The schemes both renderers may hand to the desktop opener. Protocol-relative
// URLs are opened as https by externalHref.
const EXTERNAL_HREF = /^(https?:|mailto:|\/\/)/i;

/** Whether a link may leave the app through the system opener. */
export function isExternalHref(href: string): boolean {
  return EXTERNAL_HREF.test(href.trim());
}

function safeDecode(value: string): string {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

function escapeAttribute(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/"/g, "&quot;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;");
}

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function renderMath(
  content: string,
  displayMode: boolean,
  errorBox: boolean,
): string {
  if (!errorBox) {
    return katex.renderToString(content, {
      displayMode,
      throwOnError: false,
      strict: "ignore",
      trust: false,
      errorColor: "#8a3b32",
    });
  }
  try {
    return katex.renderToString(content, {
      displayMode,
      throwOnError: true,
      strict: "ignore",
      trust: false,
    });
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    return `<span class="katex-error" title="${escapeAttribute(message)}">${escapeHtml(content)}</span>`;
  }
}

export function normalizeProjectPath(path: string): string | null {
  const parts = path.replace(/\\/g, "/").split("/");
  const output: string[] = [];
  for (const part of parts) {
    if (!part || part === ".") {
      continue;
    }
    if (part === "..") {
      if (output.length === 0) {
        return null;
      }
      output.pop();
      continue;
    }
    output.push(part);
  }
  return output.length > 0 ? output.join("/") : null;
}

function resolveRelativePath(path: string, docPath: string): string | null {
  const normalized = path.replace(/\\/g, "/");
  if (normalized.startsWith("/")) {
    return normalizeProjectPath(normalized.slice(1));
  }
  const base = docPath.split("/").slice(0, -1).join("/");
  return normalizeProjectPath(base ? `${base}/${normalized}` : normalized);
}

export function parseLineAnchor(
  fragment: string,
): { startLine: number; endLine: number } | null {
  const match = /^L(\d+)(?:C\d+)?(?:-L?(\d+)(?:C\d+)?)?$/i.exec(fragment.trim());
  if (!match) {
    return null;
  }
  const start = Number(match[1]);
  if (!Number.isSafeInteger(start) || start < 1) {
    return null;
  }
  const end = match[2] ? Number(match[2]) : start;
  const safeEnd = Number.isSafeInteger(end) && end >= start ? end : start;
  return { startLine: start, endLine: safeEnd };
}

export function lineRangeLabel(
  link: Pick<DocLink, "startLine" | "endLine">,
): string | null {
  if (link.startLine === null) {
    return null;
  }
  if (link.endLine === null || link.endLine === link.startLine) {
    return `L${link.startLine}`;
  }
  return `L${link.startLine}–L${link.endLine}`;
}

export function externalHref(href: string): string {
  const trimmed = href.trim();
  // Markdown may carry a scheme-relative URL copied from a web page. The
  // desktop opener only accepts explicit schemes, so open it as https.
  return trimmed.startsWith("//") ? `https:${trimmed}` : trimmed;
}

export function classifyLink(
  href: string,
  docPath: string,
  knownPaths: ReadonlySet<string>,
): DocLink {
  const raw = href.trim();
  const empty: DocLink = {
    href,
    kind: "missing",
    path: null,
    anchor: null,
    startLine: null,
    endLine: null,
    missing: true,
  };
  if (!raw) {
    return empty;
  }
  if (raw.startsWith("#")) {
    return {
      href,
      kind: "anchor",
      path: null,
      anchor: safeDecode(raw.slice(1)) || null,
      startLine: null,
      endLine: null,
      missing: false,
    };
  }
  if (isExternalHref(raw)) {
    return {
      href,
      kind: "external",
      path: null,
      anchor: null,
      startLine: null,
      endLine: null,
      missing: false,
    };
  }
  if (SCHEME.test(raw) && !raw.startsWith("//")) {
    return empty;
  }

  const hashIndex = raw.indexOf("#");
  const rawPath = hashIndex >= 0 ? raw.slice(0, hashIndex) : raw;
  const fragment = hashIndex >= 0 ? safeDecode(raw.slice(hashIndex + 1)) : "";
  const decodedPath = safeDecode(rawPath);
  if (!decodedPath) {
    return empty;
  }

  const relative = resolveRelativePath(decodedPath, docPath);
  const rootRelative = normalizeProjectPath(decodedPath);
  let target: string | null = null;
  if (relative && knownPaths.has(relative)) {
    target = relative;
  } else if (rootRelative && knownPaths.has(rootRelative)) {
    target = rootRelative;
  } else {
    target = relative ?? rootRelative;
  }
  if (!target) {
    return empty;
  }

  const lower = target.toLowerCase();
  const isDoc = lower.endsWith(".md") || lower.endsWith(".markdown") || lower.endsWith(".pdf");
  const isCode = target.startsWith("code/");
  const exists = knownPaths.has(target);
  const lines = isCode ? parseLineAnchor(fragment) : null;
  const kind: DocLinkKind = isDoc
    ? "doc"
    : isCode
      ? "code"
      : exists
        ? "project"
        : "missing";

  return {
    href,
    kind,
    path: target,
    anchor: isDoc && fragment && !lines ? fragment : null,
    startLine: lines?.startLine ?? null,
    endLine: lines?.endLine ?? null,
    missing: !exists,
  };
}

function describeLink(link: DocLink): string {
  if (link.kind === "code" && link.path) {
    const range = lineRangeLabel(link);
    return range
      ? `在源码中打开 ${link.path} · ${range}`
      : `在源码中打开 ${link.path}`;
  }
  if (link.kind === "doc" && link.path) {
    return link.anchor
      ? `打开文档 ${link.path}#${link.anchor}`
      : `打开文档 ${link.path}`;
  }
  if (link.kind === "project" && link.path) {
    return `在源码中打开 ${link.path}`;
  }
  if (link.kind === "anchor" && link.anchor) {
    return `跳到本节 ${link.anchor}`;
  }
  if (link.missing) {
    return link.path ? `未找到 ${link.path}` : "链接目标不存在";
  }
  return link.href;
}

export function codeAssociations(
  links: readonly DocLink[],
): CodeAssociation[] {
  const map = new Map<string, CodeAssociation>();
  for (const link of links) {
    if (link.kind !== "code" || !link.path) {
      continue;
    }
    const key = `${link.path}\u0000${link.startLine ?? ""}\u0000${link.endLine ?? ""}`;
    const existing = map.get(key);
    if (existing) {
      existing.count += 1;
      existing.missing = existing.missing || link.missing;
      continue;
    }
    map.set(key, {
      path: link.path,
      startLine: link.startLine,
      endLine: link.endLine,
      missing: link.missing,
      count: 1,
    });
  }
  return [...map.values()];
}

function collectHeadings(state: StateCore): void {
  const env = state.env as unknown as DocEnv;
  const slug = createHeadingSlugger();
  for (let index = 0; index < state.tokens.length; index += 1) {
    const token = state.tokens[index];
    if (token.type !== "heading_open") {
      continue;
    }
    const inline = state.tokens[index + 1];
    const text = headingText(inline?.type === "inline" ? inline.content : "");
    const base = slugifyHeading(text);
    // The contract gives an empty heading no anchor: it renders no ID and does
    // not consume a duplicate suffix.
    const id = base ? slug(text) : "";
    if (id) {
      token.attrSet("id", id);
    }
    env.headings.push({
      level: Number(token.tag.slice(1)),
      text,
      id,
    });
  }
}

function mathPlugin(md: MarkdownItInstance, errorBox: boolean): void {
  md.inline.ruler.before("escape", "math_inline", (state, silent) => {
    if (state.src.charCodeAt(state.pos) !== 0x24) {
      return false;
    }
    if (state.src.charCodeAt(state.pos + 1) === 0x24) {
      // The block rule owns `$$`.
      return false;
    }
    let end = state.pos + 1;
    while (end < state.posMax) {
      if (
        state.src.charCodeAt(end) === 0x24 &&
        state.src.charCodeAt(end - 1) !== 0x5c
      ) {
        break;
      }
      end += 1;
    }
    if (end >= state.posMax) {
      return false;
    }
    if (!silent) {
      const token = state.push("math_inline", "math", 0);
      token.content = state.src.slice(state.pos + 1, end);
      token.markup = "$";
    }
    state.pos = end + 1;
    return true;
  });

  md.block.ruler.before(
    "fence",
    "math_block",
    (state, startLine, endLine, silent) => {
      const lineStart = state.bMarks[startLine] + state.tShift[startLine];
      const lineEnd = state.eMarks[startLine];
      const line = state.src.slice(lineStart, lineEnd).trim();
      if (!line.startsWith("$$")) {
        return false;
      }
      if (line.length > 4 && line.endsWith("$$")) {
        if (!silent) {
          const token = state.push("math_block", "math", 0);
          token.content = line.slice(2, -2);
          token.markup = "$$";
          token.map = [startLine, startLine + 1];
        }
        state.line = startLine + 1;
        return true;
      }
      const body: string[] = [];
      const first = line.slice(2).trim();
      if (first) {
        body.push(first);
      }
      for (let next = startLine + 1; next < endLine; next += 1) {
        const nextStart = state.bMarks[next] + state.tShift[next];
        const nextEnd = state.eMarks[next];
        const nextLine = state.src.slice(nextStart, nextEnd);
        if (nextLine.trim() === "$$") {
          if (!silent) {
            const token = state.push("math_block", "math", 0);
            token.content = body.join("\n");
            token.markup = "$$";
            token.map = [startLine, next + 1];
          }
          state.line = next + 1;
          return true;
        }
        body.push(nextLine);
      }
      return false;
    },
  );

  md.renderer.rules.math_inline = (tokens, index) =>
    `<span class="math-inline">${renderMath(tokens[index].content, false, errorBox)}</span>`;

  md.renderer.rules.math_block = (tokens, index) =>
    `<div class="math-block">${renderMath(tokens[index].content, true, errorBox)}</div>\n`;
}

function createMarkdown(docs: boolean, breaks = false): MarkdownItInstance {
  const md = new MarkdownIt({
    html: false,
    linkify: true,
    breaks,
    typographer: false,
  });

  md.validateLink = (url: string): boolean => {
    const value = url.trim();
    if (!value) {
      return false;
    }
    if (
      value.startsWith("#") ||
      value.startsWith("/") ||
      value.startsWith("./") ||
      value.startsWith("../")
    ) {
      return true;
    }
    if (SAFE_PROTOCOL.test(value)) {
      return true;
    }
    return !SCHEME.test(value);
  };

  mathPlugin(md, docs);

  if (!docs) {
    const defaultLinkOpen =
      md.renderer.rules.link_open ??
      ((tokens, index, options, _env, self) =>
        self.renderToken(tokens, index, options));
    md.renderer.rules.link_open = (tokens, index, options, env, self) => {
      tokens[index].attrSet("target", "_blank");
      tokens[index].attrSet("rel", "noreferrer");
      return defaultLinkOpen(tokens, index, options, env, self);
    };
    return md;
  }

  md.core.ruler.push("doc_heading_ids", collectHeadings);

  md.renderer.rules.link_open = (tokens, index, options, env, self) => {
    const token = tokens[index];
    const docEnv = env as unknown as DocEnv;
    const href = token.attrGet("href");
    const link = classifyLink(
      typeof href === "string" ? href : "",
      docEnv.docPath,
      docEnv.knownPaths,
    );
    docEnv.links.push(link);

    token.attrJoin("class", "doc-link");
    token.attrSet("data-doc-kind", link.kind);
    if (link.path) {
      token.attrSet("data-doc-path", link.path);
    }
    if (link.anchor) {
      token.attrSet("data-doc-anchor", link.anchor);
    }
    if (link.startLine !== null) {
      token.attrSet("data-doc-start", String(link.startLine));
    }
    if (link.endLine !== null) {
      token.attrSet("data-doc-end", String(link.endLine));
    }
    if (link.missing) {
      token.attrSet("data-doc-missing", "true");
    }
    if (link.kind === "external") {
      token.attrSet("target", "_blank");
      token.attrSet("rel", "noreferrer");
    } else if (!token.attrGet("title")) {
      token.attrSet("title", describeLink(link));
    }
    return self.renderToken(tokens, index, options);
  };

  md.renderer.rules.table_open = () => '<div class="table-scroll"><table>\n';
  md.renderer.rules.table_close = () => "</table></div>\n";

  md.renderer.rules.heading_close = (tokens, index, options, _env, self) => {
    const open = tokens[index - 2];
    const inline = tokens[index - 1];
    const rawId =
      open?.type === "heading_open" ? open.attrGet("id") : null;
    const id =
      typeof rawId === "string"
        ? rawId
        : rawId === null
          ? null
          : String(rawId);
    const headingLabel = headingText(
      inline?.type === "inline" ? inline.content : "",
    );
    const label = headingLabel ? `本节链接：${headingLabel}` : "本节链接";
    const anchor = id
      ? `<a class="doc-heading-anchor" href="#${escapeAttribute(id)}" data-doc-kind="anchor" data-doc-anchor="${escapeAttribute(id)}" aria-label="${escapeAttribute(label)}" title="本节链接"><svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" aria-hidden="true" focusable="false"><path d="M6.5 9.5 9.5 6.5"/><path d="M7.2 4.6 8.5 3.3a2.4 2.4 0 0 1 3.4 3.4l-1.3 1.3"/><path d="M8.8 11.4 7.5 12.7a2.4 2.4 0 0 1-3.4-3.4l1.3-1.3"/></svg></a>`
      : "";
    return `${anchor}${self.renderToken(tokens, index, options)}`;
  };

  return md;
}

const md = createMarkdown(false);
const docMd = createMarkdown(true);
const agentMd = createMarkdown(false, true);
const writingMd = createMarkdown(false);

// Consume only the standalone markers emitted by the writer. The block
// parser already protects fenced code and keeps subsequent line numbers.
for (const instance of [docMd,writingMd,md]) {
  instance.block.ruler.before("paragraph","heron_metadata",(state,start,_end,silent)=>{
    if(state.tShift[start]!==0)return false;
    const line=state.src.slice(state.bMarks[start],state.eMarks[start]);
    if(!/^<!-- heron:(?:refs [0-9a-f]{64}|block [0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}) -->$/.test(line))return false;
    if(!silent)state.line=start+1;
    return true;
  });
}

// Resolve the writer's immutable project figures after rendering. Never put
// a path from Markdown into the network loader when opening a writing draft.
for (const renderer of [docMd, writingMd]) {
  const fallback = renderer.renderer.rules.image;
  renderer.renderer.rules.image = (tokens, index, options, env, self) => {
    const token = tokens[index];
    const src = String(token.attrGet("src") ?? "");
    const alt = escapeAttribute(token.content || "图片");
    if (/^media\/figure-[a-f0-9]{64}\.(?:png|jpg|webp)$/.test(src)) {
      return `<img class="writing-figure" data-figure="${src}" alt="${alt}" loading="lazy" />`;
    }
    if (renderer === writingMd || !fallback) return `<span class="unavailable-image">图片 · ${alt}</span>`;
    return fallback(tokens, index, options, env, self);
  };
}

export function renderWriting(source: string): string {
  return writingMd.render(source);
}

export function renderMarkdown(source: string): string {
  return md.render(source);
}

export function renderAgentMarkdown(source: string): string {
  return agentMd.render(source);
}

export function renderDocument(
  source: string,
  docPath: string,
  knownPaths: readonly string[],
): DocumentRender {
  const env: DocEnv = {
    docPath,
    knownPaths: new Set(knownPaths),
    headings: [],
    links: [],
  };
  const html = docMd.render(source, env);
  return { html, headings: env.headings, links: env.links };
}
