<script setup lang="ts">
import { computed,ref,watch } from "vue";
import "katex/dist/katex.min.css";
import { renderMarkdown,renderWriting } from "../lib/markdown";
import { fillImages,type Figures } from "../lib/writingAssets";

const props = defineProps<{ source: string;figures?:Figures }>();
const container=ref<HTMLElement>();
const html = computed(() => props.figures ? renderWriting(props.source) : renderMarkdown(props.source));
watch([container,html,()=>props.figures],()=>{
  if(container.value&&props.figures)fillImages(container.value,props.figures);
},{flush:"post"});
</script>

<template>
  <div ref="container" class="markdown" v-html="html" />
</template>
