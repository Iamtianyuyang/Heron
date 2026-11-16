import logo from "../../../assets/brand/icons/logo-128.png";
import type { BridgeMode, ProjectInfo } from "../lib/types";
import { CloseIcon, GitBranchIcon, SettingsIcon } from "./Icons";

interface AppBarProps {
  project: ProjectInfo | null;
  mode: BridgeMode;
  busy: boolean;
  onOpenProject: () => void;
  onCloseProject: () => void;
  onOpenSettings: () => void;
}

function GitState({ project }: { project: ProjectInfo }) {
  if (!project.branch && !project.revision) {
    return (
      <span
        className="git-state is-empty"
        title="project.yaml 所在文件夹不是独立的 Git 仓库"
      >
        <GitBranchIcon size={13} />
        未初始化项目仓库
      </span>
    );
  }
  return (
    <span
      className="git-state"
      title={project.dirty ? "有未提交的修改" : "工作树干净"}
    >
      <GitBranchIcon size={13} />
      {project.branch ?? "detached"}
      {project.revision ? <span className="git-rev">{project.revision}</span> : null}
      {project.dirty ? <span className="dirty-dot" aria-label="有未提交修改" /> : null}
    </span>
  );
}

export function AppBar({
  project,
  mode,
  busy,
  onOpenProject,
  onCloseProject,
  onOpenSettings,
}: AppBarProps) {
  return (
    <header className="app-bar">
      <div className="brand-lockup">
        <img className="brand-logo" src={logo} alt="" />
        <span className="brand-name">Heron</span>
      </div>
      <span className="app-bar-divider" aria-hidden="true" />
      {project ? (
        <div className="project-identity">
          <span className="project-name" title={project.root}>
            {project.name}
          </span>
          <GitState project={project} />
        </div>
      ) : (
        <span className="project-name is-empty">未打开项目</span>
      )}
      <div className="app-bar-spacer" />
      {mode !== "tauri" ? (
        <span className="mode-badge" title="这不是桌面运行环境">
          {mode === "preview" ? "浏览器预览" : "仅桌面应用"}
        </span>
      ) : null}
      <button
        className="quiet-button"
        type="button"
        onClick={onOpenProject}
        disabled={busy}
      >
        打开项目
      </button>
      {project ? (
        <button
          className="icon-button"
          type="button"
          onClick={onCloseProject}
          title="关闭项目视图"
          aria-label="关闭项目视图"
        >
          <CloseIcon size={17} />
        </button>
      ) : null}
      <button
        className="icon-button"
        type="button"
        onClick={onOpenSettings}
        title="设置"
        aria-label="设置"
      >
        <SettingsIcon size={18} />
      </button>
    </header>
  );
}
