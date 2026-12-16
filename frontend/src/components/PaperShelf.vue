<script setup lang="ts">
import { computed, inject, nextTick, onMounted, ref, shallowRef, watch } from "vue";
import LibraryBlocks from "./LibraryBlocks.vue";
import ZoteroDesk from "./ZoteroDesk.vue";
import {annotationSelection,type Row as ZoteroRow} from "../lib/zotero";
import type {OriginalPaper} from "../lib/types";
import EditionReview from "./EditionReview.vue";
import { affectedImplementations, migratedPaper, planEditions, relatedExplanations } from "../lib/editionLinks";
import { areaRect } from "../lib/blockDrawing";
import { regionTone } from "../lib/regionColors";
import { BridgeKey } from "../lib/bridge";
import { WorkspaceKey } from "../composables/useWorkspace";
import { NavigationKey } from "../composables/useNavigation";
import { errorMessage } from "../lib/errors";
import { localResearch, digest, toBase64, download } from "../lib/researchStore";
import { bibliography, libraryCard, attachCards, changedPages, type Paper } from "../lib/paperLibrary";
import { arxivNumber, fetchPaper } from "../lib/researchNetwork";
import ReproductionManifest from "./ReproductionManifest.vue";
import VersionChecks from "./VersionChecks.vue";
import {sections as versionSections} from "../lib/repositoryVersions";
import { useRepositoryShelf } from "../composables/useRepositoryShelf";
import { inspectPaper } from "../lib/inspectPaper";
import { rememberCopies,readModes,recordMode,modeFor,type Modes,type FollowMode } from "../lib/libraryCopies";
import { canShare, changeScope, cardCopy, compareCopies, replaceText, type CardCopy } from "../lib/cardSharing";
import type { TheoryLinksView, TheoryRegion } from "../lib/types";
import { saveTheoryRegistry } from "../lib/theoryRegistrySave";
import { readPdfPosition, rememberPdfPosition } from "../lib/theorySession";
import type { TheorySelection } from "../lib/theoryAnchors";
import PaperNotebook from "./PaperNotebook.vue";
import type { Definition } from "../lib/matchTable";
import { handoff, mergeTerms, publishNote, type PaperNote, type NoteCopy } from "../lib/paperNotebook";
import ProjectCopies from "./ProjectCopies.vue";
import KnowledgeLocation from "./KnowledgeLocation.vue";
import {locations,originalBytes,resetDamagedLocation} from "../lib/knowledgeLibrary";
import PdfReader from "./PdfReader.vue";

const props = defineProps<{ repositoryPaper?:string;compareCards?:boolean }>();
const emit = defineEmits<{ close: [] }>();
const workspace = inject(WorkspaceKey)!;
const navigation = inject(NavigationKey)!;
const bridge = inject(BridgeKey)!;
const dialog = ref<HTMLDialogElement>();
const input = ref<HTMLInputElement>();
const reader = ref<InstanceType<typeof PdfReader>>();
const zoom = ref<HTMLElement>();
const repositoryOnly = ref(false);
const focusedCopies = ref(false);
const notebook = ref<InstanceType<typeof PaperNotebook>>();
const notebookPending = ref(false);
const noteCopy = shallowRef<NoteCopy>();
const includeNote = ref(false);
type StartPolicy = "later" | "card" | "open";
const projectStart = ref<StartPolicy>("later");
const prompted = new Set<string>();
async function setStart(event:Event) {
  const policy = (event.target as HTMLSelectElement).value as StartPolicy;
  await perform(async () => {
    await localResearch.put("study","library-start",policy);
    projectStart.value=policy;
  });
  (event.target as HTMLSelectElement).value=projectStart.value;
}

async function projectOptions() {
  repositoryOnly.value=false;
  const paper = selected.value;
  if (!paper) return;
  await notebook.value?.flush();
  const note = await localResearch.get<PaperNote>("writing",["paper-note",paper.id]);
  noteCopy.value = note && (note.text.trim() || note.terms.length || note.title !== paper.title)
    ? await handoff(note,paper) : undefined;
  includeNote.value = false;
  mode.value = "project";
}

async function offerFirstCard(paper:Paper) {
  if (projectStart.value !== "card" || project.value || prompted.has(paper.id)) return;
  prompted.add(paper.id);
  try {
    await projectOptions();
    notice.value="首张卡片已保存。可以选择项目，或点「返回」继续读论文。";
  } catch (e) { notice.value=errorMessage(e); }
}

async function copyNotebook(copy:NoteCopy,root:string,path:string) {
  await publishNote(bridge,root,copy);
  if (copy.note.terms.length === 0) return;
  const key = ["terms",root,path];
  const existing = await localResearch.get<Definition[]>("study",key);
  const next = mergeTerms(existing ?? [],copy.note,path);
  if (next.length === existing?.length) return;
  if (!await localResearch.putIfCurrent("study",key,existing,next)) {
    throw new Error("项目词典已更新，请检查后重试。");
  }
  window.dispatchEvent(new Event("heron-dictionary-changed"));
}

