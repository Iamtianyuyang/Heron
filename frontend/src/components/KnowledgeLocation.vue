<script setup lang="ts">
import {computed,inject,ref,shallowRef} from "vue";
import {BridgeKey} from "../lib/bridge";
import {activateLocation,decodeIndex,DirectoryLibrary,locations} from "../lib/knowledgeLibrary";
import {knowledgeCounts,libraryCopyPlan,transferLibrary} from "../lib/knowledgeTransfer";
import type {LibraryIndex} from "../lib/types";

const props=defineProps<{busy:boolean;reload:()=>Promise<void>}>();
const emit=defineEmits<{run:[action:()=>Promise<void>];notice:[message:string]}>();
const bridge=inject(BridgeKey)!;
const choices=locations();
const current=computed(()=>choices.recent.find(l=>l.id===choices.active));
const recent=computed(()=>choices.recent.filter(l=>l.id!==choices.active));
const name=ref("研究资料");
const local=ref(false);
const copy=ref(true);
const progress=ref("");
const preview=shallowRef<Awaited<ReturnType<typeof libraryCopyPlan>>>();
const next=shallowRef<{target:LibraryIndex;counts:ReturnType<typeof knowledgeCounts>}>();
const summary=(n:ReturnType<typeof knowledgeCounts>)=>n.papers+" 篇论文 · "+n.cards+" 张卡片 · "+n.notes+" 份笔记 · "+n.originals+" 个原路径引用";
async function inspect(){
  next.value=undefined;
  preview.value=await libraryCopyPlan();
}
async function create(){
  if(!bridge.selectKnowledgeLibrary||!name.value.trim()||copy.value&&!preview.value)return;
  const target=await bridge.selectKnowledgeLibrary(local.value?"local":"create",name.value);
  if(!target)return;
  try{
    if(copy.value&&preview.value){
      await transferLibrary(bridge,target,preview.value,(i,total)=>progress.value="正在校验原文 "+i+" / "+total);
    }else{
      await decodeIndex(target);
      activateLocation(target,choices.active);
    }
    await props.reload();
  }catch(e){
    preview.value=undefined;
    const reason=e instanceof Error?e.message:String(e);
    throw new Error(reason+" 原库仍在。新建目录可能有已复制的原文，请检查 "+target.path);
  }finally{progress.value="";}
}
async function review(id?:string){
  preview.value=undefined;
  next.value=undefined;
  const selected=id?(await new DirectoryLibrary(bridge,id).load()).record:
    await bridge.selectKnowledgeLibrary?.("open","");
  if(!selected)return;
  const catalog=await decodeIndex(selected);
  if(selected.id===choices.active){emit("notice","正在使用这个知识库。");return;}
  next.value={target:selected,counts:knowledgeCounts(catalog)};
}
async function confirm(){
  if(!next.value)return;
  const {target}=next.value;
  const {record}=await new DirectoryLibrary(bridge,target.id).load();
  if(record.version!==target.version){next.value=undefined;throw new Error("所选知识库有改动，请重新核对。");}
  activateLocation(record,choices.active);
  await props.reload();
}
async function reset(){
  activateLocation(null,choices.active);
  await props.reload();
}
</script>
<template>
  <section class="location" aria-label="知识库位置">
    <header>
      <h3>当前知识库</h3>
      <p class="current-path">{{current?.path??"默认本机库"}}</p>
      <p>切换只影响论文库。项目中的原文、卡片和连线仍能离线使用。切换到另一个库后，请重新确认卡片的共享范围。</p>
    </header>
    <div class="location-actions">
      <button :disabled="busy" @click="emit('run',()=>review())">打开已有知识库</button>
      <button v-if="current" :disabled="busy" @click="emit('run',reset)">回到默认本机库</button>
    </div>
    <div v-if="recent.length" class="recent-locations">
      <button v-for="item in recent" :key="item.id" :disabled="busy" @click="emit('run',()=>review(item.id))">{{item.path}}</button>
    </div>
    <div v-if="next" class="review-location">
      <strong>{{next.target.path}}</strong>
      <p>{{summary(next.counts)}}</p>
      <p>仅打开可信来源的目录。仅引用原路径的论文换到其他电脑时需重新定位。</p>
      <button class="primary-button" :disabled="busy" @click="emit('run',confirm)">切换到这个库</button>
      <button :disabled="busy" @click="next=undefined">取消</button>
    </div>
    <form v-else @submit.prevent>
      <h3>新建目录知识库</h3>
      <label class="name">目录名 <span>Heron-</span><input v-model="name" maxlength="60" :disabled="busy" aria-label="知识库名称"></label>
      <label><input v-model="copy" type="checkbox" :disabled="busy" @change="preview=undefined">复制当前库，保留原库</label>
      <label><input v-model="local" type="checkbox" :disabled="busy">在应用数据目录另建</label>
      <p>默认由你选择上级目录。索引与 PDF 分开存放。笔记和卡片历史会随库复制。原路径引用仍指向原文件。</p>
      <div v-if="preview && copy" class="review-location">
        <strong>{{summary(knowledgeCounts(preview.source))}}</strong>
        <p>将逐篇校验原文。指定过共享项目的卡片在新库中只对你可见，需重新授权。原库的设置保持不变。</p>
      </div>
      <div class="location-actions">
        <button v-if="copy&&!preview" :disabled="busy" @click="emit('run',inspect)">预览要复制的内容</button>
        <button v-else class="primary-button" :disabled="busy||!name.trim()" @click="emit('run',create)">
          {{local?'确认新建并切换':'选择位置并新建'}}
        </button>
        <p v-if="progress" role="status">{{progress}}</p>
      </div>
    </form>
  </section>
</template>
<style scoped>
.location { width:min(720px,100%); margin-inline:auto; overflow-wrap:anywhere; font-size:var(--type-label); }
.location h3 { margin-block:var(--space-3); font-size:var(--type-section); color:var(--ink); }
.location p { margin-block:var(--space-2); color:var(--muted); line-height:1.65; }
.location .current-path { color:var(--ink); font-weight:500; user-select:text; }
.location-actions,.location label { display:flex; align-items:center; gap:var(--space-2); flex-wrap:wrap; margin-block:var(--space-3); }
.location form { margin-top:var(--space-5); padding-top:var(--space-3); border-top:1px solid var(--line); }
.location .name input { flex:1; min-width:120px; }
.location button, .location .name input { min-height:var(--control-default); padding:var(--space-1) var(--space-3); font:inherit; border-radius:var(--radius-control); }
.location button:not(.primary-button),.location .name input { border:1px solid var(--line-strong); color:var(--body); background:var(--surface); }
.location button:not(.primary-button):hover:enabled { background:var(--accent-soft); color:var(--accent-strong); }
.location button { cursor:pointer; }
.location :is(button,input):focus-visible { outline:2px solid var(--accent); outline-offset:1px; }
.location input[type=checkbox] { width:auto; accent-color:var(--accent); }
.location .review-location { margin-block:var(--space-3); padding:var(--space-3); background:var(--accent-soft); border-radius:var(--radius-control); }
.location .recent-locations { display:grid; max-height:18vh; overflow:auto; }
.location .recent-locations button { text-align:left; overflow-wrap:anywhere; }
</style>
