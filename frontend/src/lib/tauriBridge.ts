import { Channel } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isCodeSymbolKind } from "./codeSymbols";
import {
  commands,
  type AgentCatalogView_Serialize,
  type AgentCapabilityView,
  type AgentConfigSelectionView,
  type AgentEvent as AgentEventBinding,
  type AgentRuntimeSettingsView_Serialize,
  type AgentRuntimeView_Serialize,
  type CloseStateView_Serialize,
  type CodeAnchor_Serialize,
  type ProjectView_Serialize,
  type RecentProjectView,
  type SettingsView_Serialize,
} from "./bindings";
import type {
  AgentCatalog,
  AgentCapability,
  AgentCapabilityState,
  AgentConfigOption,
  AgentModel,
  AgentResult,
  AgentRuntimeCapabilities,
  AgentRuntimeSettings,
  AppSettings,
  Bridge,
  CloseStateInfo,
  CodeLocation,
  CodeMemoryOutline,
  CodeMemoryStatus,
  LocalAgent,
  MemoryObservation,
  MemoryStatus,
  ProjectEntry,
  TheoryLinksFile,
  TheoryLinksView,
  TheoryQuoteAnchor,
  ProjectInfo,
  ProjectTree,
  RecentProject,
} from "./types";

function toProject(view: ProjectView_Serialize): ProjectInfo {
  return {
    name: view.name,
    description: view.description,
    root: view.root,
    branch: view.branch,
    revision: view.revision,
    dirty: view.dirty,
    missingDirs: view.missing_dirs,
    codeRoots: view.code_roots,
  };
}

function toRecent(view: RecentProjectView): RecentProject {
  return {
    root: view.root,
    name: view.name,
    available: view.available,
  };
}

function toCapability(view: AgentCapabilityView): AgentCapability {
  return {
    state: view.state as AgentCapabilityState,
    detail: view.detail,
  };
}

function toCapabilities(view: AgentRuntimeView_Serialize): AgentRuntimeCapabilities {
  return {
    runtime: view.runtime,
    name: view.name,
    flags: view.flags,
    model: toCapability(view.model),
    reasoning: {
      state: view.reasoning.state as AgentRuntimeCapabilities["reasoning"]["state"],
      source: view.reasoning.source as AgentRuntimeCapabilities["reasoning"]["source"],
      modelDependent: view.reasoning.model_dependent,
      optionId: view.reasoning.option_id,
      values: view.reasoning.values,
      default: view.reasoning.default,
      detail: view.reasoning.detail,
    },
    tools: toCapability(view.tools),
    plugins: toCapability(view.plugins),
    mcp: toCapability(view.mcp),
  };
}

function toCatalog(view: AgentCatalogView_Serialize): AgentCatalog {
  return {
    models: view.models.map(
      (model): AgentModel => ({
        id: model.id,
        name: model.name,
        current: model.current,
        defaultReasoning: model.default_reasoning,
        reasoningLevels: model.reasoning_levels,
      }),
    ),
    configOptions: view.config_options.map(
      (option): AgentConfigOption => ({
        id: option.id,
        name: option.name,
        description: option.description,
        category: option.category,
        kind: option.kind as AgentConfigOption["kind"],
        current: option.current,
        values: option.values,
      }),
    ),
    discoveryError: view.discovery_error,
  };
}

function toRuntimeSettings(
  view: AgentRuntimeSettingsView_Serialize,
): AgentRuntimeSettings {
  return {
    runtime: view.runtime,
    program: view.program,
    args: view.args,
    model: view.model,
    reasoning: view.reasoning,
    config: view.config.map((selection) => ({
      optionId: selection.option_id,
      value: selection.value,
    })),
  };
}

function fromRuntimeSettings(
  settings: AgentRuntimeSettings,
): AgentConfigSelectionView[] {
  return settings.config.map((selection) => ({
    option_id: selection.optionId,
    value: selection.value,
  }));
}

