import { reactive, type InjectionKey } from "vue";
import { isCodePath } from "../lib/codeRoots";
import { hasReference, readResearchSource } from "../lib/sourceFolders";
import { loadReadingSetup } from "../lib/researchPins";
import { readEditorTabs, writeEditorTabs } from "../lib/editorSession";
import { errorMessage, WorkspaceRefreshError } from "../lib/errors";
import { readTheoryPath, rememberTheoryPath } from "../lib/theorySession";
import { isImagePath, isOpenablePath, isTextPath } from "../lib/files";
import { languageFor } from "../lib/codeDisplay";
import type {
  Bridge,
  CodeSelection,
  ProjectBinaryFile,
  ProjectFile,
  ProjectInfo,
  ProjectTree,
  RecentProject,
  SourceFolder,
} from "../lib/types";

export interface WorkspaceState {
  booting: boolean;
  project: ProjectInfo | null;
  recent: RecentProject[];
  recentLoading: boolean;
  tree: ProjectTree | null;
  treeLoading: boolean;
  busy: boolean;
  error: string | null;
  selectedPath: string | null;
  openPaths: string[];
  sourceFolders?: SourceFolder[];
  sourceFolderError?: string;
  file: ProjectFile | null;
  fileBinary?: ProjectBinaryFile | null;
  fileLoading: boolean;
  fileError: string | null;
  activeLine: number;
  codeSelection: CodeSelection | null;
  theoryPaths: string[];
  theoryPath: string | null;
  theoryFile: ProjectFile | null;
  theoryBinary: ProjectBinaryFile | null;
  theoryLoading: boolean;
  theoryError: string | null;
  experimentPaths: string[];
  experimentPath: string | null;
  experimentFile: ProjectFile | null;
  experimentLoading: boolean;
  experimentError: string | null;
}

export interface WorkspaceApi {
  state: WorkspaceState;
  mode: Bridge["mode"];
  boot(): Promise<void>;
  openDialog(): Promise<void>;
  openRecent(root: string): Promise<void>;
  openExample(): Promise<void>;
  createProject(name: string, paperDigest?:string): Promise<void>;
  importProject(): Promise<void>;
  createCheckout?(id: number, name: string, commit: string): Promise<void>;
  closeProject(): Promise<void>;
  refresh(options?: { throwOnError?: boolean; sourceAdded?: boolean }): Promise<void>;
  selectCode(path: string): void;
  reloadCode(path: string, options?: { throwOnError?: boolean }): Promise<void>;
  closeCode(path: string): void;
  selectTheory(path: string): void;
  selectExperiment(path: string): void;
  setActiveLine(line: number): void;
  setCodeSelection(selection: CodeSelection | null): void;
  clearError(): void;
}

export const WorkspaceKey: InjectionKey<WorkspaceApi> = Symbol("workspace");

function codeFiles(tree: ProjectTree, roots?: string[]): string[] {
  return tree.entries
    .filter(
      (entry) =>
        entry.kind === "file" &&
        isCodePath(entry.path, roots) &&
        isTextPath(entry.path) &&
        !entry.path.split("/").some((part) => part.startsWith(".")),
    )
    .map((entry) => entry.path);
}

function theoryFiles(tree: ProjectTree): string[] {
  return tree.entries
    .filter((entry) => {
      if (entry.kind !== "file") {
        return false;
      }
      const path = entry.path.toLowerCase();
      if (path.startsWith("theory/")) {
        return path.endsWith(".md") || path.endsWith(".pdf");
      }
      return path.startsWith("papers/") && path.endsWith(".pdf");
    })
    .map((entry) => entry.path);
}

function experimentFiles(tree: ProjectTree): string[] {
  return tree.entries
    .filter(
      (entry) =>
        entry.kind === "file" &&
        entry.path.startsWith("experiments/") &&
        isTextPath(entry.path),
    )
    .map((entry) => entry.path);
}

// The tree lists directories before their files, so the first code file can be
// a nested test or helper. Prefer the shallowest file (the one directly under
// the group root) and keep tree order for ties.
function shallowestFile(paths: string[]): string | null {
  let best: string | null = null;
  let bestDepth = Number.POSITIVE_INFINITY;
  for (const path of paths) {
    const depth = path.split("/").length;
    if (depth < bestDepth) {
      best = path;
      bestDepth = depth;
    }
  }
  return best;
}

