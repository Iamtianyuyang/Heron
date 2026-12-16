<script setup lang="ts">
import { computed, inject, nextTick, onMounted, onActivated, onBeforeUnmount, ref, watch } from "vue";
import { WorkspaceKey } from "../composables/useWorkspace";
import { BridgeKey } from "../lib/bridge";
import { asMarkdown, draftPath, paragraph, parseBlocks, saveWriting, updateSource, type Block, type Reference } from "../lib/writing";
import { digest, download, localResearch } from "../lib/researchStore";
import { revisions, type Revision } from "../lib/researchHistory";
import { readTasks, taskSources } from "../lib/researchTasks";
import { asPatch, sourceChanges } from "../lib/sourceChanges";
import {useWritingChanges,parseProjectNote} from "../composables/useWritingChanges";
import { basename } from "../lib/files";
import type { TheoryLinksView } from "../lib/types";
import MarkdownView from "./MarkdownView.vue";
import WritingFigure from "./WritingFigure.vue";
import { useWritingFigures } from "../composables/useWritingFigures";
import { figurePaths,readAssets,type Figures } from "../lib/writingAssets";
import { portableMarkdown } from "../lib/writingFormat";
import { importedSources } from "../lib/researchTransfer";
import WritingTransfer from "./WritingTransfer.vue";
import WritingSource from "./WritingSource.vue";
import type { CodeAnchor } from "../lib/types";
import { fencedCode,paneKey,restorePane,storePane,resolveExcerpt } from "../lib/writingLocation";