const drawingBlocks = ref<InstanceType<typeof LibraryBlocks>>();
const pages = shallowRef<HTMLElement[]>([]);
const selectedCard = ref("");
const drawing = ref(false);
const visibleCards = computed(() => {
  const cards = selected.value?.cards ?? [];
  const children = new Map<string, TheoryRegion[]>();
  for (const card of cards) {
    const group = children.get(card.parentId ?? "") ?? [];
    group.push(card);
    children.set(card.parentId ?? "",group);
  }
  const rows: { card:TheoryRegion; depth:number }[] = [];
  const stack = (children.get("") ?? []).slice().reverse().map(card => ({card,depth:0}));
  const seen = new Set<string>();
  while (stack.length) {
    const row = stack.pop()!;
    if (seen.has(row.card.id)) continue;
    seen.add(row.card.id);
    rows.push(row);
    for (const card of (children.get(row.card.id) ?? []).slice().reverse()) stack.push({card,depth:row.depth+1});
  }
  return [...rows,...cards.filter(card=>!seen.has(card.id)).map(card=>({card,depth:0}))];
});
function pickCard(id:string) {
  selectedCard.value=id;
  reader.value?.setSelectedRegion(id || null);
  if (id) void nextTick(() => dialog.value?.querySelector(".library-row.is-current")?.scrollIntoView({block:"nearest"}));
}
function locateCard(card:TheoryRegion) {
  pickCard(card.id);
  const area=card.theory.area;
  if (!area) { void reader.value?.scrollToQuote(card.theory.start); return; }
  if (area.digest !== selected.value?.id) { notice.value="论文版本已变化，无法直接定位原框。"; return; }
  const page=pages.value[area.page-1];
  if (!page) return;
  const y=areaRect(area,page.getBoundingClientRect()).top-page.getBoundingClientRect().top;
  reader.value?.scrollToPageNumber(area.page,Math.max(0,y-96));
}
async function storeBlocks(before:TheoryRegion[], cards:TheoryRegion[]) {
  const paper=selected.value;
  if (!paper || busy.value || before !== paper.cards) throw new Error("原文卡片已更新，请重新框选。");
  busy.value=true;
  try {
    await save({...paper,cards});
    paper.cards=cards;
    if (!before.length && cards.length) await offerFirstCard(paper);
    comparison.value=undefined;
    resolving.value="";
  } finally {busy.value=false;}
}
const library = ref<Paper[]>([]);
const managing=ref(false);
const connecting=ref(false);
const selected = ref<Paper>();
async function referenceDocument(chosen:OriginalPaper) {
  const existing=library.value.find(p=>p.id===chosen.digest);
  if(existing)return existing;
  const bytes=await originalBytes(bridge,chosen.id,chosen.digest);
  const {paper}=await inspectPaper(bytes,chosen.digest,chosen.name);
  paper.original=chosen.id;
  paper.unopened=true;
  await localResearch.addPaper(paper.id,paper,bytes);
  library.value.unshift(paper);
  return library.value[0];
}
const incoming=shallowRef<{id:string;row:ZoteroRow}>();
const privateDraft=ref(false);
async function pinAnnotation(paper:Paper,row:ZoteroRow){
  if(!row.quote||row.kind!=="annotation")throw new Error("这条批注没有引文。");
  incoming.value={id:paper.id,row};
  try{await openLinked(paper);}
  catch(error){incoming.value=undefined;throw error;}
}
watch(()=>[reader.value?.textReady,reader.value?.documentDigest,selected.value?.id,connecting.value],()=>{
  const value=incoming.value;
  if(!value||connecting.value||!reader.value?.textReady||reader.value.documentDigest!==value.id||selected.value?.id!==value.id)return;
  incoming.value=undefined;
  const root=pages.value[0]?.parentElement;
  const hit=root&&annotationSelection(root,value.row.quote!);
  if(!hit){
    notice.value="批注引文未能唯一定位。请在论文里手动选择原文，未自动贴卡。";
    return;
  }
  draft.value=hit.anchor;
  label.value=hit.anchor.quote.text.slice(0,36);
  summary.value=(value.row.text??"").length<=1200?value.row.text??"":"";
  privateDraft.value=true;
  notice.value="请核对引文与评论。保存后默认只留在本机论文库。"+((value.row.text??"").length>1200?"评论超过 1200 字，请自行精简。":"");
  void nextTick(()=>hit.range.startContainer.parentElement?.scrollIntoView({block:"center"}));
},{flush:"post"});
async function openLinked(paper:Paper){
  await open(paper);
  connecting.value=false;
}
function toggleZotero(){
  if(busy.value||notebookPending.value)return;
  connecting.value=!connecting.value;
  mode.value="notes";notice.value="";
  selection.value=null;
}
const damagedLocation=ref(false);
async function recoverLocation(){
  resetDamagedLocation();
  damagedLocation.value=false;
  await locationChanged();
}
const currentLibrary=ref("");
function locationName(){
  const c=locations();
  const selected=c.recent.find(v=>v.id===c.active);
  currentLibrary.value=selected?selected.path:"默认本机库";
}
async function locationChanged(){
  library.value=[];
  search.value="";
  starred.value=false;
  locationName();
  library.value=await localResearch.list<Paper>("library");
  managing.value=false;
  notice.value="已切换知识库。项目内已有的原文和笔记保持不变。";
}
async function selectOriginal(previous?:Paper){
  if(!bridge.selectOriginalPdf)throw new Error("请在桌面应用中选择原文。");
  const chosen=await bridge.selectOriginalPdf(previous?.id??null);
  if(!chosen)return;
  const bytes=await originalBytes(bridge,chosen.id,chosen.digest);
  if(previous){
    if(chosen.digest!==previous.id)throw new Error("请选择同一版本的原文。");
    await save({...previous,name:chosen.name,original:chosen.id});
    notice.value="已重新定位原文。";
    return;
  }
  const existing=library.value.find(p=>p.id===chosen.digest);
  if(existing){
    notice.value="这篇论文已有记录，保留现有卡片和存储方式。";
    return;
  }
  const {paper}=await inspectPaper(bytes,chosen.digest,chosen.name);
  paper.original=chosen.id;
  paper.unopened=true;
  await localResearch.addPaper(paper.id,paper,bytes);
  library.value.unshift(paper);
  await open(library.value[0]);
}
const details = ref<Paper>();
const content = shallowRef("");
const notice = ref("");
const busy = ref(false);
const search = ref("");
const starred = ref(false);
const selection = ref<TheorySelection | null>(null);
const draft = ref<TheorySelection>();
const label = ref("");
const summary = ref("");
const projectName = ref("");
const address = ref("");
const percent = ref(0);
const { repository, remote, role, rationale, chosenCommit, chosenRef, versions, keywords, results, pending, outcomes,
  pages:versionPages,frameworks,pageVersions,selectLatest,
  inspectRepo, rememberRepo, clearRepository, resetRepositories, searchRepositories, selectVersion, importRepos, keyFor
}=useRepositoryShelf(bridge,workspace,selected,notice);
async function fromLink() {
  const id = arxivNumber(address.value);
  if (!id) { notice.value = "请检查 arXiv 编号或链接。"; return; }
  let file:File | undefined;
  await perform(async () => {
    percent.value=0;
    file=await fetchPaper(bridge,id,value => {percent.value=value;});
  });
  percent.value=0;
  if (file) await ingest([file]);
}
const copyCards = ref<string[]>([]);
const defaultMode=ref<FollowMode>("follow");
const followModes=shallowRef<Modes>();
const linkedCopies=shallowRef<string[]>([]);
const libraryDiff=ref<HTMLDetailsElement>();
async function changeFollow(id:string,event:Event){
  const choice=(event.target as HTMLSelectElement);
  const value=choice.value;
  choice.value=modeFor(followModes.value,id);
  const p=selected.value,root=project.value?.root;
  if(!p||!root||!allowed(p,id)||!["pin","review","follow"].includes(value))return;
  await perform(async()=>{
    followModes.value=await recordMode(root,p.id,followModes.value,{[id]:value as FollowMode});
    notice.value=value==="pin"?"本项目已固定这张卡片。":"已更新这张卡片的同步方式。";
  });
}
const compareId = ref("");
const citations = ref<ReturnType<typeof bibliography>>([]);
const zoteroQuery=ref("");
const fromZotero=ref(false);
async function lookupZotero(){
  const query=zoteroQuery.value.trim();
  if (!query || !bridge.lookupResearch) return;
  citations.value=[];
  const result=await bridge.lookupResearch("zotero:"+query,0);
  citations.value=bibliography(result);
  fromZotero.value=true;
  notice.value=citations.value.length?"选择文献即可预览。保存只更新 Heron 论文库。":"没有匹配的文献，可换一个题名或作者关键词。";
}
function previewCitation(c:ReturnType<typeof bibliography>[number]){
  if (!selected.value || !details.value) return;
  const current=details.value;
  details.value={...current,...c,tags:c.tags||current.tags,authors:c.authors||current.authors};
  notice.value="已填入预览。核对后再保存，Zotero 中的记录保持原样。";
}
const previous = computed(() => library.value.find(p => p.id === compareId.value));
const editions=shallowRef<{bytes:string;root?:string;impacts:ReturnType<typeof affectedImplementations>}>();
const sharedWith=computed(()=>selected.value&&editing.value?
  relatedExplanations(library.value,selected.value.id,editing.value).map(row=>row.paper.edition||row.paper.name):[]);
async function openEditions(){
  const old=previous.value, paper=selected.value, root=project.value?.root;
  if(!old||!paper||old.id===paper.id)return;
  const bytes=toBase64(await readBytes(old.id));
  let impacts:ReturnType<typeof affectedImplementations>=[];
  if(root&&bridge.loadTheoryLinks){
    try{impacts=affectedImplementations(old,root,await bridge.loadTheoryLinks());}
    catch{notice.value="未读出当前项目的连线，仍可对照原文。";}
  }
  if(old.id!==previous.value?.id||selected.value?.id!==paper.id||mode.value!=="compare")return;
  editions.value={bytes,root,impacts};
}
const editing = ref("");
const scope = ref("ask");
async function readMetadata(event: Event) {
  const element = event.target as HTMLInputElement;
  const file = element.files?.[0];
  element.value = "";
  if (!file) return;
  await perform(async () => {
    if (file.size > 4 * 1024 * 1024) throw new Error("请选择小于 4 MiB 的文献 JSON。");
    fromZotero.value=false;
    citations.value = bibliography(await file.text());
    if (!citations.value.length) throw new Error("没有可识别的条目。");
    notice.value = "请选择文献，检查下方字段后保存。不会回写 Zotero。";
  });
}
function editNote(id: string) {
  const card = selected.value?.cards.find(c => c.id === id);
  if (!card) return;
  editing.value = card.id;
  summary.value = card.summary;
  label.value = card.label;
  scope.value = "keep";
}
async function saveNote() {
  const p = selected.value;
  const id = editing.value;
  if (!p || !id || !label.value.trim()) return;
  const cards = p.cards.map(c => c.id === id ? { ...c,summary:summary.value.trim(),label:label.value.trim(),updatedAt:new Date().toISOString() } : c);
  const scopes=changeScope(p,id,scope.value,project.value?.root);
  await save({...p,cards,scope:scopes});
  comparison.value=undefined;resolving.value="";
  editing.value="";
  notice.value="已更新论文库卡片。已有项目中的版本保持原样。";
}
function allowed(p:Paper,id:string) { return canShare(p,id,project.value?.root); }

