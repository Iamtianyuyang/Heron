import { inject, reactive, watch, type InjectionKey } from "vue";
import type { WorkspaceApi } from "../../composables/useWorkspace";
import { errorMessage } from "../../lib/errors";
import type { Bridge } from "../../lib/types";
import { buildAlgorithmIndex } from "./index";
import type { AlgorithmIndexState } from "./model";

export interface AlgorithmIndexApi {
  state: AlgorithmIndexState;
  /**
   * Build the index if it was never built and no build is in flight. Surfaces
   * call this when they first become visible so opening a project does not pay
   * for an index nobody asked to see.
   */
  ensure(): Promise<void>;
  reload(): Promise<void>;
}

export const AlgorithmIndexKey: InjectionKey<AlgorithmIndexApi> =
  Symbol("algorithm-index");

export function useSharedAlgorithmIndex(
  workspace: WorkspaceApi,
  bridge: Bridge,
): AlgorithmIndexApi {
  return inject(AlgorithmIndexKey, null) ?? useAlgorithmIndex(workspace, bridge);
}

export function useAlgorithmIndex(
  workspace: WorkspaceApi,
  bridge: Bridge,
): AlgorithmIndexApi {
  const state = reactive<AlgorithmIndexState>({
    loading: false,
    error: null,
    index: null,
  });
  let generation = 0;
  let requested = false;
  let pending: Promise<void> | null = null;

  async function build() {
    const tree = workspace.state.tree;
    if (!tree) {
      generation += 1;
      state.index = null;
      state.error = null;
      state.loading = false;
      return;
    }
    const current = generation + 1;
    generation = current;
    state.loading = true;
    state.error = null;
    try {
      const index = await buildAlgorithmIndex(
        {
          entries: tree.entries,
          readFile: (path) =>
            bridge.readProjectFile(path).then((file) => file.content),
        },
        { codeRoots: workspace.state.project?.codeRoots },
      );
      if (generation === current) {
        state.index = index;
      }
    } catch (cause) {
      if (generation === current) {
        state.error = errorMessage(cause);
      }
    } finally {
      if (generation === current) {
        state.loading = false;
      }
    }
  }

  function reload(): Promise<void> {
    requested = true;
    const tracked = build().finally(() => {
      if (pending === tracked) {
        pending = null;
      }
    });
    pending = tracked;
    return tracked;
  }

  function ensure(): Promise<void> {
    if (pending) {
      return pending;
    }
    if (requested && (state.index || state.error)) {
      return Promise.resolve();
    }
    return reload();
  }

  watch(
    () => [workspace.state.project?.root, workspace.state.tree],
    () => {
      // Once a surface has asked for the index, keep it current when the tree
      // or project changes, as it did when the build started on mount.
      if (requested) {
        void reload();
      }
    },
  );

  return { state, reload, ensure };
}
