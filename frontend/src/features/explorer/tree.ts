import type { ProjectEntry } from "../../lib/types";

export type ExplorerEntryKind = "dir" | "file";

export type ExplorerCategory =
  | "folder"
  | "code"
  | "doc"
  | "test"
  | "experiment"
  | "data"
  | "text"
  | "binary";

export interface ExplorerNode {
  name: string;
  path: string;
  kind: ExplorerEntryKind;
  category: ExplorerCategory;
  size: number | null;
  previewable: boolean;
  children: ExplorerNode[];
}

export interface ExplorerRow {
  key: string;
  name: string;
  path: string;
  parentPath: string | null;
  kind: ExplorerEntryKind | "empty";
  category: ExplorerCategory;
  depth: number;
  expanded: boolean;
  childCount: number;
  previewable: boolean;
  selectable: boolean;
}

export interface ExplorerSearch {
  tree: ExplorerNode[];
  matches: number;
}

export type TextPredicate = (path: string) => boolean;

const EMPTY_KEY = "\u0000empty";
const TEST_FILE =
  /^test_.*\.py$|^.*_test\.(py|ts|tsx|js|jsx)$|^.*\.(test|spec)\.(ts|tsx|js|jsx)$/i;
const DOC_EXTENSION = /\.(md|markdown|tex|bib)$/i;

function normalizePath(path: string): string {
  return path
    .replace(/\\/g, "/")
    .replace(/^\.?\//, "")
    .replace(/\/+$/, "");
}

function basename(path: string): string {
  const index = path.lastIndexOf("/");
  return index === -1 ? path : path.slice(index + 1);
}

function parentOf(path: string): string {
  const index = path.lastIndexOf("/");
  return index === -1 ? "" : path.slice(0, index);
}

export function categorize(
  path: string,
  kind: ExplorerEntryKind,
  previewable = true,
): ExplorerCategory {
  if (kind === "dir") {
    return "folder";
  }
  const segments = normalizePath(path).split("/");
  const name = (segments[segments.length - 1] ?? path).toLowerCase();
  const folders = segments.slice(0, -1).map((segment) => segment.toLowerCase());
  if (folders.some((folder) => folder === "tests" || folder === "test")) {
    return "test";
  }
  if (TEST_FILE.test(name)) {
    return "test";
  }
  if (folders[0] === "experiments") {
    return "experiment";
  }
  if (folders[0] === "theory" || folders[0] === "papers" || DOC_EXTENSION.test(name)) {
    return "doc";
  }
  if (folders[0] === "data") {
    return "data";
  }
  if (folders[0] === "code") {
    return "code";
  }
  return previewable ? "text" : "binary";
}

function sortNodes(nodes: ExplorerNode[]): void {
  nodes.sort((left, right) => {
    if (left.kind !== right.kind) {
      return left.kind === "dir" ? -1 : 1;
    }
    return left.name.localeCompare(right.name, undefined, {
      numeric: true,
      sensitivity: "base",
    });
  });
  for (const node of nodes) {
    sortNodes(node.children);
  }
}

function ensureDirectory(
  directories: Map<string, ExplorerNode>,
  root: ExplorerNode,
  path: string,
): ExplorerNode {
  if (!path) {
    return root;
  }
  const existing = directories.get(path);
  if (existing) {
    return existing;
  }
  const parentPath = parentOf(path);
  const parent = ensureDirectory(directories, root, parentPath);
  const node: ExplorerNode = {
    name: basename(path),
    path,
    kind: "dir",
    category: "folder",
    size: null,
    previewable: false,
    children: [],
  };
  directories.set(path, node);
  parent.children.push(node);
  return node;
}

export function buildTree(entries: ProjectEntry[], isText: TextPredicate): ExplorerNode[] {
  const root: ExplorerNode = {
    name: "",
    path: "",
    kind: "dir",
    category: "folder",
    size: null,
    previewable: false,
    children: [],
  };
  const directories = new Map<string, ExplorerNode>([["", root]]);
  const files = new Set<string>();

  for (const entry of entries) {
    const path = normalizePath(entry.path);
    if (!path) {
      continue;
    }
    const parent = ensureDirectory(directories, root, parentOf(path));
    if (entry.kind === "dir") {
      ensureDirectory(directories, root, path);
      continue;
    }
    if (files.has(path)) {
      continue;
    }
    files.add(path);
    const previewable = isText(path);
    parent.children.push({
      name: basename(path),
      path,
      kind: "file",
      category: categorize(path, "file", previewable),
      size: entry.size,
      previewable,
      children: [],
    });
  }

  sortNodes(root.children);
  return root.children;
}

export function availableDirectories(nodes: ExplorerNode[]): Set<string> {
  const paths = new Set<string>();
  const visit = (node: ExplorerNode) => {
    if (node.kind === "dir") {
      paths.add(node.path);
    }
    node.children.forEach(visit);
  };
  nodes.forEach(visit);
  return paths;
}

export function treePaths(nodes: ExplorerNode[]): Set<string> {
  const paths = new Set<string>();
  const visit = (node: ExplorerNode) => {
    paths.add(node.path);
    node.children.forEach(visit);
  };
  nodes.forEach(visit);
  return paths;
}

export function ancestorPaths(path: string): string[] {
  const normalized = normalizePath(path);
  const parts = normalized.split("/");
  const ancestors: string[] = [];
  for (let index = 1; index < parts.length; index += 1) {
    ancestors.push(parts.slice(0, index).join("/"));
  }
  return ancestors;
}

export function retainExpanded(
  expanded: Set<string>,
  nodes: ExplorerNode[],
): Set<string> {
  const available = availableDirectories(nodes);
  return new Set([...expanded].filter((path) => available.has(path)));
}

export function visibleRows(
  nodes: ExplorerNode[],
  expanded: Set<string>,
  forceExpand = false,
): ExplorerRow[] {
  const rows: ExplorerRow[] = [];
  const visit = (node: ExplorerNode, depth: number) => {
    const isDirectory = node.kind === "dir";
    const isExpanded = isDirectory && (forceExpand || expanded.has(node.path));
    rows.push({
      key: node.path,
      name: node.name,
      path: node.path,
      parentPath: parentOf(node.path) || null,
      kind: node.kind,
      category: node.category,
      depth,
      expanded: isExpanded,
      childCount: node.children.length,
      previewable: node.previewable,
      selectable: true,
    });
    if (!isDirectory || !isExpanded) {
      return;
    }
    if (node.children.length === 0) {
      rows.push({
        key: `${node.path}${EMPTY_KEY}`,
        name: "空目录",
        path: node.path,
        parentPath: node.path,
        kind: "empty",
        category: "folder",
        depth: depth + 1,
        expanded: false,
        childCount: 0,
        previewable: false,
        selectable: false,
      });
      return;
    }
    node.children.forEach((child) => visit(child, depth + 1));
  };
  nodes.forEach((node) => visit(node, 0));
  return rows;
}

export function searchTree(nodes: ExplorerNode[], query: string): ExplorerSearch {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return { tree: nodes, matches: 0 };
  }
  let matches = 0;
  const visit = (node: ExplorerNode): ExplorerNode | null => {
    const selfMatch =
      node.name.toLowerCase().includes(needle) ||
      node.path.toLowerCase().includes(needle);
    if (node.kind === "file") {
      if (!selfMatch) {
        return null;
      }
      matches += 1;
      return node;
    }
    if (selfMatch) {
      matches += 1;
      return node;
    }
    const children = node.children
      .map(visit)
      .filter((child): child is ExplorerNode => child !== null);
    if (children.length === 0) {
      return null;
    }
    return { ...node, children };
  };
  const tree = nodes
    .map(visit)
    .filter((node): node is ExplorerNode => node !== null);
  return { tree, matches };
}