export function toCloseState(view: CloseStateView_Serialize): CloseStateInfo {
  return {
    pending: view.pending,
    phase:
      view.phase === "confirm" || view.phase === "canceling"
        ? view.phase
        : null,
    message: view.message ?? null,
    error: view.error ?? null,
  };
}

function toSettings(view: SettingsView_Serialize): AppSettings {
  return {
    python: view.python,
    agentProgram: view.agent_program,
    agentRuntime: view.agent_runtime,
    agentArgs: view.agent_args,
    agentModel: view.agent_model,
    agentPermission: view.agent_permission,
    dataDir: view.data_dir,
    pluginsRoot: view.plugins_root,
    version: view.version,
  };
}

function toEntry(entry: { path: string; kind: string; size: number | null }): ProjectEntry {
  return {
    path: entry.path,
    kind: entry.kind === "dir" ? "dir" : "file",
    size: entry.size ?? null,
  };
}

function toTree(tree: { entries: ProjectEntry[]; truncated: boolean }): ProjectTree {
  return {
    entries: tree.entries.map(toEntry),
    truncated: tree.truncated,
  };
}

function memoryStatusView(
  view: Awaited<ReturnType<typeof commands.memoryStatus>>,
): MemoryStatus {
  return {
    binary: view.binary ?? null,
    version: view.version ?? null,
    daemon: view.daemon,
    port: view.port ?? null,
    piPackage: view.pi_package ?? null,
    piSettings: view.pi_settings ?? null,
    project: view.project ?? null,
    error: view.error ?? null,
  };
}

function codeMemoryStatusView(
  view: Awaited<ReturnType<typeof commands.codeMemoryPrepare>>,
): CodeMemoryStatus {
  return {
    available: view.available,
    binary: view.binary ?? null,
    version: view.version ?? null,
    indexed: view.indexed,
    indexing: view.indexing,
    project: view.project ?? null,
    error: view.error ?? null,
  };
}

function memoryObservationView(view: {
  id: number;
  type: string;
  title: string;
  content: string;
  project: string;
  scope: string;
  created_at: string;
}): MemoryObservation {
  return {
    id: view.id,
    type: view.type,
    title: view.title,
    content: view.content,
    project: view.project,
    scope: view.scope,
    createdAt: view.created_at,
  };
}

function theoryQuote(view: {
  text: string;
  prefix: string;
  suffix: string;
  ordinal: number;
  hash: string;
}): TheoryQuoteAnchor {
  return {
    text: view.text,
    prefix: view.prefix,
    suffix: view.suffix,
    ordinal: view.ordinal,
    hash: view.hash,
  };
}

function readCodeAnchor(value: CodeAnchor_Serialize) {
  const { start_column, end_column, ...anchor } = value;
  return { ...anchor, startColumn: start_column ?? null, endColumn: end_column ?? null };
}

function writeCodeAnchor(value: TheoryLinksFile["links"][number]["code"]) {
  const { startColumn, endColumn, ...anchor } = value;
  return { ...anchor, start_column: startColumn ?? undefined, end_column: endColumn ?? undefined };
}