const props = defineProps<{ view: TheoryLinksView; hasDraft: (path: string) => boolean }>();
const emit = defineEmits<{ run: [action: () => Promise<void>]; notice: [message: string]; jump: [id: string, link?:string] }>();
const workspace = inject(WorkspaceKey)!;
const { state } = workspace;
const bridge = inject(BridgeKey)!;
const root = state.project!.root;
const key = ["writing",root];
const refs = ref<Reference[]>([]);
const title = ref("");
const path = ref("");
const base = ref<string | null>(null);
const currentTitle=computed(()=>{try{return draftPath(title.value);}catch{return "";}});
const {external,delta,check:checkExternal}=useWritingChanges(bridge,path,base);
function saveAs(){
  title.value=title.value.replace(/\.md$/i,"")+"（我的修改）";
  void nextTick(()=>document.querySelector<HTMLInputElement>(".writer input[aria-label=文档标题]")?.select());
}
async function reloadExternal(){
  if(!external.value?.valid||pending.value)return;
  fileChoice.value=path.value;
  await load();
  emit("notice","已载入磁盘上的文稿。");
}
function excerptPreview(text:string){
  return text.replace(/^[~\x60]{3,}[^\n]*\n/,"").replace(/\n[~\x60]{3,}\s*$/,"")
    .replace(/^#{1,6}\s+.*\n+/,"").replace(/^>\s?/gm,"").slice(0,120);
}
const blocks = ref<Block[]>([]);
const source = ref("");
const mode = ref("内容块");
const page = ref("卡片");
const browsing=ref(false);
const paperFile=ref("");
const codeFile=ref("");
const target=ref<{ref:Reference;link?:CodeAnchor}>();
const showing=ref<Reference>();
const sourceKind=computed(()=>page.value==="原文"?"paper":page.value==="源码"&&browsing.value?"code":null);
function chooseFile(value:string){
  target.value=undefined;
  if(page.value==="原文")paperFile.value=value;
  else codeFile.value=value;
  cache();
}
function returnTo(ref:Reference){
  const link=ref.type==="source"?props.view.file.links.find(l=>l.id===ref.id&&l.code.path===ref.path&&!l.muted&&l.review==="confirmed"):undefined;
  if(ref.type==="card"||ref.type==="quote"){
    if(!props.view.file.regions.some(c=>c.id===ref.id&&!c.muted&&c.theory.path===ref.path))emit("notice","原卡片已改变，请复核摘录。");
    else emit("jump",ref.id);
    return;
  }
  if(ref.type==="source"&&!link){emit("notice","原关联已变化，请复核摘录。");return;}
  if(ref.type==="history"||ref.type==="diff"){
    page.value="记录";
    showing.value=refs.value.find(c=>c.id===ref.id&&c.type===ref.type)??ref;
    void nextTick(()=>{if(sourceArea.value)sourceArea.value.scrollTop=0;});
    return;
  }
  const pdf=ref.excerpt?.kind==="pdf";
  if(!ref.excerpt&&!link){emit("notice","旧版摘录没有位置信息，已保留摘录。");return;}
  if(pdf?!state.theoryPaths.includes(ref.path):!state.tree?.entries.some(e=>e.path===ref.path&&e.kind==="file")){
    emit("notice","来源文件不在当前项目中。");return;
  }
  if(pdf)paperFile.value=ref.path;
  else codeFile.value=ref.path;
  browsing.value=true;
  page.value=pdf?"原文":"源码";
  target.value={ref,link:link?.code};
  cache();
}
const editing = ref("");
const {figures,dialog,previousImage,open:openFigure,accept:acceptFigure,editable:editableFigure,
  restore:restoreFigures,snapshot:assetSnapshot,duplicate}=useWritingFigures(bridge,blocks,editing,s=>emit("notice",s));
const folded = ref<string[]>([]);
const snippets = [
  {label:"二级标题",text:"## "},
  {label:"公式",text:"$$\n\\alpha_t = 1 - \\beta_t\n$$"},
  {label:"代码",text:"~~~python\n\n~~~"},
  {label:"引用",text:"> "},
  {label:"表格",text:"| 步骤 | 依据 |\n| --- | --- |\n|  |  |"},
];
const sourceArea = ref<HTMLElement>();
const documentPane=ref<HTMLElement>();
const documentKey=computed(()=>paneKey(root,path.value,"document",mode.value));
watch(documentKey,(_,old)=>storePane(documentPane.value,old),{flush:"sync"});
watch(documentKey,()=>restorePane(documentPane.value,documentKey.value),{flush:"post"});
const listKey=computed(()=>paneKey(root,path.value,"list",page.value));
watch(listKey,(_,old)=>storePane(sourceArea.value,old),{flush:"sync"});
watch([page,browsing],async()=>{
  if(page.value!=="记录")showing.value=undefined;
  await nextTick(); restorePane(sourceArea.value,listKey.value);cache();
});
watch(sourceArea,node=>restorePane(node,listKey.value),{flush:"post"});
function focusBlock(block:Block) {
  editing.value=block.id;
  folded.value=folded.value.filter(id=>id!==block.id);
  void nextTick(()=>document.querySelector<HTMLTextAreaElement>(".writer article textarea")?.focus());
}
function reorder(i:number,delta:number) {
  if (i+delta < 0 || i+delta >= blocks.value.length) return;
  const [b] = blocks.value.splice(i,1);
  blocks.value.splice(i+delta,0,b);
}
function toggleBlock(b:Block) {
  if(folded.value.includes(b.id)) folded.value=folded.value.filter(id=>id!==b.id);
  else folded.value.push(b.id);
}
const fileChoice = ref("");
const ready = ref(false);
let timer = 0;
const paths = computed(() => state.theoryPaths.filter(p => p.startsWith("theory/") && p.endsWith(".md")));
const latest = (b:Block) => refs.value.find(r => r.id === b.ref?.id && r.type === b.ref?.type && r.path === b.ref?.path);
const sources = computed(() => refs.value.filter(r => page.value === "卡片" ? ["card","quote"].includes(r.type) :
  page.value === "源码" ? ["source","selection"].includes(r.type) : ["history","diff"].includes(r.type)));
const changed = (b: Block) => updateSource(b,latest(b));
const raw = computed(() => asMarkdown(blocks.value,true));
const pending = ref(false);
let moving: Block | undefined;
let inserting: Reference | undefined;
function insert(text:string, reference?:Reference, index = blocks.value.length) {
  const block = paragraph(text,reference);
  blocks.value.splice(index,0,block);
  if (reference) editing.value="";
  else focusBlock(block);
}
function drop(index:number) {
  if (moving) {
    const old = blocks.value.indexOf(moving);
    if (old >= 0) {
      blocks.value.splice(old,1);
      blocks.value.splice(index - Number(old < index),0,moving);
    }
  } else if (inserting) insert(inserting.text,inserting,index);
  moving = inserting = undefined;
}
function accept(b: Block) {
  const current = latest(b);
  if (current) { b.ref = current; b.text = current.text; }
}
function changeMode(next:string) {
  const wasPending = pending.value;
  if (mode.value === "Markdown") {
    try { blocks.value = parseBlocks(source.value,blocks.value); }
    catch { emit("notice","标记不完整，请保留每处引用的唯一标记。"); return; }
  }
  if (next === "Markdown") source.value = asMarkdown(blocks.value);
  mode.value = next;
  pending.value=wasPending;
}
function cache() {
  clearTimeout(timer);
  if (!ready.value) return;
  let assets:Figures|undefined;
  try{assets=pending.value?assetSnapshot((mode.value==="Markdown"?source.value+"\n":"")+raw.value):undefined;}
  catch{emit("notice","图片超过本机草稿容量，请及时分篇保存。");return;}
  void localResearch.put("writing",key,{title:title.value,path:path.value,base:base.value,
    blocks:blocks.value,source:source.value,mode:mode.value,pending:pending.value,
    pane:{page:page.value,paper:paperFile.value,code:codeFile.value,browsing:browsing.value},
    figures:assets})
    .catch(() => emit("notice","本机无法缓存，请及时保存到项目。"));
}
watch([blocks,source,mode,title],() => {
  if (!ready.value) return;
  pending.value = true;
  clearTimeout(timer);
  timer = window.setTimeout(cache,350);
},{deep:true,flush:"sync"});
onBeforeUnmount(()=>{storePane(documentPane.value,documentKey.value);storePane(sourceArea.value,listKey.value);cache();});

function historySources(row: Revision): Reference[] {
  if (row.status !== "saved") return [];
  const name = basename(row.path) + " · " + new Date(row.date).toLocaleString();
  const data = { id:row.id,path:row.path,version:row.date };
  if (row.kind === "snapshot") return [{...data,title:name,type:"history",text:[row.reason,row.conclusion,row.next].filter(Boolean).join("\n\n")}];
  const patch=asPatch(sourceChanges(row.before,row.after));
  return [{...data,title:name,type:"diff",text:fencedCode(patch)}];
}
async function gather() {
  const list:Reference[] = [];
  const files = new Map<string,string>();
  for (const c of props.view.file.regions.filter(c => !c.muted)) {
    const meta = { id:c.id,path:c.theory.path,version:c.updatedAt };
    list.push({...meta,type:"card",title:c.label,text:"## " + c.label + "\n\n" + c.summary});
    list.push({...meta,type:"quote",title:"原文 · " + c.label,text:"> " + c.theory.start.text.replaceAll("\n","\n> ")});
  }
  for (const l of props.view.file.links.filter(l => !l.muted && l.review === "confirmed")) {
    if (!files.has(l.code.path)) files.set(l.code.path,await bridge.readProjectFile(l.code.path).then(f => f.content).catch(() => ""));
    const text=(files.get(l.code.path)??"").replace(/\r\n?/g,"\n");
    const at=resolveExcerpt(text,undefined,l.code);
    const snippet=at?text.slice(at.start,at.end):"";
    if (snippet) list.push({ type:"source", id:l.id, path:l.code.path, title:basename(l.code.path)+" · L"+l.code.start,
      text:fencedCode(snippet), version:await digest(new TextEncoder().encode(snippet).buffer) });
  }
  const selection = state.codeSelection;
  if (selection?.text) list.push({type:"selection",id:selection.path+"#"+selection.startLine,path:selection.path,title:"当前选区",text:"~~~\n"+selection.text+"\n~~~",version:"selection"});
  list.push(...taskSources(await readTasks(root)),...(await revisions(root)).flatMap(historySources));
  refs.value = [...list,...await importedSources(root)];
}
function addArchive(sources:Reference[]){
  refs.value=[...sources,...refs.value.filter(r=>!r.id.startsWith("archive/"))];
  page.value="记录";
  showing.value=undefined;
  void nextTick(()=>{if(sourceArea.value)sourceArea.value.scrollTop=0;});
}
function applyUpdates() {
  for (const b of blocks.value) if (changed(b) === "sync") accept(b);
}
onMounted(() => emit("run",async () => {
  const draft = await localResearch.get<{title:string;path:string;base:string|null;blocks:Block[];source:string;mode:string;pending:boolean;figures?:Figures;pane?:{page:string;paper:string;code:string;browsing:boolean}}>("writing",key);
  if (draft) {
    title.value=draft.title;path.value=draft.path;base.value=draft.base;blocks.value=draft.blocks;
    source.value=draft.source;mode.value=draft.mode;pending.value=draft.pending;
    fileChoice.value=path.value;
    if(draft.pane&&["卡片","原文","源码","记录"].includes(draft.pane.page)){
      page.value=draft.pane.page;paperFile.value=draft.pane.paper;codeFile.value=draft.pane.code;browsing.value=draft.pane.browsing;
    }
    await restoreFigures(source.value+"\n"+raw.value,draft.figures);
  }
  ready.value=true;
  await gather();
  if (mode.value !== "Markdown") applyUpdates();
  await nextTick();restorePane(sourceArea.value,listKey.value);restorePane(documentPane.value,documentKey.value);
}));
onActivated(()=>{
  if(ready.value) emit("run",async()=>{
    await gather();
    if(mode.value!=="Markdown")applyUpdates();
  });
});
async function load() {
  if (pending.value) throw new Error("请先保存当前草稿。");
  const file = fileChoice.value;
  if (!file) {
    title.value=path.value=source.value="";base.value=null;blocks.value=[];mode.value="内容块";pending.value=false;figures.value={};cache();return;
  }
  const content = (await bridge.readProjectFile(file)).content;
  const parsed=await parseProjectNote(bridge,file,content,file===path.value?base.value:null);
  await restoreFigures(content);
  path.value=file;title.value=basename(file).replace(/\.md$/i,"");base.value=content;
  blocks.value=parsed;mode.value="内容块";source.value="";pending.value=false;applyUpdates();cache();
}
async function save() {
  const file = draftPath(title.value);
  const local=mode.value==="Markdown"?parseBlocks(source.value,blocks.value):blocks.value;
  const parsed=JSON.parse(JSON.stringify(local)) as Block[];
  if (!parsed.length) throw new Error("请先添加内容。");
  if (props.hasDraft(file)) throw new Error("源码编辑器还有未保存的修改。");
  const own = file === path.value;
  if(own&&external.value)throw new Error("磁盘文件已更改，未覆盖。请先核对或另存。");
  const saved = await saveWriting(bridge,root,file,own ? base.value : null,parsed,figures.value);
  path.value=file;base.value=saved;blocks.value=parsed;pending.value=false;fileChoice.value=file;
  figures.value=assetSnapshot(saved);
  cache();
  await workspace.refresh({throwOnError:true});
  emit("notice","已保存 " + file + " 和独立的引用信息。");
}
async function clean() {
  const parsed = mode.value === "Markdown" ? parseBlocks(source.value,blocks.value) : blocks.value;
  const text=await portableMarkdown(bridge,asMarkdown(parsed,true),figures.value);
  download(new Blob([text],{type:"text/markdown"}),basename(draftPath(title.value)));
}
async function bundle() {
  const files:Record<string,unknown> = Object.create(null);
  const needed = new Set(props.view.file.regions.map(c=>c.theory.path));
  for (const l of props.view.file.links) needed.add(l.code.path);
  for (const b of blocks.value) if (b.ref?.path) needed.add(b.ref.path);
  for (const p of needed) {
    if (p.toLowerCase().endsWith(".pdf")) {
      if (!bridge.readProjectBinaryFile) throw new Error("无法读取论文原文。");
      files[p]=(await bridge.readProjectBinaryFile(p)).base64;
    } else files[p]=(await bridge.readProjectFile(p)).content;
  }
  const markdown=asMarkdown(blocks.value);
  const {assets,issues}=await readAssets(bridge,figurePaths(markdown),figures.value);
  if(issues.length)throw new Error("无法读取全部图片，已停止导出。");
  const data = {version:1,title:title.value,markdown,blocks:blocks.value,assets,
    registry:props.view.file,files,pdfEncoding:"base64",history:(await revisions(root)).map(r=>({...r,group:r.group?{...r.group,agent:undefined}:undefined})),tasks:(await readTasks(root))?.items,goals:await localResearch.get("study",["goals",root])};
  download(new Blob([JSON.stringify(data,null,2)],{type:"application/json"}),"heron-research.json");
}
</script>
<template>
  <section class="study-grid writer" @keydown.ctrl.s.stop.prevent="!dialog&&emit('run',save)" @keydown.meta.s.stop.prevent="!dialog&&emit('run',save)">
    <aside>
      <div class="study-row">
        <button v-for="n in ['卡片','原文','源码','记录']" :key="n" :aria-pressed="page===n" @click="page=n">{{ n }}</button>
      </div>
      <div v-if="page==='源码'" class="study-row choose-code">
        <button :aria-pressed="!browsing" @click="browsing=false">已关联片段</button>
        <button :aria-pressed="browsing" @click="browsing=true">浏览源码</button>
      </div>
      <WritingSource v-if="sourceKind" :key="sourceKind" :kind="sourceKind" :doc="path"
        :path="sourceKind==='paper'?paperFile:codeFile" :enabled="mode==='内容块'" :target="target"
        @choose="chooseFile" @insert="insert($event.text,$event)" @drag="inserting=$event" @notice="emit('notice',$event)" />
      <div v-else ref="sourceArea" class="writer-sources" @scroll.passive="storePane(sourceArea,listKey)">
        <div v-if="showing" class="record-source">
          <button @click="showing=undefined">← 返回记录</button>
          <h3>{{showing.title}}</h3>
          <p>{{showing.version}}</p>
          <MarkdownView :source="showing.text" :figures="figures" @click.prevent />
        </div>
        <p>点击或拖到右侧插入引用。</p>
        <button v-for="r in sources" :key="r.type+r.id" class="study-item" draggable="true" :disabled="mode!=='内容块'"
          @dragstart="inserting=r" @dragend="inserting=undefined" @click="insert(r.text,r)">
          {{ r.title }}<small>{{ excerptPreview(r.text) }}</small>
        </button>
      </div>
    </aside>
    <section class="document-pane">
      <header class="document-actions">
        <div class="study-row">
          <select v-model="fileChoice" aria-label="选择文档"><option value="">新建文档</option><option v-for="f in paths" :key="f" :value="f">{{ basename(f) }}</option></select>
          <button :disabled="pending" @click="emit('run',load)">打开</button>
          <input v-model="title" aria-label="文档标题" placeholder="文档标题">
          <button class="primary-button" :disabled="!!external&&currentTitle===path" title="保存到项目 (Ctrl+S)" @click="emit('run',save)">保存到项目</button>
        </div>
        <div class="study-row">
          <button v-for="m in ['内容块','Markdown','预览']" :key="m" :aria-pressed="mode===m" @click="changeMode(m)">{{ m }}</button>
          <button @click="emit('run',async () => clean())">导出纯文本 Markdown</button>
          <WritingTransfer v-if="mode!=='Markdown'" :root="root" :view="view" :doc="path" :saved="base" :pending="pending"
            :has-draft="hasDraft" @run="emit('run',$event)" @notice="emit('notice',$event)"
            @adopt="addArchive" @json="emit('run',bundle)" />
        </div>
      </header>
      <div ref="documentPane" class="document-scroll" @scroll.passive="storePane(documentPane,documentKey)">
        <aside v-if="external" class="external-note" role="alert">
          <strong>{{external.message}}</strong>
          <p>{{pending?"你的改动已保留。请另存一份，再核对原文件。":"阅读位置和当前内容已保留。"}}</p>
          <details v-if="delta"><summary>查看外部改动</summary><pre>{{delta}}</pre></details>
          <div class="study-row">
            <button v-if="external.valid&&!pending" @click="emit('run',reloadExternal)">载入外部版本</button>
            <button @click="saveAs">换个标题另存</button>
            <button @click="checkExternal">重新检查</button>
          </div>
        </aside>
        <p v-if="pending">本机草稿 · 尚未写入项目</p>
        <textarea v-if="mode==='Markdown'" v-model="source" class="raw" rows="22" aria-label="Markdown 源码"></textarea>
        <MarkdownView v-else-if="mode==='预览'" :source="raw" :figures="figures" @click.prevent />
        <div v-else @dragover.prevent @drop.prevent="drop(blocks.length)" class="writing-blocks">
          <article v-for="(b,i) in blocks" :key="b.id" :data-writing-block="b.id" @drop.stop.prevent="drop(i)">
            <div class="study-row">
              <button draggable="true" title="拖动排序" @dragstart="moving=b" @dragend="moving=undefined">⠿ {{ i+1 }}</button>
              <button v-if="b.ref" class="source-return" :title="b.ref.path+' · '+b.ref.version"
                @click="returnTo(b.ref)">{{ b.ref.title }} ↗</button>
              <select v-if="b.ref" v-model="b.policy" aria-label="来源更新" @change="applyUpdates">
                <option value="review">逐次确认</option><option value="pin">固定版本</option><option value="sync">同步未改写内容</option>
              </select>
              <button v-if="b.ref" @click="b.ref=undefined">解除引用</button>
              <button @click="toggleBlock(b)">{{ folded.includes(b.id)?'展开':'折叠' }}</button>
              <button :disabled="i===0" aria-label="上移段落" @click="reorder(i,-1)">↑</button>
              <button :disabled="i===blocks.length-1" aria-label="下移段落" @click="reorder(i,1)">↓</button>
              <button v-if="editableFigure(b)" @click="openFigure(b.figure?.chart?'chart':'image',b)">{{b.figure?.chart?'编辑图表':'编辑图片'}}</button>
              <button @click="duplicate(b,i+1)">复制</button>
              <button @click="blocks.splice(i,1)">移出</button>
            </div>
            <p v-if="folded.includes(b.id)">{{ b.text.slice(0,60) }}…</p>
            <template v-else>
            <p v-if="b.ref && b.ref.type!=='selection' && !latest(b)">来源暂不可用，保留上次引用内容。</p>
            <blockquote v-if="changed(b)==='review'">来源已更新，当前段落仍保留。{{ latest(b)?.text }}
              <button @click="accept(b)">采用新版</button>
            </blockquote>
            <textarea v-if="editing===b.id" v-model="b.text" :rows="b.text.length>480?14:4" aria-label="编辑段落" placeholder="输入 Markdown，键入 / 插入内容" @keydown.esc.stop.prevent="editing=''" @keydown.ctrl.enter="editing=''"
              @keydown.alt.up.prevent="reorder(i,-1)" @keydown.alt.down.prevent="reorder(i,1)"></textarea>
            <div v-if="editing===b.id && b.text==='/'" class="study-row">
              <button v-for="s in snippets" :key="s.label" @click="b.text=s.text;focusBlock(b)">{{ s.label }}</button>
              <button @click="openFigure('image',b)">图片</button>
              <button @click="openFigure('chart',b)">图表</button>
            </div>
            <div tabindex="0" role="button" @keydown.enter="focusBlock(b)" @click.prevent="focusBlock(b)">
              <MarkdownView v-if="b.text" :source="b.text" :figures="figures" /><p v-else>点击输入 Markdown</p>
            </div>
            </template>
          </article>
          <div class="study-row"><button @click="insert('')">＋ 段落</button><button @click="insert('$$\nE = mc^2\n$$')">＋ 公式</button>
            <button @click="openFigure('image')">＋ 图片</button>
            <button @click="openFigure('chart')">＋ 图表</button>
          </div>
        </div>
      </div>
    </section>
    <WritingFigure v-if="dialog" :kind="dialog.kind" :prior="dialog.prior" :asset="previousImage"
      @accept="acceptFigure" @close="dialog=undefined"/>
  </section>
</template>
<style scoped>
.writer { grid-template-columns: minmax(300px,40%) minmax(0,1fr); }
.writer > aside { display: flex; flex-direction: column; }
.writer > .document-pane { display:flex; flex-direction:column; padding-block:0; min-height:0; }
.document-actions { padding-top:var(--space-3); flex:none; border-bottom:1px solid var(--line); }
.document-actions:has(.writing-transfer[open]) { max-height:56%; overflow:auto; }
.document-actions .study-row { margin:0 0 var(--space-2); }
.document-actions .study-row:first-child select { max-width:35%; }
.document-actions .study-row:first-child input { flex:1 1 80px; }
.document-actions .study-row:first-child button { flex:none; }
.writer .document-scroll { min-height:0; flex:1; overflow:auto; padding-block:var(--space-3) var(--space-5); }
.writer .document-scroll :deep(.markdown) { max-width:100%; }
.writer .document-scroll :deep(.markdown p) { max-width:86ch; }
.writer .document-scroll :deep(.markdown pre) { white-space:pre; overflow:auto; }
.writer .document-scroll article:first-child { border-top:0; padding-top:0; }
.writer .document-scroll :is([role="button"],textarea):focus-visible { outline:2px solid var(--accent); outline-offset:-2px; }
.writer .document-scroll textarea.raw { height:100%; min-height:200px; resize:none; }
.writer .external-note { background:var(--accent-soft); border-left:2px solid var(--accent); padding:var(--space-3); margin-bottom:var(--space-3); }
.external-note .study-row { margin-bottom:0; }
.external-note pre { max-height:22vh; overflow:auto; white-space:pre-wrap; }
.external-note summary { cursor:pointer; }
.writer-sources { overflow:auto; min-height:0; }
.writer .record-source { padding:var(--space-3); margin-bottom:var(--space-3); background:var(--surface); border-radius:var(--radius-group); }
.writer .source-return { max-width:min(310px,72%); overflow:hidden; white-space:nowrap; text-overflow:ellipsis; }
.writer .choose-code { font-size:var(--type-meta); border-bottom:1px solid var(--line); padding-bottom:var(--space-1); }
.writer-sources .study-item:disabled { opacity: 1; }
.writer-sources .study-item { border-bottom: 1px solid var(--line); }
.writer-sources .study-item small { white-space: pre-line; }
.writer textarea { width: 100%; line-height: 1.6; font-family: var(--mono); }
.writing-blocks { min-height: 60%; }
article { border-top: 1px solid var(--line); padding-block: var(--space-3); }
article [role=button] { cursor: text; }
.writer :deep(.markdown) { line-height: 1.75; overflow-wrap: anywhere; }
.writer :deep(pre) { overflow: auto; }
.writer :deep(.writing-figure) { display:block; max-width:100%; max-height:45vh; margin-inline:auto; object-fit:contain; }
.writer :deep(.markdown table) { border-collapse:collapse; width:100%; font-variant-numeric:tabular-nums; }
.writer :deep(.markdown :is(th,td)) { padding:var(--space-1) var(--space-3); border-block-end:1px solid var(--line); }
.writer :deep(.markdown th) { background:var(--shell); text-align:left; }
</style>
