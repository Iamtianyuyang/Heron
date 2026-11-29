import { readonly, ref, type InjectionKey, type Ref } from "vue";

export type WorkMode = "theory" | "code";

export interface WorkModeApi {
  mode: Readonly<Ref<WorkMode>>;
  set(mode: WorkMode): void;
}

export const WorkModeKey: InjectionKey<WorkModeApi> = Symbol("work-mode");

export function useWorkMode(): WorkModeApi {
  const mode = ref<WorkMode>("theory");
  return {
    mode: readonly(mode),
    set(next) {
      mode.value = next;
    },
  };
}
