import { lstat, open, realpath, opendir } from "node:fs/promises";
import { constants } from "node:fs";
import {createHash} from "node:crypto";
import path from "node:path";
import { parse } from "yaml";
import { z } from "zod";
import { resolveCodeRange } from "../../frontend/src/lib/resolveCodeRange.ts";
import { verifiedColumns } from "../../frontend/src/lib/linkColumns.ts";
import { projectPathParts } from "../../frontend/src/lib/files.ts";

export class ProjectError extends Error {}
const fail = message => { throw new ProjectError(message); };
const MiB = 1024 * 1024;
const text = data => new TextDecoder("utf-8", { fatal: true }).decode(data);
// Rust returns the BOM as U+FEFF. Keep it in source preimages and UTF-16 offsets.
const sourceText = data => new TextDecoder("utf-8", {fatal:true,ignoreBOM:true}).decode(data);
const parseYaml = data => parse(text(data), { maxAliasCount: 0, uniqueKeys: true });
const id = z.string().min(1).max(256);
const line = z.number().int().positive();
const quote = z.object({ text: z.string(),hash:z.string().optional(),ordinal:z.number().optional() });
const fraction = z.number().int().min(0).max(1_000_000);
const area = z.object({ page:line, left:fraction, top:fraction, right:fraction, bottom:fraction,
  digest:z.string().regex(/^[\da-f]{64}$/i) });
const registry = z.object({
  schema: z.union([z.literal(3), z.literal(4)]),
  regions: z.array(z.object({
    id, label: z.string(), summary: z.string().default(""), review: z.string().optional(),
    muted: z.boolean().default(false),
    parent_id:id.nullish(),
    theory: z.object({ path: z.string(), start: quote, end: quote.optional(), area:area.nullish() }),
  })),
  links: z.array(z.object({
    id, region_id: id.nullish(), muted: z.boolean().default(false),
    role: z.string().optional(), review: z.string().optional(), note:z.string().default(""),
    code: z.object({
      path: z.string(), symbol: z.string().nullish(), start: line, end: line,
      snippet: z.string().max(8192).nullish(), start_column: line.nullish(), end_column: line.nullish(),
    }),
  })),
});

function safeParts(file) {
  const parts = projectPathParts(file);
  if (!parts) fail("Unsupported project path.");
  return parts;
}

const isDoc = file => /^(?:papers\/.+\.pdf|theory\/.+\.(?:md|pdf))$/i.test(file);
const isCode = file => /^code\/.+\.(?:py|pyi|rs|c|h|cc|cpp|cxx|hpp|cu|cuh|go|java|js|mjs|ts|tsx|jsx|vue|jl|r|m|swift|kt|scala|cs|rb|sh|lua)$/i.test(file);

