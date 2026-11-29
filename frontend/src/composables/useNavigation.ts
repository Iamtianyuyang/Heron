import { readonly, ref, type InjectionKey, type Ref } from "vue";
import type { WorkspaceApi } from "./useWorkspace";

export type PrimaryView = "workspace" | "algorithms" | "experiments" | "docs";

export interface NavigationApi {
  view: Readonly<Ref<PrimaryView>>;
  algorithmId: Readonly<Ref<string | null>>;
  navigate(view: PrimaryView): void;
  openAlgorithm(id: string): void;
  selectAlgorithm(id: string | null): void;
  openCode(path: string): void;
  openTheory(path: string): void;
  openExperiment(path: string): void;
}

export const NavigationKey: InjectionKey<NavigationApi> = Symbol("navigation");

export function createNavigation(workspace: WorkspaceApi): NavigationApi {
  const view = ref<PrimaryView>("workspace");
  const algorithmId = ref<string | null>(null);
  return {
    view: readonly(view),
    algorithmId: readonly(algorithmId),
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
    openCode(path) {
      workspace.selectCode(path);
      view.value = "workspace";
    },
    openTheory(path) {
      workspace.selectTheory(path);
      view.value = "workspace";
    },
    openExperiment(path) {
      workspace.selectExperiment(path);
      view.value = "experiments";
    },
  };
}
