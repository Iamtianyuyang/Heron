import { onBeforeUnmount, onMounted, reactive, watch } from "vue";
import type { editor } from "monaco-editor";
import type { NavigationApi } from "./useNavigation";

export interface ReaderPosition {
  top: number;
  left: number;
  pdf?: { index: number; offset: number; digest: string };
}
export interface EditorPosition {
  path: string;
  state: editor.ICodeEditorViewState;
}
export interface ReadingPosition {
  root: string;
  document: string | null;
  passage: string | null;
  link: string | null;
  reader?: ReaderPosition;
  source?: EditorPosition;
}
export interface HistoryControls {
  back: boolean;
  forward: boolean;
  restoring: boolean;
  remember(): void;
  go(delta: -1 | 1): Promise<void>;
}

const limit = 80;
type Options = {
  root: () => string | undefined;
  navigation: NavigationApi | null;
  capture: () => ReadingPosition | null;
  restore: (snapshot: ReadingPosition, current: () => boolean) => Promise<boolean>;
  unavailable: () => void;
};

/** Session-local navigation. No source bytes, editor models or DOM nodes are retained. */
export function useReadingHistory(options: Options) {
  const prev: ReadingPosition[] = [];
  const next: ReadingPosition[] = [];
  let epoch = 0;
  function refresh() {
    controls.back = !!prev.length;
    controls.forward = !!next.length;
  }
  function remember() {
    if (controls.restoring) {
      epoch++;
      controls.restoring = false;
    }
    const snapshot = options.capture();
    if (!snapshot || JSON.stringify(prev.at(-1)) === JSON.stringify(snapshot)) return;
    prev.push(snapshot);
    if (prev.length > limit) prev.shift();
    next.length = 0;
    refresh();
  }
  async function go(delta: -1 | 1) {
    const source = delta < 0 ? prev : next;
    const reverse = delta < 0 ? next : prev;
    const target = source.at(-1);
    if (controls.restoring || !target || target.root !== options.root()) return;
    const before = options.capture();
    if (!before) return;
    const seq = ++epoch;
    const current = () => seq === epoch && options.root() === target.root;
    controls.restoring = true;
    try {
      const ok = await options.restore(target,current);
      if (!current()) return;
      if (!ok) {
        await options.restore(before,current);
        if (current()) options.unavailable();
        return;
      }
      source.pop();
      reverse.push(before);
      refresh();
    } finally {
      if (current()) controls.restoring = false;
    }
  }
  const controls: HistoryControls = reactive({ back:false, forward:false, restoring:false, remember, go });
  function key(event: KeyboardEvent) {
    if (!event.altKey || event.ctrlKey || event.metaKey || event.shiftKey || event.isComposing || event.defaultPrevented) return;
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    if (event.target instanceof Element && event.target.closest("input,textarea,select,dialog,[role=dialog],[role=menu],[contenteditable=true]")) return;
    if (document.querySelector("dialog[open], [aria-modal=true]")) return;
    event.preventDefault();
    void go(event.key === "ArrowLeft" ? -1 : 1);
  }
  watch(options.root, () => {
    epoch++;
    prev.length = next.length = 0;
    controls.restoring = false;
    refresh();
  }, {flush:"sync"});
  onMounted(() => {
    const history = options.navigation?.history;
    if (history) history.value = controls;
    window.addEventListener("keydown", key);
  });
  onBeforeUnmount(() => {
    epoch++;
    const history = options.navigation?.history;
    if (history?.value === controls) history.value = null;
    window.removeEventListener("keydown", key);
  });
  return controls;
}
