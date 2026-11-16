import type { ReactNode } from "react";
import { AgentIcon, BookIcon, FolderIcon, SettingsIcon } from "./Icons";

interface ActivityRailProps {
  explorerOpen: boolean;
  theoryOpen: boolean;
  agentOpen: boolean;
  onToggleExplorer: () => void;
  onToggleTheory: () => void;
  onToggleAgent: () => void;
  onOpenSettings: () => void;
}

interface RailButtonProps {
  label: string;
  active?: boolean;
  onClick: () => void;
  children: ReactNode;
}

function RailButton({ label, active = false, onClick, children }: RailButtonProps) {
  return (
    <button
      className={`rail-button${active ? " is-active" : ""}`}
      type="button"
      onClick={onClick}
      aria-label={label}
      aria-pressed={active}
      title={label}
    >
      {children}
    </button>
  );
}

export function ActivityRail({
  explorerOpen,
  theoryOpen,
  agentOpen,
  onToggleExplorer,
  onToggleTheory,
  onToggleAgent,
  onOpenSettings,
}: ActivityRailProps) {
  return (
    <nav className="activity-rail" aria-label="工作区面板">
      <RailButton
        label="项目文件"
        active={explorerOpen}
        onClick={onToggleExplorer}
      >
        <FolderIcon />
      </RailButton>
      <RailButton label="理论" active={theoryOpen} onClick={onToggleTheory}>
        <BookIcon />
      </RailButton>
      <RailButton label="Agent" active={agentOpen} onClick={onToggleAgent}>
        <AgentIcon />
      </RailButton>
      <span className="rail-spacer" />
      <RailButton label="设置" onClick={onOpenSettings}>
        <SettingsIcon />
      </RailButton>
    </nav>
  );
}