const comparison = shallowRef<{root:string;paper:string;view:TheoryLinksView;base:Record<string,CardCopy>|undefined;items:ReturnType<typeof compareCopies>}>();
const resolving = ref("");
const differences = computed(()=>comparison.value?.root===project.value?.root &&
  comparison.value?.paper===selected.value?.id ? comparison.value?.items : undefined);
const otherCopies = computed(() => {
  const pending = new Set(differences.value?.map(pair => pair.master.id));
  return selected.value?.cards.filter(c => linkedCopies.value.includes(c.id) && !pending.has(c.id)) ?? [];
});
watch(() => focusedCopies.value && reader.value?.textReady && pages.value.length
  ? differences.value?.[0]?.master : undefined, card => {
    if (card) locateCard(card);
  }, {flush:"post"});
async function compareLibrary() {
  comparison.value=undefined;
  resolving.value="";
  const p=selected.value,root=project.value?.root;
  if (!p || !root || !bridge.loadTheoryLinks) return;
  const view=await bridge.loadTheoryLinks();
  const base=await localResearch.get<Record<string,CardCopy>>("study",["library-copies",root,p.id]);
  if (root!==project.value?.root) return;
  const modes=await readModes(root,p.id);
  if(root!==project.value?.root||selected.value?.id!==p.id)return;
  followModes.value=modes;
  linkedCopies.value=p.cards.filter(c=>!c.muted&&allowed(p,c.id)&&base&&Object.hasOwn(base,c.id)&&
    view.file.regions.some(r=>r.id===c.id&&!r.muted&&r.theory.path===location.value)).map(c=>c.id);
  const items=compareCopies(p,root,location.value,view,base??{}).filter(({master})=>
    !master.muted && (!focusedCopies.value || modeFor(modes,master.id)!=="pin"));
  comparison.value={root,paper:p.id,view,base,items};
}
async function acceptCopy(id:string,direction:"library"|"project") {
  const current=comparison.value,p=selected.value;
  const pair=differences.value?.find(row=>row.master.id===id);
  if (!current || !p || !pair || pair.moved || !allowed(p,id) || resolving.value!==id+direction)
    throw new Error("请重新比对卡片后确认。");
  const {root,view}=current;
  const base=await localResearch.get<Record<string,CardCopy>>("study",["library-copies",root,p.id]);
  if(JSON.stringify(base)!==JSON.stringify(current.base))throw new Error("共享基准已更新，请再检查一次。");
  const latest=await bridge.loadTheoryLinks?.();
  const library=await localResearch.get<Paper>("library",p.id);
  if (root!==project.value?.root || latest?.hash!==view.hash || !library ||
    JSON.stringify(library.cards)!==JSON.stringify(p.cards) || JSON.stringify(library.scope)!==JSON.stringify(p.scope))
    throw new Error("项目或卡片有更新，请重新打开论文核对。");
  await localResearch.put("study",["card-history",root,p.id,id,new Date().toISOString(),crypto.randomUUID()],
    {project:cardCopy(pair.copy),library:cardCopy(pair.master),direction});
  if (direction==="project") {
    const file={...view.file,regions:replaceText(view.file.regions,pair.master)};
    if (!await saveTheoryRegistry(file,root,view,true)) throw new Error("项目关联已更新，请重新核对。");
  } else {
    const cards=replaceText(p.cards,pair.copy);
    await save({...p,cards});
  }
  await rememberCopies(root,p,[direction==="project"?pair.master:pair.copy],{before:base});
  await compareLibrary();
  notice.value="已同步这张卡片的标题和正文。其他项目与源码关联保持原样。";
}
async function migrate(id: string, useSelection=false) {
  const old = previous.value;
  const p = selected.value;
  const prior = old?.cards.find(c => c.id === id);
  if (!old || !p || !prior || !reader.value) return;
  if(!useSelection&&(prior.theory.start.text!==prior.theory.end.text||!prior.theory.start.text)){
    await openEditions();
    notice.value="请核对中间的公式和段落后选择迁移方式。";
    return;
  }
  const start = useSelection ? selection.value?.start : reader.value.uniqueQuote(prior.theory.start);
  const end = useSelection ? selection.value?.end : reader.value.uniqueQuote(prior.theory.end);
  if (!start || !end) throw new Error("未能唯一定位。请在当前原文中选择对应文字，再确认迁移位置。");
  if (Object.values(p.origins ?? {}).some(o => o.paper===old.id && o.card===id))
    throw new Error("这张卡片已迁入。");
  const card = await libraryCard({quote:start,start,end},prior.label,prior.summary);
  await save(migratedPaper(old,p,prior,card,{shared:false,translated:false,route:useSelection?"selection":"quote"},
    new Date().toISOString()));
  await reader.value.scrollToQuote(card.theory.start);
  notice.value = "已迁入独立解释，保留旧版卡片。源码关联需另行确认。";
}
const changes = ref<ReturnType<typeof changedPages>>();
const mode = ref<"notes" | "details" | "project" | "compare" | "notebook">("notes");
const rows = computed(() => library.value.filter(p => (!starred.value || p.favorite) &&
  [p.title, p.name, p.tags, p.edition, p.authors, p.category, p.zotero,...p.cards.flatMap(c=>[c.label,c.summary,c.theory.start.text])].join(" ").toLowerCase().includes(search.value.trim().toLowerCase()))
  .sort((a, b) => Number(b.favorite) - Number(a.favorite) || b.added.localeCompare(a.added)));
const highlights = computed(() => selected.value?.cards.filter(c=>!c.theory.area)
  .map(c => ({ id: c.id, tone: regionTone(c.id,c.color), start: c.theory.start, end: c.theory.end })));
const project = computed(() => workspace.state.project);
const location = computed(() => selected.value ? "papers/paper-" + selected.value.id.slice(0, 16) + ".pdf" : "");
const preview = computed(() => project.value && [project.value.root, project.value.branch, project.value.revision,
  project.value.dirty === true ? "有本地改动" : project.value.dirty === false ? "工作区干净" : ""].filter(Boolean).join(" · "));

