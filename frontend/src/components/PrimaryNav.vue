<script setup lang="ts">
import { inject } from "vue";
import { NavigationKey, type PrimaryView } from "../composables/useNavigation";

const navigation = inject(NavigationKey)!;
const { view, navigate } = navigation;

const items: Array<{ id: PrimaryView; label: string }> = [
  { id: "workspace", label: "工作台" },
  { id: "algorithms", label: "算法" },
  { id: "experiments", label: "实验" },
  { id: "docs", label: "文档" },
];
</script>

<template>
  <nav class="primary-nav" aria-label="主导航">
    <button
      v-for="item in items"
      :key="item.id"
      class="primary-nav-item"
      :class="{ 'is-active': view === item.id }"
      type="button"
      :aria-current="view === item.id ? 'page' : undefined"
      @click="navigate(item.id)"
    >
      {{ item.label }}
    </button>
  </nav>
</template>
