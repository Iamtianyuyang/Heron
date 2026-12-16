import type { Bridge, CodeSelection, ProjectInfo, ProjectSnapshot, TheoryLinksFile } from "./types";
import { localResearch } from "./researchStore";
import type { GoalCheckpoint } from "./goalActivity";
import { activeTask, readTasks } from "./researchTasks";
import { writeProjectText } from "./projectText";

export interface Revision {
  id: string;
  date: string;
  path: string;
  before: string;
  after: string;
  kind: "save" | "create" | "snapshot" | "restore" | "copy" | "agent";
  status: "pending" | "saved" | "failed";
  paper: string;
  git: Pick<ProjectInfo,"branch" | "revision" | "dirty">;
  line: number;
  task?: string;
  goal?: GoalCheckpoint;
  selection?: CodeSelection | null;
  range?:{ start:number;end:number };
  card?: string;
  link?: string;
  registry?: TheoryLinksFile;
  snapshot?: ProjectSnapshot;
  reason?: string;
  next?: string;
  conclusion?: string;
  group?: {
    id: string;
    files: string[];
    links: string[];
    deferred: string[];
    parts?: import("./draftGroups").DraftPart[];
    recovery?: {at:string;decision:"unchanged"|"applied"|"rolled-back"};
    origin?: {label:string;mode:"manual"|"paired"|"project"|"fresh";session?:string};
    agent?: {label:string;fingerprint:string;grantId:string};
    outcome?: "approved" | "changes" | "reverted";
    reviewAt?: string;
    reverts?: string;
  };
}
export function revision(project: ProjectInfo, path: string, before: string, after: string,
  paper: string, line: number, kind: Revision["kind"]): Revision {
  const { branch, revision, dirty } = project;
  const date = new Date().toISOString();
  return { id: date + "-" + crypto.randomUUID(), date, path, before, after, kind, paper,
    line, git: { branch, revision, dirty }, status: "pending" };
}

export function storeRevision(root: string, row: Revision) {
  return localResearch.put("history", [root, row.path, row.id], row);
}
export async function revisions(root: string, path?: string) {
  const prefix = path ? [root, path] : [root];
  const range = IDBKeyRange.bound(prefix, [...prefix, []]);
  const rows = await localResearch.list<Revision>("history", range);
  return rows.filter(row => row.status !== "failed").sort((a,b) => b.id.localeCompare(a.id));
}

// The preimage must be durable before attempting a guarded disk write.
// A power interruption leaves an explicitly unconfirmed row, never a false save.
export async function writeRevision(bridge: Bridge, root: string, row: Revision) {
  if(row.kind==="save")row.task=activeTask(await readTasks(root))?.id;
  await storeRevision(root, row);
  try {
    await writeProjectText(bridge, root, row.path, row.kind === "copy" || row.kind === "create" ? null : row.before, row.after);
  } catch (cause) {
    await storeRevision(root, { ...row, status: "failed" }).catch(() => {});
    throw cause;
  }
  row.status = "saved";
  window.dispatchEvent(new CustomEvent("heron:source-written", { detail: {root,path:row.path} }));
  try { await storeRevision(root, row); return true; }
  catch { return false; }
}

export function lineMatches(body: string, fragment: string) {
  const needle = fragment.replace(/\r\n?/g,"\n").trim();
  if (!needle) return [];
  const lines = body.replace(/\r\n?/g,"\n");
  const matches: number[] = [];
  let from = 0;
  while (matches.length < 30) {
    const pos = lines.indexOf(needle, from);
    if (pos < 0) break;
    matches.push(lines.slice(0, pos).split("\n").length);
    from = pos + needle.length;
  }
  return matches;
}

// Use unique surrounding lines to relocate a changed block. A non-unique
// window remains a candidate. Never persist a guessed replacement anchor.
export function resumeRange(before: string, current: string, start: number, end: number) {
  const old = before.split(/\r?\n/), now = current.split(/\r?\n/);
  const original = old.slice(start - 1, end).join("\n");
  const matches = lineMatches(current, original);
  if (before === current || matches.length === 1)
    return { status: "located" as const, line: before===current ? start : matches[0] ?? start, matches, original, latest: original };
  const heads = matches.length ? matches : lineMatches(current, old[start-1] ?? "");
  if (heads.length > 1) return { status: "ambiguous" as const, line: start, matches: heads, original, latest: "" };
  const line = heads[0] ?? Math.min(start, now.length);
  const tails = lineMatches(current, old[end-1] ?? "").filter(n => n >= line);
  const last = tails.length === 1 && tails[0] < line + Math.max(25,(end-start)*2) ? tails[0] : line + end - start;
  return { status: heads.length ? "changed" as const : "unknown" as const, line,
    matches: [], original, latest: now.slice(line-1, last).join("\n") };
}