async function perform(action: () => Promise<void>) {
  if (busy.value) return;
  busy.value = true;
  notice.value = "";
  try { await action(); }
  catch (e) { notice.value = errorMessage(e); }
  finally { busy.value = false; }
}
onMounted(() => {
  dialog.value?.showModal();
  void perform(async () => {
    try{locationName();}catch{
      damagedLocation.value=true;
      notice.value="无法读取上次使用的知识库位置。原文和笔记仍保留在原处。";
      return;
    }
    library.value = await localResearch.list<Paper>("library");
    const start = await localResearch.get<StartPolicy>("study","library-start");
    if (start === "open" || start === "card") projectStart.value=start;
    const path=props.repositoryPaper, root=project.value?.root;
    if (path && root) {
      const item=await localResearch.get<{id:string}>("study",["paper-title",root,path]);
      const source=library.value.find(paper=>paper.id===item?.id);
      if (!source || path !== "papers/paper-"+source.id.slice(0,16)+".pdf") {
        notice.value="本机没有这份原文，请导入对应 PDF 后查找仓库。";
        return;
      }
      await open(source);
      await projectOptions();
      if(props.compareCards){
        focusedCopies.value=true;
        await compareLibrary();
        await nextTick();
        if(libraryDiff.value){
          libraryDiff.value.open=true;
          libraryDiff.value.scrollIntoView({block:"start"});
        }
        return;
      }
      repositoryOnly.value=true;
      await nextTick();
      dialog.value?.querySelector<HTMLElement>(".paper-repositories")?.scrollIntoView({block:"start"});
    }
  });
});
function cancel() {
  if (busy.value || notebookPending.value) return;
  if(connecting.value){toggleZotero();return;}
  if(managing.value){managing.value=false;notice.value="";return;}
  if (focusedCopies.value) { emit("close"); return; }
  if(editions.value){editions.value=undefined;notice.value="";selection.value=null;return;}
  if (drawing.value) { drawingBlocks.value?.setMode(false); return; }
  if (editing.value) { editing.value = ""; return; }
  if (draft.value) { draft.value = undefined; privateDraft.value=false; return; }
  if (selected.value && mode.value !== "notes") { mode.value = "notes"; return; }
  if (selected.value) {
    incoming.value=undefined;
    selectedCard.value="";
    drawing.value=false;
    pages.value=[];
    selected.value = undefined;
    content.value = "";
    selection.value = null;
    notice.value = "";
    return;
  }
  emit("close");
}
async function readBytes(id: string) {
  const reference=library.value.find(p=>p.id===id)?.original;
  if(reference)return originalBytes(bridge,reference,id);
  const buffer = await localResearch.get<ArrayBuffer>("pdf", id);
  if (!buffer || await digest(buffer) !== id) throw new Error("本机原文缺失或内容已发生变化，请检查论文库。");
  return buffer;
}
async function open(paper: Paper) {
  content.value = toBase64(await readBytes(paper.id));
  comparison.value=undefined;resolving.value="";
  selected.value = paper;
  resetRepositories();
  repositoryOnly.value=false;
  zoteroQuery.value="";fromZotero.value=false;
  citations.value = [];
  editing.value = "";
  mode.value = "notes";
  copyCards.value = [];
  linkedCopies.value=[];
  followModes.value=undefined;
  defaultMode.value="follow";
  changes.value = undefined;
  compareId.value = "";
  projectName.value = paper.title.slice(0, 70);
  noteCopy.value=undefined;
  includeNote.value=false;
  if (paper.unopened) {
    await save({ ...paper, unopened:false });
    if (projectStart.value === "open" && !project.value && !workspace.state.busy) {
      await workspace.createProject(paper.title,paper.id);
      if (!project.value || workspace.state.error) {
        mode.value = "project";
        throw new Error(workspace.state.error || "未能创建项目，可继续在论文库阅读。");
      }
      await attach();
    }
  }
}
async function ingest(files: File[]) {
  if (!files.length || busy.value) return;
  await perform(async () => {
    const messages: string[] = [];
    let first: Paper | undefined;
    for (const file of files) {
      try {
        if (!file.size || file.size > 64 * 1024 * 1024) throw new Error("请选择不超过 64 MiB 的 PDF。");
        const bytes = await file.arrayBuffer();
        if (new TextDecoder().decode(bytes.slice(0, 5)) !== "%PDF-") throw new Error("无法识别为 PDF。");
        const id = await digest(bytes);
        const existing = library.value.find(p => p.id === id);
        if (existing) {
          messages.push(file.name + " 已在论文库中，保留已有卡片。");
          first ??= existing;
          continue;
        }
        const { paper } = await inspectPaper(bytes, id, file.name);
        paper.unopened=true;
        await localResearch.addPaper(id, paper, bytes);
        library.value.unshift(paper);
        first ??= library.value[0];
      } catch (e) { messages.push(file.name + " · " + errorMessage(e)); }
    }
    if (first && files.length === 1) await open(first);
    if (messages.length) notice.value = messages.join("　");
  });
}
function onFiles() {
  const files = Array.from(input.value?.files ?? []);
  if (input.value) input.value.value = "";
  void ingest(files);
}
async function save(p: Paper) {
  const {writes,events}=planEditions(library.value,p,new Date().toISOString());
  if(!await localResearch.putEditions(library.value,writes,events)){
    throw new Error("另一处已更新论文库。请关闭论文库再打开，核对后重试。");
  }
  for(const write of writes){
    const target=library.value.find(row=>row.id===write.id);
    if(target)Object.assign(target,write);
  }
  window.dispatchEvent(new Event("heron:library-updated"));
}
async function favorite(paper: Paper) {
  await save({ ...paper, favorite: !paper.favorite });
}
async function saveDetails() {
  if (!selected.value || !details.value || !details.value.title.trim()) return;
  const { title, authors, edition, category, tags, zotero } = details.value;
  const fields = { title: title.trim(), authors, edition, category, tags, zotero };
  await save({ ...selected.value, ...fields });
  notice.value = "已保存论文信息";
}
function startCard() {
  if (!selection.value) return;
  privateDraft.value=false;
  draft.value = selection.value;
  label.value = selection.value.quote.text.slice(0, 36);
  summary.value = "";
}
async function addCard() {
  const p = selected.value;
  if (!p || !draft.value) return;
  const card = await libraryCard(draft.value, label.value, summary.value);
  const cards = [...p.cards, card];
  await save(privateDraft.value?{...p,cards,scope:{...p.scope,[card.id]:[]}}:{ ...p, cards });
  privateDraft.value=false;
  pickCard(card.id);
  draft.value = undefined;
  if (cards.length===1) await offerFirstCard(p);
}
async function compare() {
  if (!selected.value || !compareId.value) return;
  const pages = async (id: string) => (await inspectPaper(await readBytes(id), id, "")).pages;
  changes.value = changedPages(await pages(compareId.value), await pages(selected.value.id));
}
async function exportOriginal() {
  const p = selected.value;
  if (p) download(new Blob([await readBytes(p.id)], { type: "application/pdf" }), p.name);
}
async function attach() {
  const p = selected.value;
  const root = project.value?.root;
  if (!p || !root || !bridge.attachLibraryPdf || !bridge.loadTheoryLinks) return;
  const copy = includeNote.value ? noteCopy.value : undefined;
  const disk = await localResearch.get<Paper>("library",p.id);
  if (!disk || JSON.stringify(disk.scope) !== JSON.stringify(p.scope) ||
      JSON.stringify(disk.cards) !== JSON.stringify(p.cards)) {
    throw new Error("论文库卡片或共享范围已变化，请重新打开论文库核对。");
  }
  if (copy) {
    const current = await localResearch.get<PaperNote>("writing",["paper-note",p.id]);
    if (JSON.stringify(copy.note) !== JSON.stringify(current)) throw new Error("笔记已更新，请返回后重新预览。");
  }
  const chosen = p.cards.filter(c => copyCards.value.includes(c.id) && allowed(p,c.id));
  const view = await bridge.loadTheoryLinks();
  const registry = chosen.length ? attachCards(view, location.value, chosen) : null;
  const path = await bridge.attachLibraryPdf(root, p.id, content.value);
  if (workspace.state.project?.root !== root || path !== location.value) throw new Error("项目已切换，请重新检查目标。");
  if (registry && !await saveTheoryRegistry(registry, root, view, true)) {
    throw new Error("PDF 已保存。卡片未写入，请检查项目关联并重试。");
  }
  if (chosen.length) {
    await rememberCopies(root,p,chosen);
    const modes=await readModes(root,p.id);
    const fresh=chosen.filter(c=>!view.file.regions.some(r=>r.id===c.id));
    if(fresh.length)await recordMode(root,p.id,modes,Object.fromEntries(fresh.map(c=>[c.id,defaultMode.value])));
  }
  if (copy) {
    try { await copyNotebook(copy,root,path); }
    catch (e) {
      throw new Error("论文及所选卡片已加入项目。笔记和词典没有全部带入，可安全重试。" + errorMessage(e));
    }
  }
  await localResearch.put("study",["paper-title",root,path],{path,title:p.title,name:p.name,id:p.id});
  if (copy) await localResearch.put("study",["paper-title",root,copy.path],{path:copy.path,title:copy.note.title,name:p.name,id:p.id});
  window.dispatchEvent(new Event("heron-paper-titles-changed"));
  await workspace.refresh({ throwOnError: true });
  if (workspace.state.project?.root !== root) return;
  const position = readPdfPosition("library:" + p.id);
  if (position && !readPdfPosition(root + "::" + path)) rememberPdfPosition(root + "::" + path, position);
  navigation.openTheory(path);
  emit("close");
}
function progress(p: Paper) {
  return readPdfPosition("library:" + p.id)?.page ?? p.page;
}
</script>

