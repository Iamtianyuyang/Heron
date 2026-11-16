import { useCallback, useEffect, useState } from "react";
import { errorMessage } from "../lib/errors";
import { isTextPath } from "../lib/files";
import type {
  Bridge,
  ProjectEntry,
  ProjectFile,
  ProjectInfo,
  ProjectTree,
} from "../lib/types";

export interface WorkspaceState {
  booting: boolean;
  project: ProjectInfo | null;
  tree: ProjectTree | null;
  treeLoading: boolean;
  expanded: Set<string>;
  selectedPath: string | null;
  file: ProjectFile | null;
  fileLoading: boolean;
  fileError: string | null;
  openFiles: string[];
  theoryPath: string | null;
  theoryFile: ProjectFile | null;
  theoryLoading: boolean;
  theoryError: string | null;
  busy: boolean;
  error: string | null;
  openDialog: () => Promise<void>;
  openExample: () => Promise<void>;
  closeProject: () => Promise<void>;
  refresh: () => Promise<void>;
  selectFile: (path: string) => void;
  closeFile: (path: string) => void;
  toggleDir: (path: string) => void;
  selectTheory: (path: string) => void;
  clearError: () => void;
}

function chooseDefaultFile(entries: ProjectEntry[]): string | null {
  const files = entries.filter(
    (entry) => entry.kind === "file" && isTextPath(entry.path),
  );
  const preferred = files.find((entry) => entry.path === "code/ddpm.py");
  if (preferred) {
    return preferred.path;
  }
  const code = files.find((entry) => entry.path.startsWith("code/"));
  return (code ?? files[0])?.path ?? null;
}

function chooseTheory(entries: ProjectEntry[]): string | null {
  const theory = entries.filter(
    (entry) =>
      entry.kind === "file" &&
      entry.path.startsWith("theory/") &&
      entry.path.toLowerCase().endsWith(".md"),
  );
  const preferred = theory.find((entry) => entry.path === "theory/ddpm.md");
  return (preferred ?? theory[0])?.path ?? null;
}

