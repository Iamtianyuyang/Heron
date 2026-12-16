import type { ProjectEntry } from "../../lib/types";
import { categorize, type ExplorerCategory, type TextPredicate } from "./tree";

export const DIRECTORY_PAGE_SIZE = 1000;
export const LAZY_ROW_HEIGHT = 28;

export interface LazyNode {
  name: string;
  path: string;
  kind: "dir" | "file";
  category: ExplorerCategory;
  size: number | null;
  previewable: boolean;
}

export interface LazyDirectory {
  entries: LazyNode[];
  total: number;
  offset: number;
  hasMore: boolean;
  truncated: boolean;
}

/** Loaded pages keyed by project-relative directory. Missing means not read yet. */
export type LazyDirectories = Readonly<Record<string, LazyDirectory>>;

export interface ChainSegment {
  name: string;
  path: string;
}

export interface LazyRow {
  key: string;
  name: string;
  path: string;
  parentPath: string;
  kind: "file" | "dir" | "empty" | "more";
  category: ExplorerCategory;
  depth: number;
  expanded: boolean;
  childCount: number;
  previewable: boolean;
  selectable: boolean;
  loading: boolean;
  chain: ChainSegment[];
  total?: number;
}

export function lazyNode(entry: ProjectEntry, isText: TextPredicate): LazyNode {
  const path = entry.path.replace(/\\/g, "/").replace(/\/+$/, "");
  const slash = path.lastIndexOf("/");
  const name = slash === -1 ? path : path.slice(slash + 1);
  const previewable = entry.kind === "file" && isText(path);
  return {
    name,
    path,
    kind: entry.kind,
    category: categorize(path, entry.kind, previewable),
    size: entry.size,
    previewable,
  };
}

export function parentDirectory(path: string): string {
  const slash = path.lastIndexOf("/");
  return slash === -1 ? "" : path.slice(0, slash);
}

export function decodedName(segment: string): string {
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
}

export function scopeCrumbs(scope: string): ChainSegment[] {
  const crumbs: ChainSegment[] = [{ name: "项目根目录", path: "" }];
  if (!scope) return crumbs;
  const parts = scope.split("/");
  for (let index = 0; index < parts.length; index += 1) {
    crumbs.push({
      name: decodedName(parts[index]),
      path: parts.slice(0, index + 1).join("/"),
    });
  }
  return crumbs;
}

function appendRows(
  directories: LazyDirectories,
  expanded: ReadonlySet<string>,
  rows: LazyRow[],
  nodes: readonly LazyNode[],
  depth: number,
): void {
  for (const node of nodes) {
    if (node.kind === "file") {
      rows.push({
        key: `file:${node.path}`,
        name: node.name,
        path: node.path,
        parentPath: parentDirectory(node.path),
        kind: "file",
        category: node.category,
        depth,
        expanded: false,
        childCount: 0,
        previewable: node.previewable,
        selectable: true,
        loading: false,
        chain: [],
      });
      continue;
    }

    // Collapse directories that carry no branching information. Only loaded
    // pages, and only pages that are complete, participate. Each segment stays
    // clickable and expands into the real terminal directory's children.
    const chain: ChainSegment[] = [{ name: node.name, path: node.path }];
    let terminal = node;
    for (let hops = 0; hops < 256; hops += 1) {
      const bucket = directories[terminal.path];
      if (
        !bucket ||
        bucket.hasMore ||
        bucket.entries.length !== 1 ||
        bucket.entries[0].kind !== "dir"
      ) {
        break;
      }
      terminal = bucket.entries[0];
      chain.push({ name: terminal.name, path: terminal.path });
    }
    const bucket = directories[terminal.path];
    // A click can arrive while the first directory in a chain is still being
    // inspected. Keep that intent as the chain grows to its real terminal.
    const isExpanded = expanded.has(terminal.path) ||
      chain.some((segment) => expanded.has(segment.path));
    rows.push({
      key: `dir:${terminal.path}`,
      name: terminal.name,
      path: terminal.path,
      parentPath: parentDirectory(node.path),
      kind: "dir",
      category: "folder",
      depth,
      expanded: isExpanded,
      childCount: bucket?.total ?? 0,
      previewable: false,
      selectable: true,
      loading: !bucket,
      chain,
    });
    if (!isExpanded || !bucket) continue;

    if (bucket.entries.length === 0) {
      rows.push({
        key: `empty:${terminal.path}`,
        name: "空目录",
        path: terminal.path,
        parentPath: terminal.path,
        kind: "empty",
        category: "folder",
        depth: depth + 1,
        expanded: false,
        childCount: 0,
        previewable: false,
        selectable: false,
        loading: false,
        chain: [],
      });
    } else {
      appendRows(
        directories,
        expanded,
        rows,
        bucket.entries,
        depth + 1,
      );
    }
    if (bucket.hasMore) {
      rows.push({
        key: `more:${terminal.path}`,
        name: `已显示 ${bucket.entries.length} / ${bucket.total} 项，继续加载`,
        path: terminal.path,
        parentPath: terminal.path,
        kind: "more",
        category: "folder",
        depth: depth + 1,
        expanded: false,
        childCount: 0,
        previewable: false,
        selectable: true,
        loading: false,
        chain: [],
        total: bucket.total,
      });
    }
  }
}

/**
 * Build only the rows currently visible in one directory scope. A collapsed
 * chain costs one row regardless of how deep its real folders are.
 */
export function lazyRows(
  directories: LazyDirectories,
  scope: string,
  expanded: ReadonlySet<string>,
): LazyRow[] {
  const root = directories[scope];
  if (!root) return [];
  const rows: LazyRow[] = [];
  if (root.entries.length === 0) {
    rows.push({
      key: `empty:${scope}`,
      name: "空目录",
      path: scope,
      parentPath: scope,
      kind: "empty",
      category: "folder",
      depth: 0,
      expanded: false,
      childCount: 0,
      previewable: false,
      selectable: false,
      loading: false,
      chain: [],
    });
  } else {
    appendRows(directories, expanded, rows, root.entries, 0);
  }
  if (root.hasMore) {
    rows.push({
      key: `more:${scope}`,
      name: `已显示 ${root.entries.length} / ${root.total} 项，继续加载`,
      path: scope,
      parentPath: scope,
      kind: "more",
      category: "folder",
      depth: 0,
      expanded: false,
      childCount: 0,
      previewable: false,
      selectable: true,
      loading: false,
      chain: [],
      total: root.total,
    });
  }
  return rows;
}

/** Discover the compact chain behind each displayed directory. */
export function chainTerminals(
  bucket: LazyDirectory,
  directories: LazyDirectories,
): string[] {
  const pending: string[] = [];
  for (const node of bucket.entries) {
    if (node.kind !== "dir") continue;
    let terminal = node.path;
    for (let hops = 0; hops < 256; hops += 1) {
      const next = directories[terminal];
      if (
        !next ||
        next.hasMore ||
        next.entries.length !== 1 ||
        next.entries[0].kind !== "dir"
      ) {
        if (!next) pending.push(terminal);
        break;
      }
      terminal = next.entries[0].path;
    }
  }
  return pending;
}
