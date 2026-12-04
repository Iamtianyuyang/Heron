import { readonly, ref, type InjectionKey, type Ref } from "vue";
import type { WorkspaceApi } from "./useWorkspace";

export type PrimaryView = "workspace" | "algorithms" | "experiments" | "docs";

export interface NavigationApi {
  view: Readonly<Ref<PrimaryView>>;
  algorithmId: Readonly<Ref<string | null>>;
  readingTarget: Readonly<Ref<{ pane: "theory" | "code" } | null>>;
  /** Whether the project navigation column is currently visible. */
  navigationVisible: Readonly<Ref<boolean>>;
  setNavigationVisible(visible: boolean): void;
  navigate(view: PrimaryView): void;
  openAlgorithm(id: string): void;
  selectAlgorithm(id: string | null): void;
  openCode(path: string, line?: number): void;
  codeJump: Readonly<Ref<{ path: string; line: number } | null>>;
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
  const codeJump = ref<{ path: string; line: number } | null>(null);
  return {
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
    openCode(path, line) {
      readingTarget.value = { pane: "code" };
      workspace.selectCode(path);
      view.value = "workspace";
      if (line !== undefined && line > 0) {
        codeJump.value = { path, line };
      }
    },
    codeJump: readonly(codeJump),
    consumeCodeJump() {
      codeJump.value = null;
    },
    openTheory(path) {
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