export function useWorkspace(bridge: Bridge | null): WorkspaceState {
  const [booting, setBooting] = useState(true);
  const [project, setProject] = useState<ProjectInfo | null>(null);
  const [tree, setTree] = useState<ProjectTree | null>(null);
  const [treeLoading, setTreeLoading] = useState(false);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [selectedPath, setSelectedPath] = useState<string | null>(null);
  const [file, setFile] = useState<ProjectFile | null>(null);
  const [fileLoading, setFileLoading] = useState(false);
  const [fileError, setFileError] = useState<string | null>(null);
  const [openFiles, setOpenFiles] = useState<string[]>([]);
  const [theoryPath, setTheoryPath] = useState<string | null>(null);
  const [theoryFile, setTheoryFile] = useState<ProjectFile | null>(null);
  const [theoryLoading, setTheoryLoading] = useState(false);
  const [theoryError, setTheoryError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const openFileAt = useCallback(
    async (path: string) => {
      if (!bridge) {
        return;
      }
      setSelectedPath(path);
      setFileLoading(true);
      setFileError(null);
      try {
        setFile(await bridge.readProjectFile(path));
      } catch (cause) {
        setFile(null);
        setFileError(errorMessage(cause));
      } finally {
        setFileLoading(false);
      }
    },
    [bridge],
  );

  const openTheoryAt = useCallback(
    async (path: string) => {
      if (!bridge) {
        return;
      }
      setTheoryPath(path);
      setTheoryLoading(true);
      setTheoryError(null);
      try {
        setTheoryFile(await bridge.readProjectFile(path));
      } catch (cause) {
        setTheoryFile(null);
        setTheoryError(errorMessage(cause));
      } finally {
        setTheoryLoading(false);
      }
    },
    [bridge],
  );

  const enterProject = useCallback(
    async (info: ProjectInfo) => {
      if (!bridge) {
        return;
      }
      setProject(info);
      setError(null);
      setTreeLoading(true);
      try {
        const nextTree = await bridge.getProjectTree();
        setTree(nextTree);
        setExpanded(
          new Set(
            nextTree.entries
              .filter((entry) => entry.kind === "dir" && !entry.path.includes("/"))
              .map((entry) => entry.path),
          ),
        );
        const defaultFile = chooseDefaultFile(nextTree.entries);
        const nextTheory = chooseTheory(nextTree.entries);
        setOpenFiles(defaultFile ? [defaultFile] : []);
        if (defaultFile) {
          void openFileAt(defaultFile);
        } else {
          setSelectedPath(null);
          setFile(null);
          setFileError(null);
        }
        if (nextTheory) {
          void openTheoryAt(nextTheory);
        } else {
          setTheoryPath(null);
          setTheoryFile(null);
          setTheoryError(null);
        }
      } catch (cause) {
        setTree(null);
        setError(errorMessage(cause));
      } finally {
        setTreeLoading(false);
      }
    },
    [bridge, openFileAt, openTheoryAt],
  );

  useEffect(() => {
    if (!bridge) {
      return;
    }
    let cancelled = false;
    void (async () => {
      try {
        const current = await bridge.getOpenProject();
        if (!cancelled && current) {
          await enterProject(current);
        }
      } catch (cause) {
        if (!cancelled) {
          setError(errorMessage(cause));
        }
      } finally {
        if (!cancelled) {
          setBooting(false);
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [bridge, enterProject]);

  const openDialog = useCallback(async () => {
    if (!bridge) {
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const info = await bridge.openProject();
      if (info) {
        await enterProject(info);
      }
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setBusy(false);
    }
  }, [bridge, enterProject]);

  const openExample = useCallback(async () => {
    if (!bridge) {
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await enterProject(await bridge.openExampleProject());
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setBusy(false);
    }
  }, [bridge, enterProject]);

  const closeProject = useCallback(async () => {
    if (bridge) {
      try {
        await bridge.closeProject();
      } catch {
        // Closing the view is still safe when the backend session is already gone.
      }
    }
    setProject(null);
    setTree(null);
    setSelectedPath(null);
    setFile(null);
    setFileError(null);
    setOpenFiles([]);
    setTheoryPath(null);
    setTheoryFile(null);
    setTheoryError(null);
    setExpanded(new Set());
    setError(null);
  }, [bridge]);

  const refresh = useCallback(async () => {
    if (!bridge || !project) {
      return;
    }
    setBusy(true);
    try {
      const updated = await bridge.getOpenProject();
      if (updated) {
        setProject(updated);
      }
      const nextTree = await bridge.getProjectTree();
      setTree(nextTree);
      if (selectedPath) {
        void openFileAt(selectedPath);
      }
      if (theoryPath) {
        void openTheoryAt(theoryPath);
      }
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setBusy(false);
    }
  }, [bridge, project, selectedPath, theoryPath, openFileAt, openTheoryAt]);

  const selectFile = useCallback(
    (path: string) => {
      setOpenFiles((current) =>
        current.includes(path) ? current : [...current, path],
      );
      void openFileAt(path);
    },
    [openFileAt],
  );

  const closeFile = useCallback(
    (path: string) => {
      const index = openFiles.indexOf(path);
      const next = openFiles.filter((item) => item !== path);
      setOpenFiles(next);
      if (selectedPath !== path) {
        return;
      }
      const active = next[Math.min(index, next.length - 1)] ?? null;
      if (active) {
        void openFileAt(active);
      } else {
        setSelectedPath(null);
        setFile(null);
        setFileError(null);
      }
    },
    [openFiles, selectedPath, openFileAt],
  );

  const toggleDir = useCallback((path: string) => {
    setExpanded((current) => {
      const next = new Set(current);
      if (next.has(path)) {
        next.delete(path);
      } else {
        next.add(path);
      }
      return next;
    });
  }, []);

  const selectTheory = useCallback(
    (path: string) => {
      void openTheoryAt(path);
    },
    [openTheoryAt],
  );

  return {
    booting,
    project,
    tree,
    treeLoading,
    expanded,
    selectedPath,
    file,
    fileLoading,
    fileError,
    openFiles,
    theoryPath,
    theoryFile,
    theoryLoading,
    theoryError,
    busy,
    error,
    openDialog,
    openExample,
    closeProject,
    refresh,
    selectFile,
    closeFile,
    toggleDir,
    selectTheory,
    clearError: () => setError(null),
  };
}