export function theoryLinksView(
  view: Awaited<ReturnType<typeof commands.loadLinks>>,
): TheoryLinksView {
  return {
    path: view.path,
    exists: view.exists,
    hash: view.hash,
    warnings: view.warnings ?? [],
    skippedRecords: view.skipped_records ?? view.warnings?.length ?? 0,
    file: {
      schema: view.file.schema,
      ...(view.file.code_blocks?.length ? {
        codeBlocks: view.file.code_blocks.map(b => ({ id: b.id, color: b.color, code: readCodeAnchor(b.code) })),
      } : {}),
      regions: view.file.regions.map((region) => ({
        id: region.id,
        parentId: region.parent_id,
        theory: {
          path: region.theory.path,
          heading: region.theory.heading,
          ...(region.theory.area ? { area: region.theory.area } : {}),
          start: theoryQuote(region.theory.start),
          end: theoryQuote(region.theory.end),
        },
        kind: region.kind,
        label: region.label,
        summary: region.summary,
        source: region.source,
        review: region.review,
        muted: region.muted,
        color: region.color ?? null,
        createdAt: region.created_at,
        updatedAt: region.updated_at,
      })),
      links: view.file.links.map((link) => ({
        id: link.id,
        regionId: link.region_id,
        role: link.role,
        theory: {
          path: link.theory.path,
          heading: link.theory.heading,
          quote: theoryQuote(link.theory.quote),
        },
        code: readCodeAnchor(link.code),
        note: link.note,
        source: link.source,
        review: link.review,
        muted: link.muted,
        createdAt: link.created_at,
        updatedAt: link.updated_at,
      })),
      evidence: view.file.evidence.map((item) => ({
        id: item.id,
        linkId: item.link_id,
        regionId: item.region_id,
        path: item.path,
        note: item.note,
        createdAt: item.created_at,
      })),
    },
  };
}

export function theoryLinksBinding(
  file: TheoryLinksFile,
): Parameters<typeof commands.saveLinks>[1] {
  return {
    schema: file.schema,
    ...(file.codeBlocks?.length ? {
      code_blocks: file.codeBlocks.map(b => ({ id: b.id, color: b.color, code: writeCodeAnchor(b.code) })),
    } : {}),
    regions: file.regions.map((region) => ({
      id: region.id,
      parent_id: region.parentId,
      theory: {
        path: region.theory.path,
        heading: region.theory.heading,
        ...(region.theory.area ? { area: region.theory.area } : {}),
        start: theoryQuote(region.theory.start),
        end: theoryQuote(region.theory.end),
      },
      kind: region.kind,
      label: region.label,
      summary: region.summary,
      source: region.source,
      review: region.review,
      muted: region.muted,
      color: region.color ?? undefined,
      created_at: region.createdAt,
      updated_at: region.updatedAt,
    })),
    links: file.links.map((link) => ({
      id: link.id,
      region_id: link.regionId,
      role: link.role,
      theory: {
        path: link.theory.path,
        heading: link.theory.heading,
        quote: theoryQuote(link.theory.quote),
      },
      code: writeCodeAnchor(link.code),
      note: link.note,
      source: link.source,
      review: link.review,
      muted: link.muted,
      created_at: link.createdAt,
      updated_at: link.updatedAt,
    })),
    evidence: (file.evidence ?? []).map((item) => ({
      id: item.id,
      link_id: item.linkId,
      region_id: item.regionId,
      path: item.path,
      note: item.note,
      created_at: item.createdAt,
    })),
  };
}

