import { useMemo, useState } from "react";
import { fileBadge, formatBytes, isTextPath } from "../lib/files";
import type { ProjectEntry, ProjectInfo, ProjectTree } from "../lib/types";
import {
  ChevronIcon,
  FolderIcon,
  RefreshIcon,
  SearchIcon,
} from "./Icons";

interface ExplorerProps {
  project: ProjectInfo;
  tree: ProjectTree | null;
  loading: boolean;
  selectedPath: string | null;
  expanded: Set<string>;
  onToggleDir: (path: string) => void;
  onSelectFile: (path: string) => void;
  onRefresh: () => void;
}

interface TreeNode {
  name: string;
  path: string;
  kind: "dir" | "file";
  size: number | null;
  children: TreeNode[];
}

function buildTree(entries: ProjectEntry[]): TreeNode[] {
  const root: TreeNode = {
    name: "",
    path: "",
    kind: "dir",
    size: null,
    children: [],
  };
  const folders = new Map<string, TreeNode>([["", root]]);
  for (const entry of entries) {
    const segments = entry.path.split("/");
    const name = segments.pop();
    if (!name) {
      continue;
    }
    const parentPath = segments.join("/");
    const parent = folders.get(parentPath) ?? root;
    const node: TreeNode = {
      name,
      path: entry.path,
      kind: entry.kind,
      size: entry.size,
      children: [],
    };
    parent.children.push(node);
    if (entry.kind === "dir") {
      folders.set(entry.path, node);
    }
  }
  const sort = (nodes: TreeNode[]) => {
    nodes.sort((left, right) => {
      if (left.kind !== right.kind) {
        return left.kind === "dir" ? -1 : 1;
      }
      return left.name.localeCompare(right.name);
    });
    nodes.forEach((node) => sort(node.children));
  };
  sort(root.children);
  return root.children;
}

function filterTree(nodes: TreeNode[], query: string): TreeNode[] {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return nodes;
  }
  const result: TreeNode[] = [];
  for (const node of nodes) {
    if (node.kind === "file") {
      if (node.path.toLowerCase().includes(needle)) {
        result.push(node);
      }
      continue;
    }
    const children = filterTree(node.children, query);
    if (children.length > 0) {
      result.push({ ...node, children });
    } else if (node.name.toLowerCase().includes(needle)) {
      result.push(node);
    }
  }
  return result;
}

interface TreeRowsProps {
  nodes: TreeNode[];
  depth: number;
  expanded: Set<string>;
  forceOpen: boolean;
  selectedPath: string | null;
  onToggleDir: (path: string) => void;
  onSelectFile: (path: string) => void;
}

function TreeRows({
  nodes,
  depth,
  expanded,
  forceOpen,
  selectedPath,
  onToggleDir,
  onSelectFile,
}: TreeRowsProps) {
  return (
    <ul className="tree-list" role={depth === 0 ? "tree" : "group"}>
      {nodes.map((node) => {
        const open = forceOpen || expanded.has(node.path);
        const selected = node.path === selectedPath;
        if (node.kind === "dir") {
          return (
            <li
              key={node.path}
              role="treeitem"
              aria-expanded={open}
              className="tree-item"
            >
              <button
                className="tree-row is-folder"
                type="button"
                onClick={() => onToggleDir(node.path)}
                style={{ paddingLeft: 8 + depth * 14 }}
                title={node.path}
              >
                <ChevronIcon size={12} open={open} />
                <FolderIcon size={15} />
                <span className="tree-name">{node.name}</span>
              </button>
              {open ? (
                <TreeRows
                  nodes={node.children}
                  depth={depth + 1}
                  expanded={expanded}
                  forceOpen={forceOpen}
                  selectedPath={selectedPath}
                  onToggleDir={onToggleDir}
                  onSelectFile={onSelectFile}
                />
              ) : null}
            </li>
          );
        }
        const text = isTextPath(node.path);
        return (
          <li
            key={node.path}
            role="treeitem"
            aria-selected={selected}
            className="tree-item"
          >
            <button
              className={`tree-row is-file${selected ? " is-selected" : ""}`}
              type="button"
              onClick={() => onSelectFile(node.path)}
              style={{ paddingLeft: 22 + depth * 14 }}
              title={`${node.path}${text ? "" : " · 暂不支持文本预览"}${node.size !== null ? ` · ${formatBytes(node.size)}` : ""}`}
            >
              <span className={`file-badge${text ? "" : " is-binary"}`}>
                {fileBadge(node.path)}
              </span>
              <span className="tree-name">{node.name}</span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}

export function Explorer({
  project,
  tree,
  loading,
  selectedPath,
  expanded,
  onToggleDir,
  onSelectFile,
  onRefresh,
}: ExplorerProps) {
  const [filter, setFilter] = useState("");
  const nodes = useMemo(() => buildTree(tree?.entries ?? []), [tree]);
  const visible = useMemo(() => filterTree(nodes, filter), [nodes, filter]);
  const fileCount = tree?.entries.filter((entry) => entry.kind === "file").length ?? 0;

  return (
    <aside className="explorer" aria-label="项目文件">
      <div className="panel-header explorer-header">
        <span className="panel-title">项目文件</span>
        <span className="panel-count">{loading ? "…" : fileCount}</span>
        <button
          className="icon-button is-small"
          type="button"
          onClick={onRefresh}
          title="重新读取项目文件"
          aria-label="重新读取项目文件"
        >
          <RefreshIcon size={15} />
        </button>
      </div>
      <div className="explorer-project" title={project.root}>
        <span className="project-dot" aria-hidden="true" />
        <span className="explorer-project-name">{project.name}</span>
      </div>
      <label className="filter-field">
        <SearchIcon size={14} />
        <input
          type="search"
          value={filter}
          onChange={(event) => setFilter(event.target.value)}
          placeholder="筛选文件…"
          aria-label="筛选项目文件"
          spellCheck={false}
        />
      </label>
      <div className="tree-scroll">
        {loading && !tree ? (
          <p className="panel-loading">正在读取项目文件…</p>
        ) : visible.length === 0 ? (
          <p className="panel-loading">
            {filter ? "没有匹配的文件。" : "项目中没有可显示的文件。"}
          </p>
        ) : (
          <TreeRows
            nodes={visible}
            depth={0}
            expanded={expanded}
            forceOpen={filter.trim().length > 0}
            selectedPath={selectedPath}
            onToggleDir={onToggleDir}
            onSelectFile={onSelectFile}
          />
        )}
      </div>
      {tree?.truncated ? (
        <p className="explorer-note">仅显示前 4000 项。</p>
      ) : null}
      {project.missingDirs.length > 0 ? (
        <p className="explorer-note" title="Heron 项目的固定顶层目录">
          缺少目录：{project.missingDirs.join("、")}
        </p>
      ) : null}
      <div className="explorer-footer" title={project.root}>
        {project.root}
      </div>
    </aside>
  );
}
