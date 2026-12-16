import { readonly, ref, shallowRef, watch, type InjectionKey, type Ref } from "vue";
import type { HistoryControls } from "./useReadingHistory";
import type { WorkspaceApi } from "./useWorkspace";
import type { CodeSelection } from "../lib/types";

export type CodeJump = {path:string;line:number;selection?:CodeSelection};

export type PrimaryView = "workspace" | "algorithms" | "experiments" | "docs";

export interface NavigationApi {
  history?: Ref<HistoryControls | null>;
  view: Readonly<Ref<PrimaryView>>;
  algorithmId: Readonly<Ref<string | null>>;
  readingTarget: Readonly<Ref<{ pane: "theory" | "code" } | null>>;
  /** Whether the project navigation column is currently visible. */
  navigationVisible: Readonly<Ref<boolean>>;
  setNavigationVisible(visible: boolean): void;
  navigate(view: PrimaryView): void;
  openAlgorithm(id: string): void;
  selectAlgorithm(id: string | null): void;
  openCode(path: string, line?: number, selection?: CodeSelection): void;
  codeJump: Readonly<Ref<CodeJump | null>>;
  consumeCodeJump(): void;
  openTheory(path: string): void;
  openExperiment(path: string): void;
}

export const NavigationKey: InjectionKey<NavigationApi> = Symbol("navigation");

export function createNavigation(workspace: WorkspaceApi): NavigationApi {
  const view = ref<PrimaryView>("workspace");
  const algorithmId = ref<string | null>(null);
  const readingTarget = ref<{ pane: "theory" | "code" } | null>(null);
  const navigationVisible = ref(false);
  const history = shallowRef<HistoryControls | null>(null);
  const codeJump = ref<CodeJump | null>(null);
  // A slow read or a deferred editor import may outlive a tab or project.
  // A later visit to the same filename must not replay an abandoned jump.
  watch(
    [() => workspace.state?.project?.root, () => workspace.state?.selectedPath, () => workspace.state?.fileError, view],
    ([root, path, error, current], [priorRoot]) => {
      if (root !== priorRoot || current !== "workspace" || error || codeJump.value?.path !== path) {
        codeJump.value = null;
      }
    },
    { flush: "sync" },
  );
  return {
    history,
    view: readonly(view),
    algorithmId: readonly(algorithmId),
    readingTarget: readonly(readingTarget),
    navigationVisible: readonly(navigationVisible),
    setNavigationVisible(visible) {
      navigationVisible.value = visible;
    },
    navigate(next) {
      view.value = next;
    },
    openAlgorithm(id) {
      algorithmId.value = id;
      view.value = "algorithms";
    },
    selectAlgorithm(id) {
      algorithmId.value = id;
    },
    openCode(path, line, selection) {
      if (line || workspace.state?.selectedPath !== path) history.value?.remember();
      codeJump.value = null;
      readingTarget.value = { pane: "code" };
      workspace.selectCode(path);
      view.value = "workspace";
      if (line !== undefined && Number.isSafeInteger(line) && line > 0) {
        codeJump.value = selection?.path===path?{path,line,selection}:{path,line};
      }
    },
    codeJump: readonly(codeJump),
    consumeCodeJump() {
      codeJump.value = null;
    },
    openTheory(path) {
      if (workspace.state?.theoryPath !== path) history.value?.remember();
      codeJump.value = null;
      readingTarget.value = { pane: "theory" };
      workspace.selectTheory(path);
      view.value = "workspace";
    },
    openExperiment(path) {
      workspace.selectExperiment(path);
      view.value = "experiments";
    },
  };
}
