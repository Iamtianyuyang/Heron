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

export interface CodeSelection {
  path: string;
  startLine: number;
  endLine: number;
  text: string;
}

export interface RecentProject {
  root: string;
  name: string;
  available: boolean;
}

export interface AppSettings {
  python: string | null;
  agentProgram: string | null;
  agentRuntime: string;
  agentArgs: string[];
  agentModel: string | null;
  agentPermission: string;
  dataDir: string;
  pluginsRoot: string;
  version: string;
}

export interface LocalAgent {
  id: string;
  name: string;
  command: string;
  path: string;
}

export interface AgentModel {
  id: string;
  name: string;
  current: boolean;
}

export interface AgentProbe {
  ok: boolean;
  text: string;
  error: string | null;
}

export interface AgentEvent {
  kind: string;
  value: string;
}

export interface AgentChange {
  path: string;
  oldText: string | null;
  newText: string;
  applied?: boolean;
  toolCallId?: string;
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

export interface MemoryStatus {
  binary: string | null;
  version: string | null;
  daemon: boolean;
  port: number | null;
  piPackage: string | null;
  piSettings: string | null;
  project: string | null;
  error: string | null;
}

export interface MemoryObservation {
  id: number;
  type: string;
  title: string;
  content: string;
  project: string;
  scope: string;
  createdAt: string;
}

export interface Bridge {
  mode: "tauri" | "unavailable";
  openProject(): Promise<ProjectInfo | null>;
  openProjectAt(root: string): Promise<ProjectInfo>;
  listRecentProjects(): Promise<RecentProject[]>;
  getOpenProject(): Promise<ProjectInfo | null>;
  closeProject(): Promise<void>;
  getProjectTree(): Promise<ProjectTree>;
  readProjectFile(path: string): Promise<ProjectFile>;
  getSettings(): Promise<AppSettings>;
  updateSettings(input: {
    python: string;
    agentProgram: string;
    agentArgs: string[];
    agentModel: string;
  }): Promise<AppSettings>;
  updateAgentRuntime(runtime: string): Promise<AppSettings>;
  updateAgentPermission(permission: string): Promise<AppSettings>;
  listLocalAgents(scan?: boolean): Promise<LocalAgent[]>;
  listAgentModels(
    runtime: string,
    program: string,
    args: string[],
  ): Promise<AgentModel[]>;
  probeAgent(
    runtime: string,
    program: string,
    args: string[],
    model: string,
  ): Promise<AgentProbe>;
  runProjectAgent(
    prompt: string,
    onEvent: (event: AgentEvent) => void,
  ): Promise<AgentResult>;
  cancelAgent(): Promise<void>;
  respondPermission(id: string, optionId: string): Promise<void>;
  resetAgentSession?(): Promise<boolean>;
  memoryStatus?(): Promise<MemoryStatus>;
  memoryStart?(): Promise<MemoryStatus>;
  memoryStop?(): Promise<MemoryStatus>;
  memoryInstallPi?(): Promise<string>;
  memoryRecent?(limit?: number): Promise<MemoryObservation[]>;
  memorySearch?(query: string, limit?: number): Promise<MemoryObservation[]>;
}