function restoreEditorTabs(
  root: string,
  tree: ProjectTree,
  defaultCode: string | null,
  folders: SourceFolder[],
): { openPaths: string[]; selectedPath: string | null } {
  const available = new Set(
    tree.entries
      .filter((entry) => entry.kind === "file" && isOpenablePath(entry.path))
      .map((entry) => entry.path),
  );
  const saved = readEditorTabs(root);
  const savedOpen = saved
    ? saved.openPaths.filter((path) => available.has(path) || hasReference(path, folders))
    : [];
  if (savedOpen.length === 0) {
    return {
      openPaths: defaultCode ? [defaultCode] : [],
      selectedPath: defaultCode,
    };
  }
  const selected =
    saved?.selectedPath && savedOpen.includes(saved.selectedPath)
      ? saved.selectedPath
      : (savedOpen[0] ?? null);
  return { openPaths: savedOpen, selectedPath: selected };
}

export function useWorkspace(bridge: Bridge, options?: { readingDesk: boolean }): WorkspaceApi {
  async function loadFolders(root: string) {
    try {
      return { folders: await bridge.listSourceFolders!(root), error: "" };
    } catch (error) {
      // An unavailable secondary source must not prevent opening the project.
      return { folders: [], error: errorMessage(error) };
    }
  }

  async function projectTree() {
    const tree = await bridge.getProjectTree();
    if (!options?.readingDesk) return tree;
    return { ...tree, entries: tree.entries.filter(entry => !/^experiments(?:\/|$)/i.test(entry.path)) };
  }
  const state = reactive<WorkspaceState>({
    booting: true,
    project: null,
    recent: [],
    recentLoading: false,
    tree: null,
    treeLoading: false,
    busy: false,
    error: null,
    selectedPath: null,
    openPaths: [],
    file: null,
    fileBinary: null,
    fileLoading: false,
    fileError: null,
    activeLine: 1,
    codeSelection: null,
    theoryPaths: [],
    theoryPath: null,
    theoryFile: null,
    theoryBinary: null,
    theoryLoading: false,
    theoryError: null,
    experimentPaths: [],
    experimentPath: null,
    experimentFile: null,
    experimentLoading: false,
    experimentError: null,
  });

  // Project transitions are serialized by an epoch: enterProject and
  // closeProject bump it, and every post-await assignment must still belong to
  // the newest transition. The busy flag counts every transition still in
  // flight, so a refresh that finishes while a close is still waiting on the
  // backend cannot re-enable the project switcher mid-close.
  let workspaceEpoch = 0;
  let transitionsInFlight = 0;

  function beginTransition() {
    transitionsInFlight += 1;
    state.busy = true;
  }

  function endTransition() {
    transitionsInFlight = Math.max(0, transitionsInFlight - 1);
    if (transitionsInFlight === 0) {
      state.busy = false;
    }
  }

  function persistEditorTabs(expectedRoot?: string) {
    const root = state.project?.root;
    if (!root || (expectedRoot !== undefined && root !== expectedRoot)) {
      return;
    }
    writeEditorTabs(root, {
      openPaths: state.openPaths,
      selectedPath: state.selectedPath,
    });
  }

  async function loadRecent() {
    state.recentLoading = true;
    try {
      state.recent = await bridge.listRecentProjects();
    } catch (cause) {
      // Recent projects are optional; the open-project action still works.
      state.recent = [];
      if (bridge.mode !== "unavailable") {
        state.error = errorMessage(cause);
      }
    } finally {
      state.recentLoading = false;
    }
  }

  let codeRequest = 0;
  let theoryRequest = 0;
  let experimentRequest = 0;

  function resetDocumentReads() {
    theoryRequest++;
    experimentRequest++;
    state.theoryFile = null;
    state.theoryBinary = null;
    state.theoryLoading = false;
    state.theoryError = null;
    state.experimentFile = null;
    state.experimentLoading = false;
    state.experimentError = null;
  }

  async function loadCode(path: string, options?: { throwOnError?: boolean }) {
    const request = ++codeRequest;
    const root = state.project?.root;
    const sameFile = state.selectedPath === path;
    state.selectedPath = path;
    state.fileLoading = true;
    state.fileError = null;
    state.fileBinary = null;
    if (!sameFile) {
      state.activeLine = 1;
      state.codeSelection = null;
    }
    try {
      if (isImagePath(path) && bridge.readProjectBinaryFile) {
        const binary = await bridge.readProjectBinaryFile(path);
        if (request !== codeRequest || root !== state.project?.root) return;
        state.file = null;
        state.fileBinary = binary;
      } else {
        const file = await readResearchSource(bridge, root, path);
        if (request !== codeRequest || root !== state.project?.root) {
          return;
        }
        state.file = file;
      }
    } catch (cause) {
      // A newer request or a project switch owns the result now; this caller
      // must not report the superseded read as its own refresh failure.
      if (request !== codeRequest || root !== state.project?.root) {
        return;
      }
      state.file = null;
      state.fileBinary = null;
      state.fileError = errorMessage(cause);
      if (options?.throwOnError) {
        throw new WorkspaceRefreshError(errorMessage(cause), "file", cause);
      }
    } finally {
      if (request === codeRequest && root === state.project?.root) {
        state.fileLoading = false;
      }
    }
  }

  async function loadTheory(path: string) {
    const request = ++theoryRequest;
    const root = state.project?.root;
    const isCurrent = () =>
      request === theoryRequest && root === state.project?.root && state.theoryPath === path;
    state.theoryPath = path;
    rememberTheoryPath(root ?? null, path);
    state.theoryLoading = true;
    state.theoryError = null;
    if (state.theoryFile?.path !== path) state.theoryFile = null;
    if (state.theoryBinary?.path !== path) state.theoryBinary = null;
    try {
      if (path.toLowerCase().endsWith(".pdf")) {
        const binary = bridge.readProjectBinaryFile
          ? await bridge.readProjectBinaryFile(path)
          : null;
        if (isCurrent()) state.theoryBinary = binary;
      } else {
        const file = await bridge.readProjectFile(path);
        if (isCurrent()) state.theoryFile = file;
      }
    } catch (cause) {
      if (!isCurrent()) return;
      state.theoryFile = null;
      state.theoryBinary = null;
      state.theoryError = errorMessage(cause);
    } finally {
      if (isCurrent()) state.theoryLoading = false;
    }
  }

  async function loadExperiment(path: string) {
    const request = ++experimentRequest;
    const root = state.project?.root;
    const isCurrent = () =>
      request === experimentRequest && root === state.project?.root && state.experimentPath === path;
    state.experimentPath = path;
    state.experimentLoading = true;
    state.experimentError = null;
    if (state.experimentFile?.path !== path) state.experimentFile = null;
    try {
      const file = await bridge.readProjectFile(path);
      if (isCurrent()) state.experimentFile = file;
    } catch (cause) {
      if (!isCurrent()) return;
      state.experimentFile = null;
      state.experimentError = errorMessage(cause);
    } finally {
      if (isCurrent()) state.experimentLoading = false;
    }
  }

  async function enterProject(project: ProjectInfo) {
    const epoch = ++workspaceEpoch;
    const root = project.root;
    const isCurrent = () =>
      epoch === workspaceEpoch && state.project?.root === root;
    if (state.project?.root !== project.root) {
      codeRequest++;
      state.sourceFolders = [];
      state.sourceFolderError = "";
      resetDocumentReads();
      state.file = null;
      state.fileBinary = null;
      state.fileLoading = false;
      state.fileError = null;
      state.codeSelection = null;
    }
    state.project = project;
    state.error = null;
    state.treeLoading = true;
    try {
      const tree = await projectTree();
      // A close or a newer open owns the workspace now; this tree belongs to
      // a project that is no longer current.
      if (!isCurrent()) return;
      const code = codeFiles(tree, project.codeRoots);
      const theory = theoryFiles(tree);
      const experiments = experimentFiles(tree);
      // Prefer the remembered document, then the shallowest available file
      // (a nested test or helper must not become the first impression). Do not
      // prefer a research-example filename.
      const rememberedTheory = readTheoryPath(project.root);
    // Prefer a recognized source file over data/binary files whose unknown
    // extension still passes the text-path check.
    const sourceCode = code.filter((path) => languageFor(path) !== "plaintext");
    const defaultCode = shallowestFile(sourceCode.length ? sourceCode : code);
      const lastTheory = rememberedTheory && theory.includes(rememberedTheory)
        ? rememberedTheory : shallowestFile(theory);
      const defaultTheory = options?.readingDesk
        ? await loadReadingSetup(root, theory, lastTheory ?? undefined, isCurrent)
        : lastTheory;
      if (!isCurrent()) return;
      const defaultExperiment = shallowestFile(experiments);
      if (bridge.listSourceFolders) {
        const attachments = await loadFolders(project.root);
        if (!isCurrent()) return;
        state.sourceFolders = attachments.folders;
        state.sourceFolderError = attachments.error;
      }
      const restored = restoreEditorTabs(project.root, tree, defaultCode, state.sourceFolders ?? []);

      state.tree = tree;
      state.theoryPaths = theory;
      state.experimentPaths = experiments;
      state.openPaths = restored.openPaths;
      state.selectedPath = restored.selectedPath;
      state.file = null;
      state.fileBinary = null;
      state.fileError = null;
      resetDocumentReads();
      state.activeLine = 1;
      state.codeSelection = null;

      if (restored.selectedPath) {
        void loadCode(restored.selectedPath);
      }
      writeEditorTabs(project.root, {
        openPaths: restored.openPaths,
        selectedPath: restored.selectedPath,
      });
      if (defaultTheory) {
        void loadTheory(defaultTheory);
      } else {
        state.theoryPath = null;
      }
      if (defaultExperiment) {
        void loadExperiment(defaultExperiment);
      } else {
        state.experimentPath = null;
      }
    } catch (cause) {
      if (!isCurrent()) return;
      state.tree = null;
      state.error = errorMessage(cause);
    } finally {
      if (isCurrent()) {
        state.treeLoading = false;
      }
    }
  }

  async function boot() {
    try {
      const current = await bridge.getOpenProject();
      if (current) {
        await enterProject(current);
      }
      await loadRecent();
    } catch (cause) {
      state.error = errorMessage(cause);
    } finally {
      state.booting = false;
    }
  }

  async function openWith(open: () => Promise<ProjectInfo | null>) {
    beginTransition();
    state.error = null;
    try {
      const project = await open();
      if (project) {
        await enterProject(project);
        await loadRecent();
      }
    } catch (cause) {
      state.error = errorMessage(cause);
    } finally {
      endTransition();
    }
  }

  async function closeProject() {
    // The backend close can take seconds while it cancels an agent or a run.
    // Hold busy for the whole transition and invalidate any in-flight enterProject
    // or refresh so their late results cannot repopulate the closed workspace.
    const epoch = ++workspaceEpoch;
    beginTransition();
    try {
      await bridge.closeProject();
      if (epoch !== workspaceEpoch) {
        return;
      }
      codeRequest++;
      state.project = null;
      state.tree = null;
      state.sourceFolders = [];
      state.sourceFolderError = "";
      state.treeLoading = false;
      state.selectedPath = null;
      state.openPaths = [];
      state.file = null;
      state.fileBinary = null;
      state.fileLoading = false;
      state.fileError = null;
      state.activeLine = 1;
      state.codeSelection = null;
      state.theoryPaths = [];
      state.theoryPath = null;
      state.experimentPaths = [];
      state.experimentPath = null;
      resetDocumentReads();
      state.error = null;
      await loadRecent();
    } catch (cause) {
      if (epoch === workspaceEpoch) {
        state.error = errorMessage(cause);
      }
    } finally {
      endTransition();
    }
  }

  async function refresh(options?: { throwOnError?: boolean; sourceAdded?: boolean }) {
    const project = state.project;
    if (!project) {
      return;
    }
    const root = project.root;
    const epoch = workspaceEpoch;
    beginTransition();
    const isCurrent = () =>
      epoch === workspaceEpoch && state.project?.root === root;
    try {
      let updated: ProjectInfo | null;
      try {
        updated = await bridge.getOpenProject();
      } catch (cause) {
        if (!isCurrent()) return;
        state.error = errorMessage(cause);
        throw new WorkspaceRefreshError(state.error, "project", cause);
      }
      if (!isCurrent()) return;
      if (updated && updated.root !== root) {
        await enterProject(updated);
        await loadRecent();
        return;
      }
      if (updated) {
        state.project = updated;
      }
      let tree: ProjectTree;
      try {
        tree = await projectTree();
      } catch (cause) {
        if (!isCurrent()) return;
        state.error = errorMessage(cause);
        throw new WorkspaceRefreshError(state.error, "tree", cause);
      }
      if (!isCurrent()) return;
      state.tree = tree;
      const available = new Set(
        tree.entries.filter((entry) => entry.kind === "file").map((entry) => entry.path),
      );
      const visible = (path: string) => available.has(path) || hasReference(path, state.sourceFolders);
      state.openPaths = state.openPaths.filter(visible);
      state.theoryPaths = theoryFiles(tree);
      state.experimentPaths = experimentFiles(tree);
      if (state.selectedPath && visible(state.selectedPath)) {
        if (!options?.sourceAdded) await loadCode(state.selectedPath, { throwOnError: options?.throwOnError });
      } else {
        codeRequest++;
        state.selectedPath = null;
        state.file = null;
        state.fileBinary = null;
        state.fileLoading = false;
        state.codeSelection = null;
      }
      if (!isCurrent()) return;
      // Adding a file does not invalidate open documents. Reopening a PDF
      // here also discards its rendered pages and interrupts block selection.
      if (!options?.sourceAdded && state.theoryPath && available.has(state.theoryPath)) {
        void loadTheory(state.theoryPath);
      }
      if (!options?.sourceAdded && state.experimentPath && available.has(state.experimentPath)) {
        void loadExperiment(state.experimentPath);
      }
      persistEditorTabs(root);
      // Recent lists are auxiliary; loadRecent swallows its own failures and
      // is deliberately outside the checked refresh result.
      await loadRecent();
    } catch (cause) {
      if (!isCurrent()) return;
      if (!options?.throwOnError) {
        if (!(cause instanceof WorkspaceRefreshError)) {
          state.error = errorMessage(cause);
        }
        return;
      }
      throw cause;
    } finally {
      endTransition();
    }
  }

  async function reloadCode(path: string, options?: { throwOnError?: boolean }) {
    await loadCode(path, options);
  }

  function selectCode(path: string) {
    if (!state.openPaths.includes(path)) {
      state.openPaths = [...state.openPaths, path];
    }
    void loadCode(path);
    persistEditorTabs();
  }

  function closeCode(path: string) {
    const index = state.openPaths.indexOf(path);
    const next = state.openPaths.filter((item) => item !== path);
    state.openPaths = next;
    if (state.selectedPath !== path) {
      persistEditorTabs();
      return;
    }
    const active = next[Math.min(index, next.length - 1)] ?? null;
    if (active) {
      void loadCode(active);
    } else {
      codeRequest++;
      state.selectedPath = null;
      state.file = null;
      state.fileBinary = null;
      state.fileLoading = false;
      state.fileError = null;
      state.codeSelection = null;
    }
    persistEditorTabs();
  }

  function selectTheory(path: string) {
    void loadTheory(path);
  }

  function selectExperiment(path: string) {
    void loadExperiment(path);
  }

  function setActiveLine(line: number) {
    state.activeLine = line;
  }

  function setCodeSelection(selection: CodeSelection | null) {
    state.codeSelection = selection;
  }

  return {
    state,
    mode: bridge.mode,
    boot,
    openDialog: () => openWith(() => bridge.openProject()),
    openRecent: (root) => openWith(() => bridge.openProjectAt(root)),
    openExample: () => openWith(() => bridge.openExampleProject()),
    createProject: (name, paperDigest) => openWith(() => {
      if (!paperDigest) return bridge.createProject(name);
      if (!bridge.createPaperProject) throw new Error("当前版本仅支持手动创建项目。");
      return bridge.createPaperProject(name, paperDigest);
    }),
    importProject: () => openWith(() => bridge.importProject()),
    createCheckout: (id, name, commit) => openWith(() => {
      if (!bridge.createCheckout || state.project) throw new Error("请先关闭项目，再从本地 Git 提交开始。");
      return bridge.createCheckout(id, name, commit);
    }),
    closeProject,
    refresh,
    selectCode,
    reloadCode,
    closeCode,
    selectTheory,
    selectExperiment,
    setActiveLine,
    setCodeSelection,
    clearError: () => {
      state.error = null;
    },
  };
}
