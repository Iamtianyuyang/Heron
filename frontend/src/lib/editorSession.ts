export interface EditorTabsState {
  openPaths: string[];
  selectedPath: string | null;
}

export interface EditorViewPreferences {
  split: boolean;
  ratio: number;
}

const TABS_PREFIX = "heron.editor.tabs.v1:";
const VIEW_PREFIX = "heron.editor.view.v1:";
const VIEW_MEMORY_PREFIX = "heron.editor.views.v1:";
const MAX_TABS = 100;
const MAX_VIEW_MEMORY = 60;

export function editorTabsKey(projectRoot: string): string {
  return `${TABS_PREFIX}${projectRoot}`;
}

export function editorViewKey(projectRoot: string): string {
  return `${VIEW_PREFIX}${projectRoot}`;
}

export function editorViewMemoryKey(projectRoot: string): string {
  return `${VIEW_MEMORY_PREFIX}${projectRoot}`;
}

export function sanitizeTabsState(value: unknown): EditorTabsState | null {
  if (!value || typeof value !== "object") {
    return null;
  }
  const data = value as Partial<EditorTabsState>;
  if (!Array.isArray(data.openPaths)) {
    return null;
  }
  const openPaths = [
    ...new Set(
      data.openPaths.filter(
        (path): path is string => typeof path === "string" && path.length > 0,
      ),
    ),
  ].slice(-MAX_TABS);
  const selectedPath =
    typeof data.selectedPath === "string" ? data.selectedPath : null;
  return { openPaths, selectedPath };
}

export function sanitizeViewPreferences(
  value: unknown,
): EditorViewPreferences | null {
  if (!value || typeof value !== "object") {
    return null;
  }
  const data = value as Partial<EditorViewPreferences>;
  if (typeof data.split !== "boolean") {
    return null;
  }
  const ratio =
    typeof data.ratio === "number" &&
    Number.isFinite(data.ratio) &&
    data.ratio > 0 &&
    data.ratio < 1
      ? data.ratio
      : null;
  if (ratio === null) {
    return null;
  }
  return { split: data.split, ratio };
}

export function readEditorTabs(projectRoot: string): EditorTabsState | null {
  if (!projectRoot) {
    return null;
  }
  try {
    const raw = window.localStorage.getItem(editorTabsKey(projectRoot));
    return raw ? sanitizeTabsState(JSON.parse(raw)) : null;
  } catch {
    return null;
  }
}

export function writeEditorTabs(
  projectRoot: string,
  state: EditorTabsState,
): void {
  if (!projectRoot) {
    return;
  }
  const sanitized = sanitizeTabsState(state);
  if (!sanitized) {
    return;
  }
  try {
    window.localStorage.setItem(
      editorTabsKey(projectRoot),
      JSON.stringify(sanitized),
    );
  } catch {
    // Tab restoration is optional; the session still works without storage.
  }
}

export function readEditorView(
  projectRoot: string,
): EditorViewPreferences | null {
  if (!projectRoot) {
    return null;
  }
  try {
    const raw = window.localStorage.getItem(editorViewKey(projectRoot));
    return raw ? sanitizeViewPreferences(JSON.parse(raw)) : null;
  } catch {
    return null;
  }
}

export function writeEditorView(
  projectRoot: string,
  preferences: EditorViewPreferences,
): void {
  if (!projectRoot) {
    return;
  }
  const sanitized = sanitizeViewPreferences(preferences);
  if (!sanitized) {
    return;
  }
  try {
    window.localStorage.setItem(
      editorViewKey(projectRoot),
      JSON.stringify(sanitized),
    );
  } catch {
    // Split preferences are optional; the default layout still works.
  }
}

export function sanitizeViewMemory(
  value: unknown,
): Record<string, Record<string, unknown>> | null {
  if (!value || typeof value !== "object") {
    return null;
  }
  const entries = Object.entries(value).filter(
    (entry): entry is [string, Record<string, unknown>] =>
      entry[0].length > 0 &&
      Boolean(entry[1]) &&
      typeof entry[1] === "object" &&
      !Array.isArray(entry[1]),
  );
  return Object.fromEntries(entries.slice(-MAX_VIEW_MEMORY));
}

export function readEditorViewMemory(
  projectRoot: string,
): Record<string, Record<string, unknown>> {
  if (!projectRoot) {
    return {};
  }
  try {
    const raw = window.localStorage.getItem(editorViewMemoryKey(projectRoot));
    return (raw ? sanitizeViewMemory(JSON.parse(raw)) : null) ?? {};
  } catch {
    return {};
  }
}

export function writeEditorViewMemory(
  projectRoot: string,
  memory: Record<string, Record<string, unknown>>,
): void {
  if (!projectRoot) {
    return;
  }
  const sanitized = sanitizeViewMemory(memory);
  if (!sanitized) {
    return;
  }
  try {
    window.localStorage.setItem(
      editorViewMemoryKey(projectRoot),
      JSON.stringify(sanitized),
    );
  } catch {
    // Restoring cursor positions is optional; the editor still works.
  }
}
