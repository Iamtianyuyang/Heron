<script setup lang="ts">
import { computed, shallowRef, watch } from "vue";
import { reproduction,type ResearchManifest } from "../lib/reproduction";
import type { Bridge, ProjectInfo } from "../lib/types";
import type { Paper } from "../lib/paperLibrary";
import { download } from "../lib/researchStore";

const props=defineProps<{bridge:Bridge;paper:Paper;project?:ProjectInfo|null;busy:boolean;flush:()=>Promise<unknown>|undefined}>();
const emit=defineEmits<{run:[action:()=>Promise<void>]}>();
const report=shallowRef<ResearchManifest>();
const scope=computed(()=>report.value?.workspace);
const versions=()=>JSON.stringify([props.paper.id,props.paper.repos,props.project?.root]);
watch(versions,()=>{report.value=undefined;});
async function inspect(){
  report.value=undefined;
  await props.flush();
  const before=versions();
  report.value=await reproduction(props.bridge,props.paper,props.project??undefined,()=>before===versions());
}
function save(){
  if(!report.value)return;
  download(new Blob([JSON.stringify(report.value,null,2)],{type:"application/json"}),"reproduction.json");
}
const verbs:Record<string,string>={added:"新增",removed:"缺少",modified:"已修改",unknown:"无基准",unchanged:"未改动"};
</script>
<template>
  <section class="reproduction">
    <button class="repro-button" :disabled="busy" @click="emit('run',inspect)">{{report?'重新核对复现清单':'预览复现清单'}}</button>
    <div v-if="report" class="manifest" aria-label="复现清单预览">
      <strong>{{report.title}}</strong>
      <span>{{report.edition||'未标注版本'}} · SHA-256 {{report.sha256.slice(0,12)}} · {{new Date(report.captured).toLocaleTimeString()}}</span>
      <span>论文库卡片 {{report.library.cards.length}} 张{{report.library.notebook?' · 已记录笔记指纹':''}}</span>
      <template v-if="scope">
        <strong>{{scope.project}}</strong>
        <span v-if="scope.revision">{{scope.branch||'固定提交'}} · {{scope.revision.slice(0,12)}}{{scope.dirty?' · 有本机修改':''}}</span>
        <span v-if="!scope.paths.length">当前项目里未找到相同内容的论文。</span>
        <span v-else>{{scope.registry.cards.length}} 张项目卡片 · {{scope.registry.links.length}} 条关联</span>
        <span v-if="scope.registry.omitted||scope.registry.warnings" role="alert">部分关联未能核对。</span>
        <details v-for="copy in scope.copies" :key="copy.path">
          <summary>{{copy.path}} · {{copy.changes==null?'缺少导入基准':copy.changes+' 处变化'}}</summary>
          <p v-if="copy.skipped">导入时跳过 {{copy.skipped}} 份文件，仅比较已导入的内容。</p>
          <p v-if="copy.changes===undefined">旧版未保存初始指纹，仅记录当前文件。</p>
          <ul>
            <li v-for="file in copy.content.filter(f=>f.state!=='unchanged')" :key="file.path">{{verbs[file.state]}} · {{file.path}}</li>
          </ul>
        </details>
        <details>
          <summary>{{scope.dependencies.length}} 份依赖声明与锁文件</summary>
          <ul><li v-for="f of scope.dependencies" :key="f.path">{{f.kind==='lock'?'锁文件':'依赖'}} · {{f.path}} · {{f.sha256.slice(0,10)}}</li></ul>
        </details>
        <details>
          <summary>{{scope.documents.length}} 份 Markdown 和引用文件</summary>
          <ul><li v-for="f of scope.documents" :key="f.path">{{f.path}} · {{f.sha256.slice(0,10)}}</li></ul>
        </details>
      </template>
      <span v-else>未打开项目，仅包含当前论文及所选版本。</span>
      <small>包含选版依据、相对路径和内容指纹。仅核对已保存文件，跳过隐藏目录和构建产物。导出的是本次预览。</small>
      <button class="repro-button" :disabled="busy" @click="save">导出复现清单</button>
    </div>
  </section>
</template>
<style scoped>
.reproduction {margin-top:var(--space-3);}
.manifest {display:grid;grid-template-columns:minmax(0,1fr);gap:var(--space-2);margin-top:var(--space-3);overflow-wrap:anywhere;}
.manifest>button {justify-self:start;}
.manifest span,small {font-size:var(--type-meta);color:var(--muted);}
summary {color:var(--accent-strong);cursor:pointer;}
ul {padding:0;list-style:none;margin:0;max-height:184px;overflow:auto;}
li {padding-block:var(--space-2);border-bottom:1px solid var(--line);}
</style>