export function firstSelectableIndex(rows: ExplorerRow[]): number {
  return rows.findIndex((row) => row.selectable);
}

export function lastSelectableIndex(rows: ExplorerRow[]): number {
  for (let index = rows.length - 1; index >= 0; index -= 1) {
    if (rows[index].selectable) {
      return index;
    }
  }
  return -1;
}

export function stepSelectableIndex(
  rows: ExplorerRow[],
  from: number,
  delta: number,
): number {
  const indexes = rows
    .map((row, index) => (row.selectable ? index : -1))
    .filter((index) => index >= 0);
  if (indexes.length === 0) {
    return -1;
  }
  const position = indexes.indexOf(from);
  if (position === -1) {
    return delta > 0 ? indexes[0] : indexes[indexes.length - 1];
  }
  const next = Math.min(indexes.length - 1, Math.max(0, position + delta));
  return indexes[next];
}

export function parentIndex(rows: ExplorerRow[], from: number): number {
  const row = rows[from];
  if (!row || row.depth === 0) {
    return -1;
  }
  for (let index = from - 1; index >= 0; index -= 1) {
    if (rows[index].depth === row.depth - 1 && rows[index].selectable) {
      return index;
    }
  }
  return -1;
}

export function firstChildIndex(rows: ExplorerRow[], from: number): number {
  const row = rows[from];
  const next = rows[from + 1];
  if (!row || !next) {
    return -1;
  }
  if (next.depth === row.depth + 1 && next.selectable) {
    return from + 1;
  }
  return -1;
}
