<script setup lang="ts">
import { inject } from "vue";
import { NavigationKey } from "../composables/useNavigation";
import AlgorithmsView from "./AlgorithmsView.vue";
import OutputDrawer from "./OutputDrawer.vue";
import UnifiedWorkspace from "./UnifiedWorkspace.vue";
import ExperimentsPanel from "../panels/ExperimentsPanel.vue";

const navigation = inject(NavigationKey)!;
const { view } = navigation;
</script>

<template>
  <div class="center-workspace">
    <div class="center-view-body">
      <KeepAlive>
        <UnifiedWorkspace v-if="view === 'workspace' || view === 'docs'" />
        <AlgorithmsView v-else-if="view === 'algorithms'" />
        <ExperimentsPanel v-else-if="view === 'experiments'" />
      </KeepAlive>
    </div>
    <OutputDrawer />
  </div>
</template>
