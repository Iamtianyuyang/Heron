import { inject, reactive, watch, type InjectionKey } from "vue";
import type { WorkspaceApi } from "../../composables/useWorkspace";
import { errorMessage } from "../../lib/errors";
import type { Bridge } from "../../lib/types";
import { buildAlgorithmIndex } from "./index";
import type { AlgorithmIndexState } from "./model";

export interface AlgorithmIndexApi {
  state: AlgorithmIndexState;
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

  async function reload() {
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

  watch(
    () => [workspace.state.project?.root, workspace.state.tree],
    () => {
      void reload();
    },
    { immediate: true },
  );

  return { state, reload };
}
