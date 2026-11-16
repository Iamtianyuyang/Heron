import { reactive, type InjectionKey } from "vue";
import { errorMessage } from "../lib/errors";
import { isTextPath } from "../lib/files";
import type {
  Bridge,
  CodeSelection,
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
  closeProject(): Promise<void>;
  refresh(): Promise<void>;
  selectCode(path: string): void;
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

function codeFiles(tree: ProjectTree): string[] {
  return tree.entries
    .filter(
      (entry) =>
        entry.kind === "file" &&
        entry.path.startsWith("code/") &&
        isTextPath(entry.path),
    )
    .map((entry) => entry.path);
}

function theoryFiles(tree: ProjectTree): string[] {
  return tree.entries
    .filter(
      (entry) =>
        entry.kind === "file" &&
        entry.path.startsWith("theory/") &&
        entry.path.toLowerCase().endsWith(".md"),
    )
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
    theoryLoading: false,
    theoryError: null,
    experimentPaths: [],
    experimentPath: null,
    experimentFile: null,
    experimentLoading: false,
    experimentError: null,
  });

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

  async function loadCode(path: string) {
    state.selectedPath = path;
    state.fileLoading = true;
    state.fileError = null;
    try {
      state.file = await bridge.readProjectFile(path);
      state.activeLine = 1;
      state.codeSelection = null;
    } catch (cause) {
      state.file = null;
      state.fileError = errorMessage(cause);
    } finally {
      state.fileLoading = false;
    }
  }

  async function loadTheory(path: string) {
    state.theoryPath = path;
    state.theoryLoading = true;
    state.theoryError = null;
    try {
      state.theoryFile = await bridge.readProjectFile(path);
    } catch (cause) {
      state.theoryFile = null;
      state.theoryError = errorMessage(cause);
    } finally {
      state.theoryLoading = false;
    }
  }

  async function loadExperiment(path: string) {
    state.experimentPath = path;
    state.experimentLoading = true;
    state.experimentError = null;
    try {
      state.experimentFile = await bridge.readProjectFile(path);
    } catch (cause) {
      state.experimentFile = null;
      state.experimentError = errorMessage(cause);
    } finally {
      state.experimentLoading = false;
    }
  }

  async function enterProject(project: ProjectInfo) {
    state.project = project;
    state.error = null;
    state.treeLoading = true;
    try {
      const tree = await bridge.getProjectTree();
      state.tree = tree;
      const code = codeFiles(tree);
      const theory = theoryFiles(tree);
      const experiments = experimentFiles(tree);
      const defaultCode = chooseDefault(code, "code/ddpm.py");
      const defaultTheory = chooseDefault(theory, "theory/ddpm.md");
      const defaultExperiment = chooseDefault(
        experiments,
        "experiments/README.md",
      );

      state.theoryPaths = theory;
      state.experimentPaths = experiments;
      state.openPaths = defaultCode ? [defaultCode] : [];
      state.selectedPath = defaultCode;
      state.file = null;
      state.fileError = null;
      state.theoryFile = null;
      state.theoryError = null;
      state.experimentFile = null;
      state.experimentError = null;
      state.activeLine = 1;
      state.codeSelection = null;

      if (defaultCode) {
        void loadCode(defaultCode);
      }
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

  async function closeProject() {
    try {
      await bridge.closeProject();
    } catch {
      // Closing the view is still safe when the backend session is gone.
    }
    state.project = null;
    state.tree = null;
    state.selectedPath = null;
    state.openPaths = [];
    state.file = null;
    state.fileError = null;
    state.activeLine = 1;
    state.codeSelection = null;
    state.theoryPaths = [];
    state.theoryPath = null;
    state.theoryFile = null;
    state.theoryError = null;
    state.experimentPaths = [];
    state.experimentPath = null;
    state.experimentFile = null;
    state.experimentError = null;
    state.error = null;
    await loadRecent();
  }

  async function refresh() {
    if (!state.project) {
      return;
    }
    state.busy = true;
    try {
      const updated = await bridge.getOpenProject();
      if (updated) {
        state.project = updated;
      }
      const tree = await bridge.getProjectTree();
      state.tree = tree;
      const available = new Set(
        tree.entries.filter((entry) => entry.kind === "file").map((entry) => entry.path),
      );
      state.openPaths = state.openPaths.filter((path) => available.has(path));
      state.theoryPaths = theoryFiles(tree);
      state.experimentPaths = experimentFiles(tree);
      if (state.selectedPath && available.has(state.selectedPath)) {
        void loadCode(state.selectedPath);
      } else {
        state.selectedPath = null;
        state.file = null;
      }
      if (state.theoryPath && available.has(state.theoryPath)) {
        void loadTheory(state.theoryPath);
      }
      if (state.experimentPath && available.has(state.experimentPath)) {
        void loadExperiment(state.experimentPath);
      }
      await loadRecent();
    } catch (cause) {
      state.error = errorMessage(cause);
    } finally {
      state.busy = false;
    }
  }

  function selectCode(path: string) {
    if (!state.openPaths.includes(path)) {
      state.openPaths = [...state.openPaths, path];
    }
    void loadCode(path);
  }

  function closeCode(path: string) {
    const index = state.openPaths.indexOf(path);
    const next = state.openPaths.filter((item) => item !== path);
    state.openPaths = next;
    if (state.selectedPath !== path) {
      return;
    }
    const active = next[Math.min(index, next.length - 1)] ?? null;
    if (active) {
      void loadCode(active);
    } else {
      state.selectedPath = null;
      state.file = null;
      state.fileError = null;
      state.codeSelection = null;
    }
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
    closeProject,
    refresh,
    selectCode,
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
