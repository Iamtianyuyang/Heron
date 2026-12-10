export interface ProjectInfo {
  name: string;
  description: string | null;
  root: string;
  branch: string | null;
  revision: string | null;
  dirty: boolean;
  missingDirs: string[];
  codeRoots: string[];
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

export interface ProjectBinaryFile {
  path: string;
  base64: string;
}

export interface CodeSelection {
  path: string;
  startLine: number;
  endLine: number;
  /** 1-based inclusive column of the first selected character. */
  startColumn?: number;
  /** 1-based exclusive end column; 1 means the range ends at the line start. */
  endColumn?: number;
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
  defaultReasoning: string | null;
  reasoningLevels: AgentReasoningValue[];
}

export type AgentCapabilityState =
  | "static"
  | "discovered"
  | "session_events"
  | "runtime_managed"
  | "not_integrated"
  | "unsupported"
  | "discovery_failed";

export interface AgentReasoningValue {
  id: string;
  name: string;
}

export interface AgentCapability {
  state: AgentCapabilityState;
  detail: string;
}

export interface AgentReasoningCapability {
  state: AgentCapabilityState;
  source: "model_catalog" | "acp_session" | "static" | "none";
  modelDependent: boolean;
  optionId: string | null;
  values: AgentReasoningValue[];
  default: string | null;
  detail: string;
}

export interface AgentRuntimeCapabilities {
  runtime: string;
  name: string;
  flags: string[];
  model: AgentCapability;
  reasoning: AgentReasoningCapability;
  tools: AgentCapability;
  plugins: AgentCapability;
  mcp: AgentCapability;
}

export interface AgentConfigOption {
  id: string;
  name: string;
  description: string | null;
  category: string | null;
  kind: "select" | "boolean" | "unknown";
  current: string | null;
  values: AgentReasoningValue[];
}

export interface AgentCatalog {
  models: AgentModel[];
  configOptions: AgentConfigOption[];
  discoveryError: string | null;
}

export interface AgentConfigSelection {
  optionId: string;
  value: string;
}

export interface AgentRuntimeSettings {
  runtime: string;
  program: string | null;
  args: string[];
  model: string | null;
  reasoning: string | null;
  config: AgentConfigSelection[];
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
  created?: boolean;
  toolCallId?: string;
}

export interface AppliedAgentChange {
  path: string;
  created: boolean;
}

export interface AgentResult {
  text: string;
  stopReason: string | null;
  notices: string[];
  changes: AgentChange[];
}

export interface TheoryQuoteAnchor {
  text: string;
  prefix: string;
  suffix: string;
  ordinal: number;
  hash: string;
}

export interface TheoryRange {
  path: string;
  heading: string[];
  start: TheoryQuoteAnchor;
  end: TheoryQuoteAnchor;
}

export interface ProjectSearchHit {
  path: string;
  line: number;
  text: string;
}

export interface TheoryAnchor {
  path: string;
  heading: string[];
  quote: TheoryQuoteAnchor;
}

export interface CodeAnchor {
  path: string;
  symbol: string | null;
  language: string | null;
  start: number;
  end: number;
  /** Selection columns; absent on anchors written before columns were stored. */
  startColumn?: number | null;
  endColumn?: number | null;
  snippet: string;
  hash: string;
}

export type RegionKind =
  | "assumption"
  | "definition"
  | "derivation"
  | "objective"
  | "algorithm"
  | "experiment"
  | "caveat"
  | "other";

export type LinkRole =
  | "implements"
  | "assumes"
  | "validates"
  | "caveat"
  | "reference";

export type LinkSource = "user" | "agent" | "import";
export type LinkReview = "draft" | "confirmed";

export interface TheoryRegion {
  id: string;
  parentId: string | null;
  theory: TheoryRange;
  kind: RegionKind;
  label: string;
  summary: string;
  source: LinkSource;
  review: LinkReview;
  muted: boolean;
  color: number | null;
  createdAt: string;
  updatedAt: string;
}

export interface TheoryLink {
  id: string;
  regionId: string | null;
  role: LinkRole;
  theory: TheoryAnchor;
  code: CodeAnchor;
  note: string;
  source: LinkSource;
  review: LinkReview;
  muted: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface TheoryEvidence {
  id: string;
  linkId: string | null;
  regionId: string | null;
  path: string;
  note: string;
  createdAt: string;
}

export interface TheoryLinksFile {
  schema: number;
  regions: TheoryRegion[];
  links: TheoryLink[];
  evidence?: TheoryEvidence[];
}

export interface TheoryLinksView {
  path: string;
  exists: boolean;
  hash: string;
  file: TheoryLinksFile;
  warnings: string[];
  skippedRecords?: number;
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

export interface CloseStateInfo {
  pending: boolean;
  phase: "confirm" | "canceling" | null;
  message: string | null;
}

export interface Bridge {
  mode: "tauri" | "unavailable";
  openProject(): Promise<ProjectInfo | null>;
  openProjectAt(root: string): Promise<ProjectInfo>;
  createProject(name: string): Promise<ProjectInfo | null>;
  createProjectAt(parent: string, name: string): Promise<ProjectInfo>;
  importProject(): Promise<ProjectInfo | null>;
  importProjectAt(root: string): Promise<ProjectInfo>;
  copyText?(text: string): Promise<void>;
  applyAgentChange?(
    projectRoot: string,
    path: string,
    oldText: string | null,
    newText: string,
  ): Promise<AppliedAgentChange>;
  exportAlignment?(defaultName: string, contents: string): Promise<string | null>;
  openExternalUrl?(url: string): Promise<void>;
  searchProject?(query: string, limit?: number): Promise<ProjectSearchHit[]>;
  listRecentProjects(): Promise<RecentProject[]>;
  getOpenProject(): Promise<ProjectInfo | null>;
  closeProject(): Promise<void>;
  getProjectTree(): Promise<ProjectTree>;
  readProjectFile(path: string): Promise<ProjectFile>;
  readProjectBinaryFile?(path: string): Promise<ProjectBinaryFile>;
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
  listRuntimeCapabilities(): Promise<AgentRuntimeCapabilities[]>;
  listAgentCatalog(
    runtime: string,
    program: string,
    args: string[],
    model: string | null,
  ): Promise<AgentCatalog>;
  getAgentSettings(runtime: string): Promise<AgentRuntimeSettings>;
  updateAgentSettings(
    runtime: string,
    settings: AgentRuntimeSettings,
  ): Promise<AgentRuntimeSettings>;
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
  getCloseState(): Promise<CloseStateInfo>;
  confirmClose(): Promise<CloseStateInfo>;
  cancelClose(): Promise<void>;
  onCloseRequested(handler: (state: CloseStateInfo) => void): Promise<() => void>;
  onCloseCancelled(handler: () => void): Promise<() => void>;
  onCloseFailed(handler: (message: string) => void): Promise<() => void>;
  resetAgentSession?(): Promise<boolean>;
  memoryStatus?(): Promise<MemoryStatus>;
  memoryStart?(): Promise<MemoryStatus>;
  memoryStop?(): Promise<MemoryStatus>;
  memoryInstallPi?(): Promise<string>;
  memoryRecent?(limit?: number): Promise<MemoryObservation[]>;
  memorySearch?(query: string, limit?: number): Promise<MemoryObservation[]>;
  loadTheoryLinks?(): Promise<TheoryLinksView>;
  saveTheoryLinks?(
    file: TheoryLinksFile,
    expectedHash: string | null,
    projectRoot: string,
  ): Promise<TheoryLinksView>;
}
