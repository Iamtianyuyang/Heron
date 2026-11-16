import { readonly, ref, type InjectionKey, type Ref } from "vue";
import type { WorkspaceApi } from "./useWorkspace";

export type PrimaryView = "workspace" | "algorithms" | "experiments" | "docs";

export interface NavigationApi {
  view: Readonly<Ref<PrimaryView>>;
  navigate(view: PrimaryView): void;
  openCode(path: string): void;
  openTheory(path: string): void;
  openExperiment(path: string): void;
}

export const NavigationKey: InjectionKey<NavigationApi> = Symbol("navigation");

export function createNavigation(workspace: WorkspaceApi): NavigationApi {
  const view = ref<PrimaryView>("workspace");
  return {
    view: readonly(view),
    navigate(next) {
      view.value = next;
    },
    openCode(path) {
      workspace.selectCode(path);
      view.value = "workspace";
    },
    openTheory(path) {
      workspace.selectTheory(path);
      view.value = "docs";
    },
    openExperiment(path) {
      workspace.selectExperiment(path);
      view.value = "experiments";
    },
  };
}
