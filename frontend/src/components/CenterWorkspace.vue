<script setup lang="ts">
import { inject } from "vue";
import { NavigationKey } from "../composables/useNavigation";
import AlgorithmsView from "./AlgorithmsView.vue";
import OutputDrawer from "./OutputDrawer.vue";
import SourcePanel from "../panels/SourcePanel.vue";
import TheoryPanel from "../panels/TheoryPanel.vue";
import ExperimentsPanel from "../panels/ExperimentsPanel.vue";

const navigation = inject(NavigationKey)!;
const { view } = navigation;
</script>

<template>
  <div class="center-workspace">
    <div class="center-view-body">
      <KeepAlive>
        <SourcePanel v-if="view === 'workspace'" />
        <AlgorithmsView v-else-if="view === 'algorithms'" />
        <ExperimentsPanel v-else-if="view === 'experiments'" />
        <TheoryPanel v-else />
      </KeepAlive>
    </div>
    <OutputDrawer />
  </div>
</template>