<template>
  <dialog ref="dialog" class="shelf" :class="{'show-editions':editions,'managing-location':managing}" aria-label="本机论文库" @cancel.prevent="cancel">
    <header v-if="connecting">
      <button :disabled="busy" @click="cancel">← 返回论文库</button>
      <h2>连接 Zotero</h2>
      <span v-if="busy" role="status">处理中…</span>
      <button :disabled="busy" aria-label="关闭论文库" @click="emit('close')">×</button>
    </header>
    <header v-else>
      <button v-if="selected && !focusedCopies" :disabled="busy" @click="cancel">← {{ mode === 'notes' && !draft && !editing && !drawing ? '论文库' : '返回' }}</button>
      <button v-if="managing" :disabled="busy" @click="cancel">← 论文库</button>
      <h2 :title="selected?.title||currentLibrary">{{ managing?"知识库位置":selected?.title??"论文库" }}</h2>
      <span v-if="!selected&&!managing&&currentLibrary&&currentLibrary!=='默认本机库'" class="library-name"
        :title="currentLibrary">{{currentLibrary.split(/[\\/]/).pop()}}</span>
      <span v-if="busy" role="status">处理中…</span>
      <button v-if="!managing&&!damagedLocation&&!editions&&!focusedCopies&&(!selected||mode==='notes')" :disabled="busy||!!draft||!!editing||drawing||notebookPending" @click="toggleZotero">Zotero</button>
      <button v-if="!selected&&!managing&&!damagedLocation" :disabled="busy" :title="currentLibrary" @click="managing=true;notice=''">知识库位置</button>
      <button v-if="!selected&&!managing&&!damagedLocation" :disabled="busy" title="原始 PDF 留在原处，批注保存在知识库" @click="perform(()=>selectOriginal())">引用原 PDF</button>
      <button v-if="!selected&&!managing&&!damagedLocation" class="primary-button" :disabled="busy" @click="input?.click()">导入 PDF</button>
      <button v-else-if="selected && !editions && mode!=='project'" class="primary-button" :disabled="busy || !!draft || !!editing" @click="perform(projectOptions)">{{ project ? "添加到当前项目" : "开始复现" }}</button>
      <button :disabled="busy || !!draft || !!editing || notebookPending" aria-label="关闭论文库" @click="emit('close')">×</button>
    </header>
    <p v-if="notice" role="status" class="notice">{{ notice }}</p>
    <input ref="input" hidden type="file" accept="application/pdf,.pdf" multiple @change="onFiles">
    <section v-if="damagedLocation" class="catalog">
      <p>可先备份无法读取的位置记录并回到默认本机库。之后仍可从「知识库位置」重新选择目录。</p>
      <button :disabled="busy" @click="perform(recoverLocation)">备份位置记录并回到默认本机库</button>
    </section>
    <ZoteroDesk v-else-if="connecting" :library="library" :initial="selected?.id" :busy="busy" :save="save"
      :reference="referenceDocument" :pin="pinAnnotation" @run="perform" @notice="notice=$event" @open="perform(()=>openLinked($event))"/>
    <div v-else-if="managing" class="catalog">
      <KnowledgeLocation :busy="busy" :reload="locationChanged" @run="perform" @notice="notice=$event"/>
    </div>
    <section v-else-if="!selected" class="catalog" @dragover.prevent @drop.prevent="ingest(Array.from($event.dataTransfer?.files ?? []))">
      <div class="filters">
        <input v-model="search" type="search" placeholder="搜索论文、作者、卡片和标签" aria-label="搜索论文库">
        <button :aria-pressed="starred" @click="starred = !starred">{{ starred ? '★' : '☆' }} 收藏</button>
      </div>
      <label class="start-policy">
        创建项目
        <select :value="projectStart" :disabled="busy" aria-label="创建项目时机" @change="setStart">
          <option value="later">开始复现时再选择</option>
          <option value="card">保存第一张卡片时选择</option>
          <option value="open">首次打开新论文时自动创建</option>
        </select>
        <span v-if="projectStart==='open'">仅在没打开项目时生效。副本放在应用数据目录的 paper-projects 下。</span>
      </label>
      <details class="external-paper"><summary>用 arXiv 编号或链接导入</summary>
        <form class="filters" @submit.prevent="fromLink">
          <input v-model="address" placeholder="例如 2006.11239v2" aria-label="arXiv 编号或链接" required>
          <button class="primary-button" :disabled="busy">从 arXiv 下载{{ percent ? ' · '+percent+'%' : '' }}</button>
        </form>
        <p>仅向 arxiv.org 请求这篇论文，原文保存到本机。</p>
      </details>
      <div v-if="!library.length" class="welcome">
        <h3>先读一篇论文</h3>
        <p>选择本机 PDF 就能开始阅读、贴卡片。准备复现时再选源码目录。</p>
        <p>可同时选择多份。相同文件只存一份，批注单独保存。</p>
      </div>
      <p v-else-if="!rows.length">没有匹配的论文</p>
      <div v-for="p in rows" :key="p.id" class="paper-row">
        <button class="paper-entry" :disabled="busy" @click="perform(() => open(p))">
          <strong>{{ p.title }}</strong>
          <span>{{ [p.authors, p.edition, p.category, p.tags, p.name].filter(Boolean).join(' · ') }}</span>
        </button>
        <button v-if="p.original" :disabled="busy" title="重新选择同一版本的 PDF 文件" @click="perform(()=>selectOriginal(p))">原路径 · 重新定位</button>
        <span>{{ progress(p) }} / {{ p.pages }} 页　{{ p.cards.length }} 张卡片</span>
        <button :aria-label="(p.favorite ? '取消收藏 ' : '收藏 ') + p.title" :aria-pressed="p.favorite"
          :disabled="busy" @click="perform(() => favorite(p))">{{ p.favorite ? '★' : '☆' }}</button>
      </div>
    </section>
    <EditionReview v-else-if="editions && previous" :old="previous" :current="selected" :old-bytes="editions.bytes"
      :new-bytes="content" :save="save" @busy="busy=$event" :project="project?.root"
      :impacts="editions.root===project?.root?editions.impacts:[]" />
    <div v-else class="reading">
      <section class="paper-reader">
        <PdfReader ref="reader" :name="selected.title" :data="content" :session-key="'library:' + selected.id"
          :zoom-target="zoom" :regions="highlights" @selection="selection = $event"
          @surfaces="pages = $event" @page="selected.page = $event.page" />
        <footer>
          <span>第 {{ selected.page }} / {{ selected.pages }} 页</span>
          <LibraryBlocks ref="drawingBlocks" :paper="selected" :pages="pages" :active="selectedCard"
            :disabled="busy || !!draft || !!editing" :visible="mode==='notes'" :save="storeBlocks"
            @draw="drawing=$event" @pick="pickCard" @notice="notice=$event"/>
          <div ref="zoom" />
        </footer>
      </section>
      <aside>
        <nav v-if="!focusedCopies">
          <button :aria-pressed="mode === 'notes'" :disabled="notebookPending" @click="mode = 'notes'">卡片 {{ selected.cards.length }}</button>
          <button :aria-pressed="mode === 'notebook'" :disabled="!!draft || !!editing" @click="mode = 'notebook'">笔记</button>
          <button :aria-pressed="mode === 'details'" :disabled="!!draft || !!editing || notebookPending" @click="details = { ...selected }; mode = 'details'">信息</button>
          <button :aria-pressed="mode === 'compare'" :disabled="!!draft || !!editing || notebookPending" @click="mode = 'compare'">版本对比</button>
        </nav>
        <template v-if="mode === 'notes'">
          <form v-if="draft" @submit.prevent="perform(addCard)">
            <blockquote>{{ draft.quote.text }}</blockquote>
            <label>卡片标题<input v-model="label" required maxlength="120"></label>
            <label>我的理解<textarea v-model="summary" rows="5" required maxlength="1200" /></label>
            <button type="submit" class="primary-button" :disabled="busy || !summary.trim()">保存到论文库</button>
            <button type="button" @click="cancel">取消</button>
          </form>
          <form v-else-if="editing" @submit.prevent="perform(saveNote)">
            <label>标题<input v-model="label" maxlength="120" required></label>
            <label>我的理解<textarea v-model="summary" rows="4" maxlength="1200" /></label>
            <p>当前范围 · {{ selected.scope?.[editing]?.join('、') ?? '逐个项目确认' }}{{ selected.scope?.[editing]?.length===0 ? '只留在论文库' : '' }}</p>
            <label>今后允许带入的范围<select v-model="scope">
              <option value="keep">保持当前范围</option>
              <option value="ask">逐个项目确认</option><option value="private">只留在论文库</option>
              <option value="project" :disabled="!project">仅当前项目</option>
              <option value="add" :disabled="!project">将当前项目加入指定范围</option>
              <option value="remove" :disabled="!project || !selected.scope?.[editing]?.includes(project.root)">移出当前项目</option>
            </select></label>
            <p>修改范围不会撤回已有副本。</p>
            <p v-if="sharedWith.length" class="edition-shared">与 {{sharedWith.join('、')}} 共享标题和解释。更改共享范围会先解除跨版本共享。</p>
            <button class="primary-button" :disabled="busy">保存卡片设置</button>
            <button type="button" @click="cancel">取消</button>
          </form>
          <p v-else-if="drawing" class="area-hint">拖动框住一块原文，框内可继续画子块。按 Esc 返回阅读。</p>
          <button v-else-if="selection" :disabled="busy" class="add-card" @mousedown.prevent @click="startCard">选中原文贴卡片</button>
          <p v-else-if="!selected.cards.length" class="area-hint">选中文字，或点下方「框选」圈住公式和图表。开始复现时可以把这些块连到代码。</p>
          <div v-for="{card,depth} in visibleCards" :key="card.id"
            class="library-row" :class="{'is-current':selectedCard===card.id}"
            :style="{'--indent':Math.min(4,depth),'--mark':'var(--region-'+regionTone(card.id,card.color)+')'}">
            <button class="paper-entry" @click="locateCard(card)">
              <strong>{{ card.label }}</strong>
              <span v-if="card.theory.area" class="page-range">P{{ card.theory.area.page }}</span>
              <span v-if="card.summary" class="note-text">{{ card.summary }}</span>
            </button>
            <button v-if="!draft && !editing" :disabled="busy" @click="editNote(card.id)">编辑与共享范围</button>
          </div>
        </template>
        <PaperNotebook ref="notebook" @pending="notebookPending=$event" v-else-if="mode==='notebook'" :key="selected.id" :paper="selected" :selection="selection" @quote="reader?.scrollToQuote($event)" />
        <template v-else-if="mode === 'details'">
          <details>
            <summary>从本机 Zotero 查找文献</summary>
            <form @submit.prevent="perform(lookupZotero)">
              <label>作者或题名关键词<input v-model="zoteroQuery" maxlength="100" :disabled="busy" /></label>
              <p>只检索本机个人文库的前 20 条匹配结果。不会读取笔记正文或回写 Zotero。</p>
              <button type="submit" :disabled="busy || !zoteroQuery.trim()">只读查询</button>
            </form>
          </details>
          <details>
            <summary>从 Zotero JSON 或 CSL JSON 导入信息</summary>
            <input type="file" accept=".json,application/json" :disabled="busy" @change="readMetadata">
          </details>
          <details v-if="citations.length" open>
            <summary>{{ fromZotero?'本机 Zotero':'JSON' }} · 选择文献预览</summary>
            <button v-for="(c,i) in citations" :key="i" class="paper-entry" :disabled="busy" @click="previewCitation(c)">{{ c.title }} · {{ c.authors }}</button>
          </details>
          <blockquote v-if="details && (details.title!==selected.title || details.authors!==selected.authors || details.tags!==selected.tags || details.zotero!==selected.zotero)">
            原记录 · {{ selected.title }}<br>{{ selected.authors }} · {{ selected.tags }} {{ selected.zotero }}
          </blockquote>
          <form v-if="details" @submit.prevent="perform(saveDetails)">
            <label v-if="details.zotero">条目标识<input v-model="details.zotero"></label>
            <label>题名<input v-model="details.title" maxlength="256" required></label>
            <label>作者<input v-model="details.authors" maxlength="400"></label>
            <label>版本或文献标识<input v-model="details.edition" maxlength="160"></label>
            <label>分类<input v-model="details.category" maxlength="80"></label>
            <label>标签<input v-model="details.tags" maxlength="256"></label>
            <button type="submit" class="primary-button" :disabled="busy">保存论文信息</button>
          </form>
          <p>{{ selected.name }} · SHA-256 {{ selected.id }}</p>
          <button @click="perform(exportOriginal)">导出原始 PDF</button>
        </template>
        <template v-else-if="mode === 'compare'">
          <h3>对照已收录的版本</h3>
          <select v-model="compareId" aria-label="比较版本" @change="changes = undefined">
            <option value="">选择另一篇论文</option>
            <option v-for="p in library.filter(p => p.id !== selected?.id)" :key="p.id" :value="p.id">{{ p.title }} {{ p.edition }}</option>
          </select>
          <button class="primary-button" :disabled="busy || !compareId" @click="perform(openEditions)">左右对照两版原文</button>
          <button :disabled="busy || !compareId" @click="perform(compare)">逐页比较文本</button>
          <div v-for="card in previous?.cards" :key="card.id">
            <h3>{{ card.label }}</h3>
            <blockquote>{{ card.theory.start.text }}</blockquote>
            <p>{{ card.summary }}</p>
            <button :disabled="busy || !reader?.textReady" @click="perform(() => migrate(card.id))">按原文迁入副本</button>
            <button :disabled="busy || !selection" @mousedown.prevent @click="perform(() => migrate(card.id,true))">迁至当前选区</button>
          </div>
          <p v-if="changes">共 {{ changes.length }} 页文本有变化。仅列出每页首处差异，公式含义请人工确认。</p>
          <div v-for="change in changes" :key="change.page"><strong>第 {{ change.page }} 页</strong>
            <blockquote>{{ change.left || "无文本" }}</blockquote><p>{{ change.right || "无文本" }}</p>
          </div>
        </template>
        <template v-else>
          <h3 v-if="!repositoryOnly">{{ project ? project.name : '选择复现项目' }}</h3>
          <template v-if="!project">
            <button :disabled="workspace.state.busy" @click="workspace.openDialog">打开已有项目</button>
            <button :disabled="workspace.state.busy" @click="workspace.importProject">导入本地源码目录</button>
            <p>导入会在原目录创建 project.yaml，保存源码会写回该目录。</p>
            <ProjectCopies standalone @run="perform" />
            <label>新项目名称<input v-model="projectName" maxlength="80"></label>
            <button :disabled="workspace.state.busy || !projectName.trim()" @click="workspace.createProject(projectName.trim())">选择位置并创建</button>
            <button v-for="recent in workspace.state.recent" :key="recent.root" class="paper-entry" :title="recent.root"
              :disabled="workspace.state.busy || !recent.available" @click="workspace.openRecent(recent.root)">{{ recent.name }}</button>
            <p v-if="workspace.state.error" role="alert">{{ workspace.state.error }}</p>
          </template>
          <template v-else-if="!repositoryOnly">
            <p v-if="focusedCopies" class="copy-target" :title="project.root">项目目录 · <bdi dir="ltr">{{ project.root.split(/[\\/]/).pop() }}</bdi></p>
            <p v-if="!focusedCopies">{{ preview }}</p>
            <details v-if="selected.cards.length" ref="libraryDiff" class="library-diff">
              <summary>{{ focusedCopies ? "共享卡片 · "+(differences?.length ?? 0)+" 处变化" : "已有卡片 · 对照项目版本" }}</summary>
              <button :disabled="busy" @click="perform(compareLibrary)">检查卡片更新</button>
              <p v-if="differences && !differences.length">可共享的同名标识卡片没有差异。</p>
              <section v-for="pair in differences" :key="pair.master.id" class="copy-pair" :class="{'is-current':pair.master.id===selectedCard}">
                <div class="pair-head"><strong>{{ pair.state }}</strong>
                  <button :disabled="!reader?.textReady" @click="locateCard(pair.master)">定位原文 ↗</button>
                </div>
                <p>论文库 · {{ pair.master.label }}</p><blockquote>{{ pair.master.summary }}</blockquote>
                <p>当前项目 · {{ pair.copy.label }}</p><blockquote>{{ pair.copy.summary }}</blockquote>
                <label v-if="linkedCopies.includes(pair.master.id)">
                  {{pair.master.label}} · 项目同步
                  <select :value="modeFor(followModes,pair.master.id)" :disabled="busy" @change="changeFollow(pair.master.id,$event)">
                    <option value="follow">重开时跟随论文库</option><option value="review">逐次核对</option><option value="pin">固定项目版本</option>
                  </select>
                </label>
                <p v-if="pair.moved">原文位置已变，请分别保留。</p>
                <template v-else>
                  <button @click="resolving=pair.master.id+'project'">采用论文库版本</button>
                  <button @click="resolving=pair.master.id+'library'">用项目版本更新论文库</button>
                  <div v-for="dir in (['project','library'] as const)" :key="dir">
                    <p v-if="resolving===pair.master.id+dir" class="sync-target">
                      {{ dir==='project' ? "写入项目 · "+project.root : "写入论文库 · "+selected.name+"。其他跟随这张卡片的项目在重开时也会收到更新。" }}
                    </p>
                    <button v-if="resolving===pair.master.id+dir" class="primary-button" :disabled="busy"
                      @click="perform(()=>acceptCopy(pair.master.id,dir))">确认替换{{ dir==='project'?'当前项目':'论文库' }}的标题和正文</button>
                  </div>
                </template>
              </section>
              <details v-if="otherCopies.length" :open="!focusedCopies">
                <summary>其他卡片的同步方式 · {{ otherCopies.length }}</summary>
                <label v-for="c in otherCopies" :key="c.id">
                  {{c.label}} · 项目同步
                  <select :value="modeFor(followModes,c.id)" :disabled="busy" @change="changeFollow(c.id,$event)">
                    <option value="follow">重开时跟随论文库</option><option value="review">逐次核对</option><option value="pin">固定项目版本</option>
                  </select>
                </label>
              </details>
            </details>
            <template v-if="!focusedCopies">
            <p>原文副本将保存到 {{ location }}。已有文件不会被覆盖。</p>
            <label v-for="card in selected.cards" :key="card.id" class="option">
              <input v-model="copyCards" type="checkbox" :disabled="!allowed(selected, card.id)" :value="card.id">{{ card.label }}{{ allowed(selected,card.id) ? "" : " · 未共享" }}
            </label>
            <template v-if="copyCards.length">
              <label>新引用卡片的同步方式<select v-model="defaultMode">
                <option value="follow">重开时跟随论文库</option><option value="review">逐次核对</option><option value="pin">固定项目版本</option>
              </select></label>
              <p v-if="defaultMode==='follow'">只自动更新原文位置相同、项目内未改写的标题和正文。项目笔记与代码连线保持独立。</p>
            </template>
            <section v-if="noteCopy" class="copy-notes">
              <label>
                <input v-model="includeNote" type="checkbox" :disabled="busy">
                带入笔记和 {{ noteCopy.note.terms.length }} 条符号释义
              </label>
              <details>
                <summary>预览将写入项目的笔记</summary>
                <pre>{{ noteCopy.body }}</pre>
                <p>{{ noteCopy.path }}</p>
              </details>
              <p v-if="includeNote">写成独立的 Markdown 副本，包含笔记中已引用的文字。词典保留已有释义，关联需手动确认。</p>
            </section>
            <button :disabled="busy || workspace.state.busy || workspace.state.treeLoading" class="primary-button" @click="perform(attach)">确认添加论文和所选卡片</button>
            </template>
          </template>
          <template v-if="!focusedCopies">
          <h3 class="paper-repositories">原文中的仓库</h3>
          <p v-if="!selected.candidates.length">未在论文中找到 GitHub 仓库。</p>
          <div v-for="repo of selected.candidates" :key="repo.url + repo.revision">
            <button class="paper-entry" @click="perform(async () => { await bridge.openExternalUrl?.(repo.url) })">{{ repo.url }}</button>
            <button @click="reader?.scrollToPageNumber(repo.page)">第 {{ repo.page }} 页 ↗</button> {{ repo.revision ?? '版本未验证' }}
            <blockquote>{{ repo.evidence }}</blockquote>
            <button :disabled="busy" @click="perform(() => inspectRepo(repo.url))">联网预览此仓库</button>
          </div>
          <h3>复现清单</h3>
          <details class="search-repos">
            <summary>在 GitHub 上搜索</summary>
            <label>仅向 GitHub 发送以下关键词<input v-model="keywords" maxlength="160" placeholder="作者名、项目名或论文关键词" :disabled="busy"></label>
            <button :disabled="busy || !keywords.trim()" @click="perform(searchRepositories)">联网搜索仓库</button>
            <button v-for="result of results" :key="result.full_name" class="paper-entry" :disabled="busy" @click="perform(()=>inspectRepo(result.full_name))">
              <strong>{{ result.full_name }}</strong><span>{{ result.description }}</span>
            </button>
          </details>
          <label>公开 GitHub 仓库<input v-model="repository" :disabled="busy" placeholder="所有者/仓库名" @input="clearRepository"></label>
          <button :disabled="busy || !repository.trim()" @click="perform(() => inspectRepo(repository))">从 GitHub 获取预览</button>
          <template v-if="remote">
            <h3>{{ remote.repository.full_name }}</h3>
            <p>{{ remote.repository.description }}</p>
            <p>{{ remote.repository.language }} · {{ remote.repository.default_branch }} · {{ remote.repository.size }} KiB · {{ remote.repository.license?.spdx_id || '未识别许可' }}</p>
            <p>最近推送 {{ remote.repository.pushed_at }}</p>
            <p v-if="frameworks.length">说明和目录中提到 {{ frameworks.join('、') }}</p>
            <p>{{ remote.contents?.filter(c => c.type === 'dir').map(c => c.name).join(' / ') }}</p>
            <details v-if="remote.readme"><summary>查看 README</summary><blockquote>{{ remote.readme }}</blockquote></details>
            <label>角色<select v-model="role"><option v-for="r in ['论文基准','当前实现','参考实现','改进分支','依赖仓库']" :key="r">{{ r }}</option></select></label>
            <label>选择分支、标签或提交<select v-model="chosenRef" @change="selectVersion">
              <option value="">选择版本或下方粘贴 SHA</option>
              <option v-for="(item,index) in versions" :key="index" :value="String(index)">{{ item.label }}</option>
            </select></label>
            <div class="more-versions">
              <button v-if="remote.commits?.length" :disabled="busy" @click="selectLatest">选最新提交</button>
              <template v-for="(label,key) in versionSections" :key="key">
                <button v-if="versionPages[key]" :disabled="busy" @click="perform(()=>pageVersions(key))">{{versionPages[key]===1?'重试读取':'更多'}}{{label}}</button>
              </template>
            </div>
            <label>完整提交 SHA<input v-model.trim="chosenCommit" maxlength="40" placeholder="40 位提交号" @input="chosenRef=''; rationale=''" /></label>
            <label>选版依据<input v-model="rationale" placeholder="例如，作者在附录指定版本"></label>
            <button :disabled="busy || !/^[0-9a-f]{40}$/.test(chosenCommit)" @click="perform(rememberRepo)">记入清单</button>
          </template>
          <div v-if="selected.repos?.length" class="source-import">
            <label v-for="r in selected.repos" :key="keyFor(r)" class="option" :title="r.revision">
              <input v-model="pending" type="checkbox" :disabled="busy" :value="keyFor(r)">
              <span>{{ r.role }} · {{ r.url.split('/').slice(-2).join('/') }}<br>
                {{ r.tag || r.branch }} {{ r.revision.slice(0,12) }} · {{ r.reason || '版本未验证' }}</span>
            </label>
            <VersionChecks :key="selected.id" :versions="selected.repos" :bridge="bridge" :busy="busy" :wanted="pending"
              @run="perform" @preview="perform(()=>inspectRepo($event))" />
            <template v-if="project && bridge.importSourceCommit">
              <p>按所选提交分别新建 code 子目录。只下载源码和文档文本，跳过隐藏文件、大文件和二进制文件。不会安装或执行。</p>
              <button class="primary-button" :disabled="busy || !pending.length || workspace.state.busy" @click="perform(importRepos)">下载到当前项目（{{ pending.length }}）</button>
              <p v-for="(line,i) in outcomes" :key="i" role="status">{{ line }}</p>
            </template>
            <p v-else>打开项目后可批量下载勾选的源码版本。</p>
          </div>
          <ReproductionManifest :key="selected.id" :paper="selected" :project="project" :bridge="bridge"
            :busy="busy" :flush="()=>notebook?.flush()" @run="perform" />
          </template>
        </template>
      </aside>
    </div>
  </dialog>