export function createTauriBridge(): Bridge {
  return {
    mode: "tauri",
    windowControls: {
      minimize: () => getCurrentWindow().minimize(),
      toggleMaximize: () => getCurrentWindow().toggleMaximize(),
      isMaximized: () => getCurrentWindow().isMaximized(),
      close: () => getCurrentWindow().close(),
      onResized: async (handler) => getCurrentWindow().onResized(() => handler()),
    },
    async openProject() {
      const view = await commands.openProject();
      return view ? toProject(view) : null;
    },
    lookupResearch: (query, offset) => commands.lookupResearch(query, offset),
    zoteroRead:payload=>commands.zoteroRead(payload),
    zoteroChange:payload=>commands.zoteroChange(payload),
    selectZoteroPdf:(group,server,key,parent)=>commands.selectZoteroPdf(group,server,key,parent),
    openZoteroItem:async(group,key,pdf)=>{await commands.openZoteroItem(group,key,pdf);},
    importSourceCommit: (root, repo, sha) => commands.importSourceCommit(root, repo, sha),
    captureProjectSnapshot: (root,preview) => commands.captureProjectSnapshot(root,preview),
    selectKnowledgeLibrary: (action,name)=>commands.selectKnowledgeLibrary(action,name),
    selectEmbeddingKey: (root,session)=>commands.selectEmbeddingKey(root,session),
    forgetEmbeddingKey: session=>commands.forgetEmbeddingKey(session),
    externalEmbeddings: (root,session,input)=>commands.externalEmbeddings(root,session,input),
    exchangeMcpChannel: (root,address,reply)=>commands.exchangeMcpChannel(root,address,reply),
    readKnowledgeLibrary: id=>commands.readKnowledgeLibrary(id),
    writeKnowledgeLibrary: (id,expected,content)=>commands.writeKnowledgeLibrary(id,expected,content),
    async putKnowledgePdf(id,digest,content){ await commands.putKnowledgePdf(id,digest,content); },
    readKnowledgePdf: (id,digest)=>commands.readKnowledgePdf(id,digest),
    selectOriginalPdf: expected=>commands.selectOriginalPdf(expected),
    readOriginalPdf: (id,digest)=>commands.readOriginalPdf(id,digest),
    listSourceFolders: project => commands.listSourceFolders(project),
    chooseSourceFolder: project => commands.chooseSourceFolder(project),
    async forgetSourceFolder(project, id) { await commands.forgetSourceFolder(project, id); },
    browseSourceFolder: (project, id, path) => commands.browseSourceFolder(project, id, path),
    readSourceReference: (project, id, path, known) => commands.readSourceReference(project, id, path, known),
    forkProjectSnapshot: (root,id,name,local) => commands.forkProjectSnapshot(root,id,name,local),
    readArchiveRecords: root => commands.readArchiveRecords(root),
    exportProjectArchive: (root,id,name,local,previous,records) => commands.exportProjectArchive(root,id,name,local,previous,records),
    readSnapshotText: (root,id,path) => commands.readSnapshotText(root,id,path),
    pickResearchEvidence: () => commands.pickResearchEvidence(),
    researchCopy: (root,name,importSource,snapshot) => commands.researchCopy(root,name,importSource,snapshot),
    async createPaperProject(title,digest) {
      return toProject(await commands.createPaperProject(title,digest));
    },
    attachLibraryPdf: (projectRoot, digest, content) =>
      commands.attachLibraryPdf(projectRoot, digest, content),
    attachWritingImage: (projectRoot, digest, content) =>
      commands.attachWritingImage(projectRoot, digest, content),
    async openExampleProject() {
      return toProject(await commands.openFlashAttentionExample());
    },
    async openProjectAt(root) {
      return toProject(await commands.openProjectAt(root));
    },
    async createProject(name) {
      const view = await commands.createProject(name);
      return view ? toProject(view) : null;
    },
    previewCheckout: () => commands.previewCheckout(),
    async createCheckout(id, name, commit) {
      const view = await commands.createCheckout(id, name, commit);
      return view ? toProject(view) : null;
    },
    async importProject() {
      const view = await commands.importProject();
      return view ? toProject(view) : null;
    },
    async copyText(text) {
      await commands.copyText(text);
    },
    async applyAgentChange(projectRoot, path, oldText, newText) {
      return commands.applyAgentChange(projectRoot, path, oldText, newText);
    },
    async exportAlignment(defaultName, contents) {
      return commands.exportAlignment(defaultName, contents);
    },
    async openExternalUrl(url) {
      await commands.openExternalUrl(url);
    },
    async searchProject(query, limit = 60) {
      const hits = await commands.searchProject(query, limit);
      return hits.map((hit) => ({
        path: hit.path,
        line: hit.line,
        text: hit.text,
      }));
    },
    async listRecentProjects() {
      return (await commands.listRecentProjects()).map(toRecent);
    },
    async getOpenProject() {
      const view = await commands.getOpenProject();
      return view ? toProject(view) : null;
    },
    async closeProject() {
      await commands.closeProject();
    },
    async getProjectTree() {
      const tree = await commands.getProjectTree();
      return toTree({
        entries: tree.entries.map((entry) => ({
          path: entry.path,
          kind: entry.kind === "dir" ? "dir" : "file",
          size: entry.size ?? null,
        })),
        truncated: tree.truncated,
      });
    },
    async getProjectDirectory(path, offset = 0, limit = 1000) {
      const directory = await commands.getProjectDirectory(path, offset, limit);
      return {
        path: directory.path,
        entries: directory.entries.map((entry) => ({
          path: entry.path,
          kind: entry.kind === "dir" ? "dir" : "file",
          size: entry.size ?? null,
        })),
        offset: directory.offset,
        total: directory.total,
        hasMore: directory.has_more,
        truncated: directory.truncated,
      };
    },
    async searchProjectPaths(query, directory = null, limit = 80) {
      const result = await commands.searchProjectPaths(query, directory, limit);
      return {
        entries: result.entries.map((entry) => ({
          path: entry.path,
          kind: entry.kind === "dir" ? "dir" : "file",
          size: entry.size ?? null,
        })),
        scanned: result.scanned,
        truncated: result.truncated,
      };
    },
    inspectImplementation(extension, source, start, end, depth) {
      return commands.inspectImplementation(extension, source, start, end, depth,null);
    },
    inspectMember(extension,source,member,depth){
      return commands.inspectImplementation(extension,source,1,1,depth,member);
    },
    async readProjectFile(path) {
      if (path.startsWith(".heron-ref/")) throw new Error("只读引用需要当前项目的目录授权。");
      return await commands.readProjectFile(path);
    },
    async readProjectBinaryFile(path) {
      return await commands.readProjectBinaryFile(path);
    },
    async getSettings() {
      return toSettings(await commands.getSettings());
    },
    async updateSettings(input) {
      const current = await commands.updateSettings(
        nullIfEmpty(input.python),
        nullIfEmpty(input.agentProgram),
        input.agentArgs,
        nullIfEmpty(input.agentModel),
      );
      return toSettings(current);
    },
    async updateAgentRuntime(runtime) {
      return toSettings(await commands.updateAgentRuntime(runtime));
    },
    async updateAgentPermission(permission) {
      return toSettings(await commands.updateAgentPermission(permission));
    },
    async listAgentModels(runtime, program, args) {
      return (await commands.listAgentModels(runtime, nullIfEmpty(program), args)).map(
        (model): AgentModel => ({
          id: model.id,
          name: model.name,
          current: model.current,
          defaultReasoning: model.default_reasoning,
          reasoningLevels: model.reasoning_levels,
        }),
      );
    },
    async listRuntimeCapabilities() {
      return (await commands.listRuntimeCapabilities()).map(toCapabilities);
    },
    async listAgentCatalog(runtime, program, args, model) {
      return toCatalog(
        await commands.listAgentCatalog(
          runtime,
          nullIfEmpty(program),
          args,
          nullIfEmpty(model ?? ""),
        ),
      );
    },
    async getAgentSettings(runtime) {
      return toRuntimeSettings(await commands.getAgentSettings(runtime));
    },
    async updateAgentSettings(runtime, settings) {
      return toRuntimeSettings(
        await commands.updateAgentSettings(
          runtime,
          nullIfEmpty(settings.program ?? ""),
          settings.args,
          nullIfEmpty(settings.model ?? ""),
          nullIfEmpty(settings.reasoning ?? ""),
          fromRuntimeSettings(settings),
        ),
      );
    },
    async listLocalAgents(scan = false) {
      return (await commands.listLocalAgents(scan)).map((agent): LocalAgent => ({
        id: agent.id,
        name: agent.name,
        command: agent.command,
        path: agent.path,
      }));
    },
    async probeAgent(runtime, program, args, model) {
      const view = await commands.probeAgent(
        runtime,
        nullIfEmpty(program),
        args,
        nullIfEmpty(model),
      );
      return { ok: view.ok, text: view.text, error: view.error };
    },
    async runProjectAgent(prompt, onEvent, fresh=false) {
      const channel = new Channel<AgentEventBinding>();
      channel.onmessage = (event) => {
        onEvent({ kind: event.kind, value: event.value });
      };
      const view = await commands.runProjectAgent(prompt, fresh, channel);
      return {
        text: view.text,
        stopReason: view.stop_reason,
        notices: view.notices,
        changes: view.changes.map((change) => ({
          path: change.path,
          oldText: change.old_text,
          newText: change.new_text,
          applied: change.applied,
          toolCallId: change.tool_call_id ?? undefined,
        })),
      } satisfies AgentResult;
    },
    async cancelAgent() {
      await commands.cancelAgentAcp();
    },
    async resetAgentSession() {
      return commands.resetAgentSession();
    },
    async memoryStatus() {
      return memoryStatusView(await commands.memoryStatus());
    },
    async memoryStart() {
      return memoryStatusView(await commands.memoryStart());
    },
    async memoryStop() {
      return memoryStatusView(await commands.memoryStop());
    },
    async memoryInstallPi() {
      return commands.memoryInstallPi();
    },
    async memoryRecent(limit?: number) {
      const items = await commands.memoryRecent(limit ?? null);
      return items.map(memoryObservationView);
    },
    async memorySearch(query: string, limit?: number) {
      const items = await commands.memorySearch(query, limit ?? null);
      return items.map(memoryObservationView);
    },
    async codeMemoryPrepare() {
      return codeMemoryStatusView(await commands.codeMemoryPrepare());
    },
    async codeMemoryRefresh() {
      return codeMemoryStatusView(await commands.codeMemoryRefresh());
    },
    async codeMemoryOutline(path: string): Promise<CodeMemoryOutline> {
      const view = await commands.codeMemoryOutline(path);
      return {
        symbols: view.symbols.flatMap((symbol) =>
          isCodeSymbolKind(symbol.kind)
            ? [{
                name: symbol.name,
                kind: symbol.kind,
                line: symbol.line,
                endLine: symbol.end_line,
                depth: symbol.depth,
                parent: symbol.parent ?? null,
              }]
            : [],
        ),
        truncated: view.truncated,
      };
    },
    async codeMemoryLocate(query: string, limit = 5): Promise<CodeLocation[]> {
      const rows = await commands.codeMemoryLocate(query, limit);
      return rows.map((row) => ({
        path: row.path,
        startLine: row.start_line,
        endLine: row.end_line,
        symbol: row.symbol,
        kind: row.kind,
        reason: row.reason,
        score: row.score ?? 0,
      }));
    },
    async loadTheoryLinks() {
      return theoryLinksView(await commands.loadLinks());
    },
    async saveTheoryLinks(file, expectedHash, projectRoot) {
      return theoryLinksView(
        await commands.saveLinks(
          projectRoot,
          theoryLinksBinding(file),
          expectedHash,
        ),
      );
    },
    async respondPermission(id, optionId) {
      await commands.respondAgentPermission(id, optionId);
    },
    async getCloseState() {
      return toCloseState(await commands.getCloseState());
    },
    async confirmClose() {
      return toCloseState(await commands.confirmClose());
    },
    async cancelClose() {
      await commands.cancelClose();
    },
    async onCloseRequested(handler) {
      return listen<CloseStateView_Serialize>("close-requested", (event) => {
        handler(toCloseState(event.payload));
      });
    },
    async onCloseCancelled(handler) {
      return listen("close-cancelled", () => handler());
    },
    async onCloseFailed(handler) {
      return listen<string>("close-failed", (event) => handler(event.payload));
    },
  };
}

function nullIfEmpty(value: string): string | null {
  const trimmed = value.trim();
  return trimmed ? trimmed : null;
}
