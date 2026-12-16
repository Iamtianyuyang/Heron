import type { Paper } from "./paperLibrary";
import type { Definition } from "./matchTable";
import type { QuoteSnapshot } from "./theoryAnchors";
import type { Bridge } from "./types";
import { digest } from "./researchStore";
import { writeProjectText } from "./projectText";

export interface NoteTerm extends Definition {
  anchor?: QuoteSnapshot;
  page: number;
}
export interface PaperNote {
  title: string;
  text: string;
  terms: NoteTerm[];
}
type Source = Pick<Paper,"id" | "title" | "edition">;
export type NoteCopy = { path:string; body:string; note:PaperNote };

export function noteMarkdown(note:PaperNote, paper:Source) {
  return [
    "# " + note.title, note.text,
    ...(note.terms.length ? ["## 符号词典", ...note.terms.map(t => [
      "### " + t.symbol, [t.scope,"第 " + t.page + " 页",t.variable,t.dimensions].filter(Boolean).join(" · "),
      t.meaning, t.anchor ? t.anchor.text.replace(/^/gm,"> ") : "",
    ].filter(Boolean).join("\n\n"))] : []),
    "来源 · " + [paper.title,paper.edition].filter(Boolean).join(" "),
  ].filter(Boolean).join("\n\n");
}

export async function handoff(note:PaperNote,paper:Source):Promise<NoteCopy> {
  const body = noteMarkdown(note,paper) + "\n";
  const id = await digest(new TextEncoder().encode(body).buffer);
  const path = "theory/paper-" + paper.id.slice(0,16) + "-" + id.slice(0,12) + ".md";
  return { path, body, note };
}

export function mergeTerms(previous:Definition[], note:PaperNote, path:string) {
  const ids = new Set(previous.map(t => t.id));
  const result = [...previous];
  for (const t of note.terms) {
    if (ids.has(t.id)) continue;
    ids.add(t.id);
    // The source quote is kept in the Markdown. A same-name symbol in
    // a new project does not imply a reviewed relationship.
    result.push({
      id:t.id,paper:path,symbol:t.symbol,meaning:t.meaning,dimensions:t.dimensions,
      variable:t.variable,scope:t.scope,ids:[],policy:"suggest",boundary:"paper",
    });
  }
  return result;
}

export async function publishNote(bridge:Bridge, root:string, copy:NoteCopy) {
  try { await writeProjectText(bridge,root,copy.path,null,copy.body); }
  catch (error) {
    const current = await bridge.readProjectFile(copy.path).catch(() => undefined);
    if (current?.content !== copy.body) throw error;
  }
}
