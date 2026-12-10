import { reactive, type InjectionKey } from "vue";
import { isCodePath } from "../lib/codeRoots";
import { readEditorTabs, writeEditorTabs } from "../lib/editorSession";
import { errorMessage, WorkspaceRefreshError } from "../lib/errors";
import { readTheoryPath, rememberTheoryPath } from "../lib/theorySession";
import { isTextPath } from "../lib/files";
import type {
  Bridge,
  CodeSelection,
  ProjectBinaryFile,
  ProjectFile,
  ProjectInfo,
  ProjectTree,
  RecentProject,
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
  file: ProjectFile | null;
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
  createProject(name: string): Promise<void>;
  createProjectAt(parent: string, name: string): Promise<void>;
  importProject(): Promise<void>;
  importProjectAt(root: string): Promise<void>;
  closeProject(): Promise<void>;
  refresh(options?: { throwOnError?: boolean }): Promise<void>;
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

function chooseDefault(paths: string[], preferred: string): string | null {
  return paths.find((path) => path === preferred) ?? paths[0] ?? null;
}

function codeFiles(tree: ProjectTree, roots?: string[]): string[] {
  return tree.entries
    .filter(
      (entry) =>
        entry.kind === "file" &&
        isCodePath(entry.path, roots) &&
        isTextPath(entry.path),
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

function restoreEditorTabs(
  root: string,
  tree: ProjectTree,
  defaultCode: string | null,
): { openPaths: string[]; selectedPath: string | null } {
  const available = new Set(
    tree.entries
      .filter((entry) => entry.kind === "file" && isTextPath(entry.path))
      .map((entry) => entry.path),
  );
  const saved = readEditorTabs(root);
  const savedOpen = saved
    ? saved.openPaths.filter((path) => available.has(path))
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

export function useWorkspace(bridge: Bridge): WorkspaceApi {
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

  function persistEditorTabs() {
    const root = state.project?.root;
    if (!root) {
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
    if (!sameFile) {
      state.activeLine = 1;
      state.codeSelection = null;
    }
    try {
      const file = await bridge.readProjectFile(path);
      if (request !== codeRequest || root !== state.project?.root) {
        return;
      }
      state.file = file;
    } catch (cause) {
      // A newer request or a project switch owns the result now; this caller
      // must not report the superseded read as its own refresh failure.
      if (request !== codeRequest || root !== state.project?.root) {
        return;
      }
      state.file = null;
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
    if (state.project?.root !== project.root) {
      codeRequest++;
      resetDocumentReads();
      state.file = null;
      state.fileLoading = false;
      state.fileError = null;
      state.codeSelection = null;
    }
    state.project = project;
    state.error = null;
    state.treeLoading = true;
    try {
      const tree = await bridge.getProjectTree();
      state.tree = tree;
      const code = codeFiles(tree, project.codeRoots);
      const theory = theoryFiles(tree);
      const experiments = experimentFiles(tree);
      const defaultCode = chooseDefault(code, "code/ddpm.py");
      const defaultTheory = chooseDefault(
        theory,
        readTheoryPath(project.root) ?? "theory/ddpm.md",
      );
      const defaultExperiment = chooseDefault(
        experiments,
        "experiments/README.md",
      );
      const restored = restoreEditorTabs(project.root, tree, defaultCode);

      state.theoryPaths = theory;
      state.experimentPaths = experiments;
      state.openPaths = restored.openPaths;
      state.selectedPath = restored.selectedPath;
      state.file = null;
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
      state.tree = null;
      state.error = errorMessage(cause);
    } finally {
      state.treeLoading = false;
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

  async function openDialog() {
    state.busy = true;
    state.error = null;
    try {
      const project = await bridge.openProject();
      if (project) {
        await enterProject(project);
        await loadRecent();
      }
    } catch (cause) {
      state.error = errorMessage(cause);
    } finally {
      state.busy = false;
    }
  }

  async function openRecent(root: string) {
    state.busy = true;
    state.error = null;
    try {
      await enterProject(await bridge.openProjectAt(root));
      await loadRecent();
    } catch (cause) {
      state.error = errorMessage(cause);
    } finally {
      state.busy = false;
    }
  }

  async function createProject(name: string) {
    state.busy = true;
    state.error = null;
    try {
      const project = await bridge.createProject(name);
      if (project) {
        await enterProject(project);
        await loadRecent();
      }
    } catch (cause) {
      state.error = errorMessage(cause);
    } finally {
      state.busy = false;
    }
  }

  async function createProjectAt(parent: string, name: string) {
    state.busy = true;
    state.error = null;
    try {
      await enterProject(await bridge.createProjectAt(parent, name));
      await loadRecent();
    } catch (cause) {
      state.error = errorMessage(cause);
    } finally {
      state.busy = false;
    }
  }

  async function importProject() {
    state.busy = true;
    state.error = null;
    try {
      const project = await bridge.importProject();
      if (project) {
        await enterProject(project);
        await loadRecent();
      }
    } catch (cause) {
      state.error = errorMessage(cause);
    } finally {
      state.busy = false;
    }
  }

  async function importProjectAt(root: string) {
    state.busy = true;
    state.error = null;
    try {
      await enterProject(await bridge.importProjectAt(root));
      await loadRecent();
    } catch (cause) {
      state.error = errorMessage(cause);
    } finally {
      state.busy = false;
    }
  }

  async function closeProject() {
    try {
      await bridge.closeProject();
    } catch (cause) {
      state.error = errorMessage(cause);
      return;
    }
    codeRequest++;
    state.project = null;
    state.tree = null;
    state.selectedPath = null;
    state.openPaths = [];
    state.file = null;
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
  }

  async function refresh(options?: { throwOnError?: boolean }) {
    if (!state.project) {
      return;
    }
    state.busy = true;
    try {
      let updated: ProjectInfo | null;
      try {
        updated = await bridge.getOpenProject();
      } catch (cause) {
        state.error = errorMessage(cause);
        throw new WorkspaceRefreshError(state.error, "project", cause);
      }
      if (updated && updated.root !== state.project?.root) {
        await enterProject(updated);
        await loadRecent();
        return;
      }
      if (updated) {
        state.project = updated;
      }
      let tree: ProjectTree;
      try {
        tree = await bridge.getProjectTree();
      } catch (cause) {
        state.error = errorMessage(cause);
        throw new WorkspaceRefreshError(state.error, "tree", cause);
      }
      state.tree = tree;
      const available = new Set(
        tree.entries.filter((entry) => entry.kind === "file").map((entry) => entry.path),
      );
      state.openPaths = state.openPaths.filter((path) => available.has(path));
      state.theoryPaths = theoryFiles(tree);
      state.experimentPaths = experimentFiles(tree);
      if (state.selectedPath && available.has(state.selectedPath)) {
        await loadCode(state.selectedPath, { throwOnError: options?.throwOnError });
      } else {
        codeRequest++;
        state.selectedPath = null;
        state.file = null;
        state.fileLoading = false;
        state.codeSelection = null;
      }
      if (state.theoryPath && available.has(state.theoryPath)) {
        void loadTheory(state.theoryPath);
      }
      if (state.experimentPath && available.has(state.experimentPath)) {
        void loadExperiment(state.experimentPath);
      }
      persistEditorTabs();
      // Recent lists are auxiliary; loadRecent swallows its own failures and
      // is deliberately outside the checked refresh result.
      await loadRecent();
    } catch (cause) {
      if (!options?.throwOnError) {
        if (!(cause instanceof WorkspaceRefreshError)) {
          state.error = errorMessage(cause);
        }
        return;
      }
      throw cause;
    } finally {
      state.busy = false;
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
    openDialog,
    openRecent,
    createProject,
    createProjectAt,
    importProject,
    importProjectAt,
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
