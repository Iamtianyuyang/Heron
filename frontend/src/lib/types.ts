export type BridgeMode = "tauri" | "preview" | "unavailable";

export interface ProjectInfo {
  name: string;
  description: string | null;
  root: string;
  branch: string | null;
  revision: string | null;
  dirty: boolean;
  missingDirs: string[];
}

export interface ProjectEntry {
  path: string;
  kind: "dir" | "file";
  size: number | null;
}

export interface ProjectTree {
  entries: ProjectEntry[];
  truncated: boolean;
}

export interface ProjectFile {
  path: string;
  content: string;
}

export interface Settings {
  python: string | null;
  agentProgram: string | null;
  agentArgs: string[];
  dataDir: string;
  pluginsRoot: string;
  version: string;
}

export interface AgentEvent {
  kind: string;
  value: string;
}

export interface AgentChange {
  path: string;
  oldText: string | null;
  newText: string;
}

export interface AgentResult {
  text: string;
  stopReason: string | null;
  notices: string[];
  changes: AgentChange[];
}

export interface PermissionOption {
  optionId: string;
  name: string;
  kind: string;
}

export interface PermissionRequest {
  id: string;
  title: string;
  options: PermissionOption[];
}

export interface Bridge {
  mode: BridgeMode;
  canOpenExample: boolean;
  openProject(): Promise<ProjectInfo | null>;
  openExampleProject(): Promise<ProjectInfo>;
  getOpenProject(): Promise<ProjectInfo | null>;
  closeProject(): Promise<void>;
  getProjectTree(): Promise<ProjectTree>;
  readProjectFile(path: string): Promise<ProjectFile>;
  getSettings(): Promise<Settings>;
  updateSettings(input: {
    python: string;
    agentProgram: string;
    agentArgs: string[];
  }): Promise<Settings>;
  runProjectAgent(
    prompt: string,
    onEvent: (event: AgentEvent) => void,
  ): Promise<AgentResult>;
  cancelAgent(): Promise<void>;
  respondPermission(id: string, optionId: string): Promise<void>;
}
