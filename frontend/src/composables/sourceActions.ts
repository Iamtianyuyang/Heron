import type { InjectionKey } from "vue";

export const ProjectSearchKey: InjectionKey<() => void> = Symbol("open-project-search");

export const SourceActionsKey: InjectionKey<{
  browse: () => void;
  create: () => void;
}> = Symbol("source-actions");

export const PaperRepositoryKey: InjectionKey<(path:string,purpose?:"cards"|"repositories") => void> = Symbol("paper-repositories");
