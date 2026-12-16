<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from "vue";
import { checkVersions,repoKey,statusText,type RepoVersion,type UpstreamCheck } from "../lib/repositoryVersions";
import type { Bridge } from "../lib/types";

const props=defineProps<{bridge:Bridge;busy:boolean;versions:RepoVersion[];wanted:string[]}>();
const emit=defineEmits<{run:[action:()=>Promise<void>];preview:[url:string]}>();
const results=shallowRef<UpstreamCheck[]>([]);
const running=ref(false);
const cancelled=ref(false);
const batch=computed(()=>props.versions.filter(v=>props.wanted.includes(repoKey(v))));
function stop(){
  cancelled.value=true;
}
watch(()=>props.versions,()=>{stop();results.value=[];});
onBeforeUnmount(stop);
async function inspect(){
  const selected=batch.value;
  if(!selected.length || running.value)return;
  results.value=[];
  running.value=true;
  cancelled.value=false;
  try {
    await checkVersions(props.bridge,selected,()=>!cancelled.value,rows=>{results.value=rows;});
  } finally {running.value=false;}
}
const kind:Record<string,string>={added:"新增",modified:"修改",removed:"移除",renamed:"改名",copied:"复制",changed:"改动",unchanged:"未改"};
</script>
<template>
  <details class="version-checks">
    <summary>检查上游更新</summary>
    <p>向 GitHub 查询上方勾选的公开仓库、分支和提交。未指定分支时比较默认分支。当前项目不会被修改。</p>
    <button class="repro-button" v-if="running" :disabled="cancelled" @click="stop">停止后续查询</button>
    <button class="repro-button" v-else :disabled="busy||!batch.length" @click="emit('run',inspect)">联网检查所选版本（{{batch.length}}）</button>
    <p v-if="!batch.length&&!results.length">请先勾选要对比的仓库版本。</p>
    <div v-for="r in results" :key="r.key" class="checked">
      <strong>{{r.repo}} · {{r.branch||'默认分支'}}</strong>
      <span :title="r.revision+' → '+(r.head||'未知')">{{r.revision.slice(0,10)}} → {{r.head?.slice(0,10)||'未知'}}</span>
      <span v-if="r.error" role="alert">{{r.error}}</span>
      <span v-else-if="r.status">{{statusText[r.status]}}{{r.ahead?' · 上游新增 '+r.ahead+' 次提交':''}}{{r.behind?' · 本版本独有 '+r.behind+' 次提交':''}}</span>
      <details v-if="r.files?.length">
        <summary>上游修改了 {{r.files.length}} 份文件</summary>
        <p v-if="r.partial">最多列出前 300 份文件，列表可能不完整。</p>
        <ul>
          <li v-for="f in r.files" :key="f.filename">
            <span>{{kind[f.status]||f.status}} · +{{f.additions}} −{{f.deletions}}</span>
            {{f.previous_filename?f.previous_filename+' → ':''}}{{f.filename}}
          </li>
        </ul>
      </details>
      <small>{{new Date(r.checked).toLocaleString()}}</small>
      <button class="repro-button" v-if="r.head && r.head!==r.revision" :disabled="busy" @click="emit('preview',r.repo)">重新预览仓库</button>
    </div>
  </details>
</template>
<style scoped>
summary {cursor:pointer;color:var(--accent-strong);padding-block:var(--space-2);}
.version-checks {margin-top:var(--space-3);border-top:1px solid var(--line);}
.checked {display:grid;gap:var(--space-1);margin-block:var(--space-3);overflow-wrap:anywhere;}
.checked span,small {font-size:var(--type-meta);color:var(--muted);}
.checked button {justify-self:start;}
ul {list-style:none;padding:0;margin:0;max-height:210px;overflow:auto;}
li {padding-block:var(--space-2);border-top:1px solid var(--line);}
li span {display:block;}
</style>
