import { languageLabel } from "../lib/files";
import type { ProjectInfo } from "../lib/types";
import { GitBranchIcon } from "./Icons";

interface StatusBarProps {
  project: ProjectInfo;
  activePath: string | null;
  activeLine: number;
  mode: "tauri" | "preview" | "unavailable";
}

export function StatusBar({
  project,
  activePath,
  activeLine,
  mode,
}: StatusBarProps) {
  const git = project.branch
    ? `${project.branch}${project.revision ? ` · ${project.revision}` : ""}`
    : project.revision
      ? `detached · ${project.revision}`
      : "未初始化项目仓库";
  return (
    <footer className="status-bar">
      <span className="status-git" title={project.dirty ? "有未提交修改" : "工作树干净"}>
        <GitBranchIcon size={13} />
        {git}
        {project.dirty ? <span className="dirty-dot" aria-label="有未提交修改" /> : null}
      </span>
      <span className="status-note">只读 · 项目文件编辑尚未接入</span>
      <span className="status-spacer" />
      {activePath ? (
        <>
          <span>{languageLabel(activePath)}</span>
          <span>UTF-8</span>
          <span>行 {activeLine}</span>
        </>
      ) : null}
      <span>{mode === "tauri" ? "本地项目" : "浏览器预览"}</span>
    </footer>
  );
}