</template>

<style scoped>
.shelf { color: var(--ink); background: var(--surface); border: 1px solid var(--line); border-radius: var(--radius-sheet); box-shadow: var(--shadow-popover); padding: 0; width: min(1320px, 95vw); height: 92vh; }
.shelf.show-editions { width: min(2280px,97vw); height:95vh; max-width:98vw; max-height:96vh; }
.shelf .edition-shared { padding:var(--space-2); background:var(--accent-soft); color:var(--accent-strong); }
.shelf[open] { display: flex; flex-direction: column; }
.shelf.managing-location { width:min(820px,94vw); height:fit-content; max-height:92vh; }
.managing-location .catalog { flex:0 1 auto; margin-block:var(--space-4); }
.shelf .library-name { max-width:30%; overflow:hidden; white-space:nowrap; text-overflow:ellipsis; font-size:var(--type-meta); color:var(--muted); }
.shelf::backdrop { background: rgb(15 24 40 / 30%); }
header, footer, .filters, .paper-row, nav { display: flex; align-items: center; gap: var(--space-3); }
header { padding: var(--space-3) var(--space-5); border-bottom: 1px solid var(--line); }
h2 { font-size: var(--type-section); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; margin: 0 auto 0 0; }
h3 { font-size: var(--type-label); margin: var(--space-5) 0 var(--space-2); }
button { cursor: pointer; font: inherit; flex: none; min-height: var(--control-default); border-radius: var(--radius-control); }
button:not(.primary-button) { border: 0; background: transparent; color: var(--body); padding: var(--space-1) var(--space-2); }
button:not(.primary-button):hover:enabled, button[aria-pressed=true], button.add-card { color: var(--accent-strong); background: var(--accent-soft); }
button:disabled { opacity: .55; cursor: default; }
button:focus-visible, input:focus-visible, textarea:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
input:not([type=checkbox]), textarea, select { font: inherit; width: 100%; border-radius: var(--radius-control); border: 1px solid var(--line-strong); padding: var(--space-2); background: var(--surface); color: var(--ink); }
label { display: grid; gap: var(--space-1); margin-bottom: var(--space-3); }
.option { display: flex; gap: var(--space-2); }
.copy-target { margin:0; color:var(--muted); }
.sync-target { padding:var(--space-2); background:var(--accent-soft); color:var(--ink); }
.copy-pair > button { color:var(--pair-action); background:var(--shell); margin:0 var(--space-1) var(--space-1) 0; }
.copy-pair { border-block-start:1px solid var(--line); padding-block:var(--space-3); }
.copy-pair .pair-head { display:flex; justify-content:space-between; align-items:center; gap:var(--space-2); }
.copy-pair .pair-head button { color:var(--accent-strong); }
.copy-pair.is-current strong { color:var(--accent-strong); }
.copy-pair p { margin-bottom:var(--space-1); }
.copy-pair blockquote { white-space:pre-wrap; color:var(--body); font-size:inherit; }
.copy-pair label { font-size:var(--type-meta); margin-top:var(--space-3); overflow-wrap:anywhere; color:var(--muted); }
.copy-pair select { color:var(--ink); }
.library-diff summary { cursor:pointer; padding-block:var(--space-2); color:var(--accent-strong); }
summary { cursor: pointer; color: var(--accent-strong); padding-block: var(--space-2); }
.external-paper { margin-bottom: var(--space-4); }
.source-import { border-top: 1px solid var(--line); padding-block: var(--space-3); overflow-wrap:anywhere; }
.source-import .option { align-items:flex-start; }
.shelf :deep(.repro-button) {
  display:inline-flex; align-items:center; gap:var(--space-1); min-height:var(--control-default);
  background:var(--surface); color:var(--pair-action); border:1px solid var(--line);
  border-radius:var(--radius-control); padding:var(--space-1) var(--space-3); cursor:pointer; font:inherit;
}
.shelf :deep(.repro-button:hover:enabled) {background:var(--accent-soft);border-color:var(--accent);}
.shelf :deep(.repro-button:focus-visible) {outline:2px solid var(--accent);outline-offset:1px;}
.shelf :deep(.repro-button:disabled) {opacity:.55;cursor:default;}
.more-versions { display:flex; flex-wrap:wrap; gap:var(--space-1); margin-block:var(--space-1); }
.source-import input { flex:none; }
.search-repos { margin-bottom:var(--space-3); }
.search-repos .paper-entry span { white-space:normal; overflow-wrap:anywhere; }
.shelf select { max-width: 100%; }
.catalog { width: min(840px, 92%); margin: var(--space-8) auto; overflow: auto; flex: 1; }
.filters { margin-bottom: var(--space-5); }
.welcome { margin: 12vh auto; text-align: center; color: var(--muted); }
.welcome h3 { font-size: var(--type-heading); color: var(--ink); }
.paper-row { border-bottom: 1px solid var(--line); }
button.paper-entry { display: grid; gap: var(--space-1); text-align: left; flex: 1; min-width: 0; width: 100%; padding: var(--space-3); overflow-wrap: anywhere; }
.paper-entry span, .paper-row > span, p, blockquote { font-size: var(--type-meta); line-height: var(--line-ui); color: var(--muted); overflow-wrap: anywhere; }
.notice { padding: var(--space-2) var(--space-5); margin: 0; background: var(--accent-soft); max-height: 16vh; overflow: auto; }
.reading { display: grid; grid-template-columns: minmax(0, 1fr) clamp(300px, 28vw, 400px); flex: 1; min-height: 0; }
.paper-reader { display: flex; flex-direction: column; min-height: 0; }
.paper-reader :deep(.pdf-shell) { flex: 1; min-height: 0; }
footer { padding: 0 var(--space-4); justify-content: space-between; min-height: var(--bar-pane); }
aside { padding: var(--space-4); border-left: 1px solid var(--line); overflow: auto; }
nav { margin-bottom: var(--space-4); gap:var(--space-1); flex-wrap:wrap; }
.copy-notes { margin-block:var(--space-3); border-block:1px solid var(--line); padding-block:var(--space-2); }
.copy-notes label { display:flex; align-items:center; gap:var(--space-2); margin-bottom:0; }
.copy-notes label input { margin:0; }
.copy-notes summary { cursor:pointer; font-size:var(--type-meta); color:var(--pair-action); padding-block:var(--space-2); }
.copy-notes pre { white-space:pre-wrap; max-height:16rem; overflow:auto; overflow-wrap:anywhere; font:inherit; }
.start-policy { display:flex; gap:var(--space-2); align-items:center; color:var(--muted); flex-wrap:wrap; margin-block:var(--space-2); }
.start-policy select { width:auto; font:inherit; color:var(--body); border:1px solid var(--line); background:var(--surface); min-height:var(--control-default); border-radius:var(--radius-control); }
.area-hint { margin-block:var(--space-3); line-height:var(--line-ui); }
.library-row {
  margin-inline-start:calc(var(--indent) * var(--space-3)); margin-top:var(--space-2);
  padding:var(--space-2); border:1px solid var(--line); border-radius:var(--radius-group);
}
.library-row.is-current { border-color:var(--mark); background:color-mix(in srgb,var(--mark) 5%,transparent); }
.library-row .paper-entry {
  grid-template-columns: 8px minmax(0,1fr) auto; align-items:center;
  gap:var(--space-2); border:0; padding:var(--space-1);
}
.library-row .paper-entry::before {
  content:""; width:8px; height:8px; border-radius:2px; background:var(--mark);
}
.library-row .note-text { grid-column:2 / -1; white-space:pre-wrap; }
.library-row .page-range { font-family:var(--mono); }
.library-row button:not(.paper-entry) { font-size:var(--type-meta); color:var(--pair-action); }
blockquote { margin: var(--space-2) 0; padding: var(--space-2); border-left: 2px solid var(--frame-indigo); background: var(--shell); max-height: 140px; overflow: auto; }
</style>
