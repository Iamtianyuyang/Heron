<script setup lang="ts">
import { computed, inject, onMounted } from "vue";
import { NavigationKey } from "../composables/useNavigation";
import { WorkspaceKey } from "../composables/useWorkspace";
import AlgorithmsSurface from "../features/algorithms/AlgorithmsSurface.vue";
import { useSharedAlgorithmIndex } from "../features/algorithms/useAlgorithmIndex";
import { BridgeKey } from "../lib/bridge";

const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const bridge = inject(BridgeKey)!;
const index = useSharedAlgorithmIndex(workspace, bridge);
const selectedId = computed(() => navigation.algorithmId.value);

// The index is built when this surface is first opened, not when the project
// opens; the component only mounts while the 算法 view is active.
onMounted(() => {
  void index.ensure();
});

function select(id: string) {
  navigation.selectAlgorithm(id);
}

function openSource(path: string) {
  navigation.openCode(path);
}

function openTheory(path: string) {
  navigation.openTheory(path);
}

function openValidation(path: string) {
  navigation.openCode(path);
}
</script>

<template>
  <AlgorithmsSurface
    :state="index.state"
    :selected-id="selectedId"
    @select="select"
    @open-source="openSource"
    @open-theory="openTheory"
    @open-validation="openValidation"
    @reload="index.reload"
  />
</template>
