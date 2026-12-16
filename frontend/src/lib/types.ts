import type { CodeSymbolKind } from "./codeSymbols";

export interface CodeMemoryStatus {
  available: boolean;
  binary: string | null;
  version: string | null;
  indexed: boolean;
  indexing: boolean;
  project: string | null;
  error: string | null;
}

export interface CodeMemoryOutlineSymbol {
  name: string;
  kind: CodeSymbolKind;
  line: number;
  endLine: number;
  depth: number;
  parent: string | null;
}

export interface CodeMemoryOutline {
  symbols: CodeMemoryOutlineSymbol[];
  truncated: boolean;
}

export interface CodeLocation {
  path: string;
  startLine: number;
  endLine: number;
  symbol: string;
  kind: string;
  reason: string;
  score: number;
}

export interface WorktreePreview {
  id: number;
  root: string;
  head: string;
  branch: string | null;
  changed: boolean;
  untracked: boolean;
  recent: [string, string][];
}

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

export interface LibraryIndex {
  id:string;
  content:string;
  path:string;
  version:string;
}
export interface OriginalPaper {id:string;name:string;path:string;digest:string}
export interface ProjectSnapshot extends Pick<ProjectInfo,"branch"|"revision"|"dirty"> {
  id:string;
  files: Record<string,string>;
  bytes:number;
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

export interface ProjectDirectory {
  path: string;
  entries: ProjectEntry[];
  offset: number;
  total: number;
  hasMore: boolean;
  truncated: boolean;
}

export interface ProjectPathSearch {
  entries: ProjectEntry[];
  scanned: number;
  truncated: boolean;
}

export interface SourceFolder {
  id: string;
  name: string;
  path: string;
  available: boolean;
}

export interface SourceListing {
  entries: { name: string; directory: boolean }[];
  truncated: boolean;
}

export interface SourceText {
  version: string;
  content: string | null;
}

export interface ProjectFile {
  path: string;
  content: string;
  referenceVersion?: string;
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

/** A PDF rectangle lives in document space, independent of zoom and window size. */
export interface PageArea {
  page: number;
  left: number;
  top: number;
  right: number;
  bottom: number;
  digest: string;
}

export interface TheoryRange {
  area?: PageArea;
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

export interface ImportedCall {module:string;member:string;local:string}
export interface ReviewPart {
  references?: ImportedCall[];
  path?:string;
  member?:string;
  name: string;
  level: number;
  start: number;
  end: number;
  fingerprint: string;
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

export interface CodeBlock {
  id: string;
  color: number;
  code: CodeAnchor;
}

export interface TheoryLinksFile {
  codeBlocks?: CodeBlock[];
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
  error?: string | null;
}

export interface Bridge {
  mode: "tauri" | "unavailable";
  windowControls?: {
    minimize(): Promise<void>;
    toggleMaximize(): Promise<void>;
    isMaximized(): Promise<boolean>;
    close(): Promise<void>;
    onResized(handler: () => void): Promise<() => void>;
  };
  openProject(): Promise<ProjectInfo | null>;
  openProjectAt(root: string): Promise<ProjectInfo>;
  openExampleProject(): Promise<ProjectInfo>;
  lookupResearch?(query: string, offset: number): Promise<string>;
  zoteroRead?(payload:string):Promise<string>;
  zoteroChange?(payload:string):Promise<string|null>;
  selectZoteroPdf?(group:string,server:string,key:string,parent:string):Promise<OriginalPaper|null>;
  openZoteroItem?(group:string,key:string,pdf:boolean):Promise<void>;
  importSourceCommit?(root:string, repository:string, commit:string):Promise<[string,number,number,[string,string][]?]>;
  captureProjectSnapshot?(root:string,preview:boolean):Promise<ProjectSnapshot>;
  selectKnowledgeLibrary?(action:"local"|"create"|"open",name:string):Promise<LibraryIndex|null>;
  selectEmbeddingKey?(expected:string,session:string):Promise<boolean>;
  forgetEmbeddingKey?(session:string):Promise<void>;
  externalEmbeddings?(expected:string,session:string,input:string[]):Promise<string>;
  exchangeMcpChannel?(expected:string,address:string,reply:string|null):Promise<string>;
  readKnowledgeLibrary?(id:string):Promise<LibraryIndex>;
  writeKnowledgeLibrary?(id:string,expected:string,content:string):Promise<boolean>;
  putKnowledgePdf?(id:string,digest:string,content:string):Promise<void>;
  readKnowledgePdf?(id:string,digest:string):Promise<string>;
  selectOriginalPdf?(expected:string|null):Promise<OriginalPaper|null>;
  readOriginalPdf?(id:string,digest:string):Promise<string>;
  listSourceFolders?(project: string): Promise<SourceFolder[]>;
  chooseSourceFolder?(project: string): Promise<SourceFolder | null>;
  forgetSourceFolder?(project: string, id: string): Promise<void>;
  browseSourceFolder?(project: string, id: string, path: string): Promise<SourceListing>;
  readSourceReference?(project: string, id: string, path: string, known: string | null): Promise<SourceText>;
  forkProjectSnapshot?(root:string,id:string,name:string,local:boolean):Promise<string|null>;
  readArchiveRecords?(root:string):Promise<{records:string;changed:boolean;checksum:string}|null>;
  exportProjectArchive?(root:string,id:string,name:string,local:boolean,previous:string|null,records:string):Promise<string|null>;
  readSnapshotText?(root:string,id:string,path:string):Promise<string>;
  pickResearchEvidence?():Promise<string|null>;
  researchCopy?(root:string|null,name:string,importSource:boolean,snapshot:[string,string]|null):Promise<string|null>;
  createPaperProject?(title:string, digest:string): Promise<ProjectInfo>;
  attachLibraryPdf?(projectRoot: string, digest: string, content: string): Promise<string>;
  attachWritingImage?(projectRoot: string, digest: string, content: string): Promise<string>;
  createProject(name: string): Promise<ProjectInfo | null>;
  importProject(): Promise<ProjectInfo | null>;
  previewCheckout?(): Promise<WorktreePreview | null>;
  createCheckout?(id: number, name: string, commit: string): Promise<ProjectInfo | null>;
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
  /** Native builds list one directory at a time; test bridges may omit it. */
  getProjectDirectory?(
    path: string,
    offset?: number,
    limit?: number,
  ): Promise<ProjectDirectory>;
  /** Searches previewable paths on disk without loading the whole tree. */
  searchProjectPaths?(
    query: string,
    directory?: string | null,
    limit?: number,
  ): Promise<ProjectPathSearch>;
  readProjectFile(path: string): Promise<ProjectFile>;
  inspectImplementation?(extension: string, source: string, start: number, end: number, depth: number): Promise<ReviewPart[]>;
  inspectMember?(extension:string,source:string,member:string,depth:number):Promise<ReviewPart[]>;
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
    fresh?: boolean,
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
  codeMemoryPrepare?(): Promise<CodeMemoryStatus>;
  codeMemoryRefresh?(): Promise<CodeMemoryStatus>;
  codeMemoryOutline?(path: string): Promise<CodeMemoryOutline>;
  codeMemoryLocate?(query: string, limit?: number): Promise<CodeLocation[]>;
  loadTheoryLinks?(): Promise<TheoryLinksView>;
  saveTheoryLinks?(
    file: TheoryLinksFile,
    expectedHash: string | null,
    projectRoot: string,
  ): Promise<TheoryLinksView>;
}