export async function project(directory) {
  if (!directory || !path.isAbsolute(directory)) fail("Pass an absolute project directory.");
  let root;
  try { root = await realpath(directory); }
  catch { fail("Cannot open the project directory. Check its location and permissions."); }

  async function checked(file) {
    let target = root;
    for (const part of safeParts(file)) {
      target = path.join(target, part);
      if ((await lstat(target)).isSymbolicLink()) fail("Links are not readable.");
    }
    const relative = path.relative(root, await realpath(target));
    if (relative !== file.split("/").join(path.sep)) fail("Path is outside the project.");
    return target;
  }

  async function read(file, limit) {
    const target = await checked(file);
    if (!(await lstat(target)).isFile()) fail("Expected a regular file.");
    const handle = await open(target, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0));
    try {
      const stat = await handle.stat();
      if (!stat.isFile() || stat.nlink !== 1 || stat.size > limit) fail("File exceeds limits or is not a regular project file.");
      const data = Buffer.alloc(stat.size);
      let offset = 0;
      while (offset < data.length) {
        const { bytesRead } = await handle.read(data, offset, data.length - offset, offset);
        if (!bytesRead) fail("File changed during reading. Retry.");
        offset += bytesRead;
      }
      if ((await handle.stat()).mtimeMs !== stat.mtimeMs) fail("File changed during reading. Retry.");
      return data;
    } finally { await handle.close(); }
  }

  let manifest;
  try {
    manifest = z.object({ name: z.string().min(1).max(512) }).parse(parseYaml(await read("project.yaml", MiB)));
  } catch (error) {
    if (error.code === "ENOENT") fail("Missing project.yaml. Choose the saved Heron project root, not its papers or code subfolder.");
    fail("Cannot read project.yaml. Check its format, name and file permissions.");
  }

  async function snapshot() {
    let data;
    try { data = await read("theory/links.yaml", MiB); }
    catch (error) {
      if (error.code === "ENOENT") return { cards: [], links: [] };
      throw error;
    }
    let file;
    try { file = registry.parse(parseYaml(data)); }
    catch { fail("Invalid or unsupported theory/links.yaml. Expected Heron schema 3 or 4."); }
    for (const rows of [file.regions, file.links]) {
      if (new Set(rows.map(row => row.id)).size !== rows.length) fail("Duplicate registry IDs.");
    }
    const visible = new Map(file.regions.filter(r => !r.muted).map(r => [r.id,r]));
    const cards = Array.from(visible.values(), r => {
      safeParts(r.theory.path);
      if (!isDoc(r.theory.path)) fail("Unsupported document in registry.");
      const parent=visible.get(r.parent_id);
      const box=r.theory.area;
      if (box && (box.left>=box.right || box.top>=box.bottom || !/\.pdf$/i.test(r.theory.path)))
        fail("Invalid PDF block in theory/links.yaml.");
      return { id: r.id, label: r.label, summary: r.summary, review: r.review,
        parentId:parent && parent!==r && parent.theory.path===r.theory.path ? parent.id : undefined,
        area:box ?? undefined, page:box?.page,
        document: r.theory.path, startQuote: r.theory.start.text, endQuote: r.theory.end?.text,
        startHash:r.theory.start.hash,endHash:r.theory.end?.hash,ordinal:r.theory.start.ordinal };
    });
    // Desktop folder grants are not project grants. Do not advertise the
    // virtual key, selected excerpt, symbol or linked location to a client.
    const links = file.links.filter(l => !l.muted && visible.has(l.region_id) && !l.code.path.startsWith(".heron-ref/"));
    return { cards, links };
  }

  async function overview() {
    const { cards, links } = await snapshot();
    const documents = [];
    let remaining = 4000;
    async function visit(folder) {
      try {
        for await (const entry of await opendir(await checked(folder))) {
          if (--remaining < 0 || documents.length >= 200) break;
          if (entry.name.startsWith(".") || entry.isSymbolicLink()) continue;
          const file = folder + "/" + entry.name;
          if (entry.isDirectory() && file.split("/").length < 12) await visit(file);
          else if (entry.isFile() && isDoc(file)) documents.push(file);
        }
      } catch (error) { if (error.code !== "ENOENT") throw error; }
    }
    await visit("papers");
    await visit("theory");
    return { name: manifest.name, documents: documents.sort(), truncated: remaining < 0 || documents.length >= 200,
      regionCount: cards.length, linkCount: links.length };
  }

  async function resolve(link, withText = true, cached) {
    const { code } = link;
    const base = { id: link.id, symbol: code.symbol, role: link.role, review: link.review,
      ...(withText && link.note ? {note:link.note} : {}) };
    if (!isCode(code.path) || code.end < code.start) return { ...base, status: "unsupported" };
    try {
      const source = cached ?? sourceText(await read(code.path, 2 * MiB));
      const anchor = { ...code, startColumn: code.start_column, endColumn: code.end_column };
      const range = resolveCodeRange(source, anchor);
      if (range.status === "stale") return { ...base, path: code.path, status: "stale" };
      const excerpt = source.split(/\r\n?|\n/).slice(range.start - 1, range.end).join("\n");
      const columns = verifiedColumns(excerpt,anchor,range);
      if (columns===null) return { ...base, path:code.path, status:"stale" };
      const result = { ...base, path: code.path, start:range.start, end:range.end, status:range.status };
      if (columns) {
        result.startColumn=columns.startColumn;
        result.endColumn=columns.endColumn;
        if (withText && columns.selection.length<=6000) result.selection=columns.selection;
      }
      if (!withText) return result;
      return { ...result, excerpt: excerpt.slice(0, 6000), truncated: excerpt.length > 6000 };
    } catch (error) {
      return { ...base, status: error.code === "ENOENT" ? "missing" : "unavailable" };
    }
  }

  async function document({ file, page, offset }) {
    if (!isDoc(file)) fail("Choose a paper PDF or a theory PDF/Markdown file.");
    const pdf = /\.pdf$/i.test(file);
    const data = await read(file, pdf ? 32 * MiB : 2 * MiB);
    const digest=createHash("sha256").update(data).digest("hex");
    let body, pages = 1;
    if (pdf) {
      const { getDocument } = await import("pdfjs-dist/legacy/build/pdf.mjs");
      const task = getDocument({ data: new Uint8Array(data), verbosity: 0, isEvalSupported: false,
        useSystemFonts: false, disableFontFace: true, stopAtErrors: true });
      try {
        const doc = await task.promise;
        pages = doc.numPages;
        if (page > pages) fail("Page is out of bounds.");
        const content = await (await doc.getPage(page)).getTextContent();
        body = content.items.map(i => (i.str ?? "") + (i.hasEOL ? "\n" : " ")).join("").trim();
      } finally { await task.destroy(); }
    } else {
      if (page !== 1) fail("Markdown uses page 1. Use offset to continue.");
      body = text(data);
    }
    const chunk = body.slice(offset, offset + 8000);
    return { file, page, pages, digest, text: chunk, nextOffset: offset + chunk.length < body.length ? offset + chunk.length : null };
  }

  async function reverse({ file, line, column, offset }) {
    const { cards, links } = await snapshot();
    const matches = links.filter(l => l.code.path === file);
    if (!isCode(file) || !matches.length) fail("No registered links for this source.");
    const source = sourceText(await read(file, 2 * MiB));
    const row=column ? source.split(/\r\n?|\n/)[line-1] : undefined;
    if (column && (row===undefined || column>row.length+1)) fail("Column is outside the source line.");
    const hits = [];
    let stale = 0;
    for (const link of matches.slice(offset, offset + 40)) {
      const range = await resolve(link, false, source);
      if (!range.start) { stale++; continue; }
      if (line >= range.start && line <= range.end) {
        if (column && range.startColumn && ((line===range.start && column<range.startColumn) ||
            (line===range.end && column>=range.endColumn))) continue;
        const card = cards.find(c => c.id === link.region_id);
        hits.push({ regionId: card.id, label: card.label.slice(0, 160), document: card.document,
          parentId: card.parentId, page:card.page, hasNote:!!link.note.trim(), ...range });
      }
    }
    if (column) {
      const width=hit=>hit.startColumn ? hit.endColumn-hit.startColumn : 0;
      hits.sort((a,b)=>Number(!!b.startColumn)-Number(!!a.startColumn) ||
        (a.end-a.start)-(b.end-b.start) || width(a)-width(b));
    }
    return { hits, stale, nextOffset: offset + 40 < matches.length ? offset + 40 : null };
  }

  return { snapshot, overview, resolve, document, reverse };
}
