<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { codeMetrics, languageFor } from "../lib/codeDisplay";
import { monaco, MONACO_THEME } from "../lib/monaco";

const props=defineProps<{path:string;text:string;first:number;from?:number;to?:number;label:string;readOnlyHint?:string;focus?:[number,number]}>();
const host=ref<HTMLElement>();
let view:monaco.editor.IStandaloneCodeEditor | undefined;
let model:monaco.editor.ITextModel | undefined;
let marks:monaco.editor.IEditorDecorationsCollection | undefined;
const lineNumber = (n:number)=>String(n+props.first-1);
function update() {
  if (!model || !view) return;
  monaco.editor.setModelLanguage(model,languageFor(props.path));
  model.setValue(props.text);
  view.updateOptions({lineNumbers:lineNumber});
  view.setScrollTop(0);
  marks?.clear();
  if(props.focus){
    const [a,b]=props.focus;
    const line=a-props.first+1,end=b-props.first+1;
    if(line>=1&&end>=line&&end<=model.getLineCount()){
      marks=view.createDecorationsCollection([{
        range:new monaco.Range(line,1,end,model.getLineMaxColumn(end)),
        options:{className:"reference-span",isWholeLine:true}
      }]);
      view.revealLineInCenterIfOutsideViewport(line);
    }
  }else if (props.from && props.to && props.to>props.from && model.getLineCount()===1) {
    marks=view.createDecorationsCollection([{
      range:new monaco.Range(1,props.from,1,props.to),options:{inlineClassName:"compared-symbol"},
    }]);
  }
}
function resize() {
  if (host.value) view?.updateOptions(codeMetrics(host.value));
}
onMounted(()=>{
  if (!host.value) return;
  model=monaco.editor.createModel("",languageFor(props.path));
  view=monaco.editor.create(host.value,{
    model,theme:MONACO_THEME,automaticLayout:true,ariaLabel:props.label,
    readOnly:true,domReadOnly:true,readOnlyMessage:{value:props.readOnlyHint ?? "这是已保存的片段，点「打开」查看文件。"},
    fontFamily:getComputedStyle(host.value).getPropertyValue("--mono").trim() || "Consolas, monospace",
    ...codeMetrics(host.value),lineNumbers:lineNumber,lineNumbersMinChars:4,
    minimap:{enabled:false},stickyScroll:{enabled:false},wordWrap:"on",wrappingIndent:"same",
    padding:{top:12,bottom:16},scrollBeyondLastLine:false,folding:false,renderLineHighlight:"none",
    scrollbar:{verticalScrollbarSize:8,horizontalScrollbarSize:8},overviewRulerLanes:0,
    overviewRulerBorder:false,renderWhitespace:"none",guides:{indentation:false},
  });
  update();
  window.addEventListener("resize",resize);
});
watch(()=>[props.text,props.path,props.first,props.from,props.to,props.focus],update);
onBeforeUnmount(()=>{
  window.removeEventListener("resize",resize);
  marks?.clear();
  view?.dispose();
  model?.dispose();
});
</script>

<template><div class="snippet" ref="host"></div></template>

<style scoped>
.snippet { flex:1; min-height:0; min-width:0; overflow:hidden; }
.snippet :deep(.reference-span) {background: var(--accent-soft);box-shadow:inset 2px 0 var(--accent);}
.snippet :deep(.compared-symbol) { background:var(--accent-soft); outline:1px solid var(--pair-highlight); border-radius:2px; }
</style>
