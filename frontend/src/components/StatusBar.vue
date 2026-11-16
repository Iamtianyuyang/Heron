<script setup lang="ts">
import { computed, inject } from "vue";
import { NavigationKey } from "../composables/useNavigation";
import { WorkspaceKey } from "../composables/useWorkspace";
import StatusBarContent from "./StatusBarContent.vue";
import type { ProjectInfo } from "../lib/types";

const props = defineProps<{
  project: ProjectInfo;
  activePath: string | null;
  activeLine: number;
}>();

const workspace = inject(WorkspaceKey, null);
const navigation = inject(NavigationKey, null);

const activePath = computed(() => {
  const view = navigation?.view.value ?? "workspace";
  if (view === "docs") {
    return workspace?.state.theoryPath ?? null;
  }
  if (view === "experiments") {
    return workspace?.state.experimentPath ?? null;
  }
  if (view === "algorithms") {
    return null;
  }
  return props.activePath;
});

const showLine = computed(
  () => (navigation?.view.value ?? "workspace") === "workspace",
);
</script>

<template>
  <StatusBarContent
    :project="project"
    :active-path="activePath"
    :active-line="activeLine"
    :show-line="showLine"
  />
</template>
