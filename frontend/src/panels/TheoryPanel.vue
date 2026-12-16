<script lang="ts">
const scrollMemory = new Map<string, number>();
</script>

<script setup lang="ts">
import { measureArea } from "../lib/blockDrawing";
import type { ReaderPosition } from "../composables/useReadingHistory";
import { vRevealTab } from "../lib/revealTab";
import {
  computed,
  inject,
  nextTick,
  onActivated,
  onBeforeUnmount,
  onDeactivated,
  onMounted,
  ref,
  watch,
} from "vue";
import ContextMenu, {
  type ContextMenuAction,
  type ContextMenuEntry,
  type ContextMenuState,
} from "../components/ContextMenu.vue";
import DocReader from "../components/DocReader.vue";
import { PaperRepositoryKey } from "../composables/sourceActions";
import CardPins from "../components/CardPins.vue";
import { useNoteSurface } from "../composables/useNoteSurface";
import CardLibrary from "../components/CardLibrary.vue";
import AlignmentOverview from "../components/AlignmentOverview.vue";
import EvidencePreview from "../components/EvidencePreview.vue";
import PdfReader from "../components/PdfReader.vue";
import RegionPicker from "../components/RegionPicker.vue";
import { AlgorithmIndexKey } from "../features/algorithms/useAlgorithmIndex";
import { AgentSessionKey } from "../composables/useAgentSession";
import { WorkModeKey } from "../composables/useWorkMode";
import {
  buildAlignmentRequest,
  buildExplainRequest,
  parseAgentSuggestions,
  type AgentSuggestion,
  type TheoryAiIntent,
} from "../lib/agentDrafts";
import {
  memoryCandidates,
  mergeCodeCandidates,
  suggestCodeCandidates,
  type CandidateFile,
  type CodeCandidate,
} from "../features/algorithms/candidates";
import {
  buildPartitionRequest,
  parsePartitionDrafts,
  partitionSource,
  PARTITION_SELECTION_MIN,
  type PartitionDraft,
  type PartitionMode,
} from "../lib/partitionDrafts";
import {
  capturePartitionScope,
  locatePartitionDraft,
  resolvePartitionScope,
  type PartitionLocation,
  type PartitionScope,
} from "../lib/partitionScope";
import { NavigationKey } from "../composables/useNavigation";
import { WorkspaceKey } from "../composables/useWorkspace";
import { BridgeKey } from "../lib/bridge";
import { isCodePath } from "../lib/codeRoots";
import { displaySource, readResearchSource } from "../lib/sourceFolders";
import { errorMessage } from "../lib/errors";
import { basename, sourceLabels } from "../lib/files";
import { usePaperTitles } from "../composables/usePaperTitles";
import { THEORY_REGISTRY_SAVE, type RegistrySaveRequest } from "../lib/theoryRegistrySave";
import { latexForSelection } from "../lib/selectionLatex";
import { currentHeadingId } from "../lib/tocCurrent";
import { occurrenceRange, type PaperOccurrence } from "../lib/symbolOccurrences";
import { readTheoryScroll, rememberTheoryScroll } from "../lib/theorySession";
import { descendantIds, regionEntries } from "../lib/regionTree";
import { defaultRegionLabel, labelByteLength, REGION_LABEL_MAX_BYTES, REGION_SUMMARY_MAX_BYTES } from "../lib/regionLabels";
import { mergeRegions } from "../lib/regionMerge";
import { splitRegion } from "../lib/regionSplit";
import { pushUndo } from "../lib/undoHistory";
import type { PdfBookmark } from "../lib/pdfBookmarks";
import type {
  CodeLocation,
  CodeSelection,
  LinkRole,
  RegionKind,
  TheoryEvidence,
  TheoryLink,
  TheoryLinksView,
  TheoryRegion,
} from "../lib/types";
import {
  captureQuote,
  captureRegionAnchors,
  findTextRanges,
  quoteHash,
  rangeFromOffsets,
  resolveQuote,
  type TheorySelection,
} from "../lib/theoryAnchors";
import { codeAnchorFromSelection, resolveCodeRange, resolveCodeFile, type CodeResolution } from "../lib/codeAnchors";
import { LINK_ROLES as linkRoles, linkRoleLabel } from "../lib/linkRoles";
import { buildAlignmentMarkdown } from "../lib/alignmentExport";
import { regionTone } from "../lib/regionColors";
import {
  codeAssociations,
  externalHref,
  lineRangeLabel,
  renderDocument,
  type CodeAssociation,
  type DocLink,
} from "../lib/markdown";

const workspace = inject(WorkspaceKey)!;
const paperLibrary = inject(PaperRepositoryKey, null);
const paperTitles=usePaperTitles(workspace.state);
const navigation = inject(NavigationKey)!;
const algorithmIndex = inject(AlgorithmIndexKey, null);
const agent = inject(AgentSessionKey, null);
const workMode = inject(WorkModeKey, null);
const bridge = inject(BridgeKey)!;

const props = withDefaults(defineProps<{
  compactFeedback?: boolean;
  framesEnabled?: boolean;
  framesAvailable?: boolean;
  workspaceTools?: ContextMenuAction[];
}>(), {
  framesEnabled: true,
  framesAvailable: false,
  workspaceTools: () => [],
});
const emit = defineEmits<{ "toggle-frames": [] }>();

const scrollEl = ref<HTMLDivElement | null>(null);
const reader = ref<
  InstanceType<typeof DocReader> | InstanceType<typeof PdfReader> | null
>(null);
const tocOpen = ref(false);
const pdfBookmarks = ref<PdfBookmark[]>([]);
const pdfPage = ref<{ page: number; count: number } | null>(null);
const tocCurrentId = ref<string | null>(null);
const undoStack = ref<TheoryLinksView["file"][]>([]);
const redoStack = ref<TheoryLinksView["file"][]>([]);
let tocFrame = 0;
const findOpen = ref(false);
const findQuery = ref("");
const findIndex = ref(0);
const findMatches = ref<Range[]>([]);
const findInput = ref<HTMLInputElement | null>(null);
let findTimer = 0;
const regionMenuOpen = ref(false);
const overviewOpen = ref(false);
const regionPickOpen = ref(false);
const contextMenu = ref<ContextMenuState | null>(null);
const contextMenuLinkId = ref<string | null>(null);

async function splitSelectedRegion() {
  const view = linksView.value;
  const region = selectedRegion.value;
  const container = documentContainer();
  const selection = window.getSelection();
  if (!view || !region) {
    return;
  }
  if (
    !container ||
    !selection ||
    selection.rangeCount === 0 ||
    selection.isCollapsed
  ) {
    setLinkNotice("先在区域内部选中一段文字，作为拆分位置。", "info");
    return;
  }
  const selected = selection.getRangeAt(0);
  if (
    !container.contains(selected.startContainer) ||
    !container.contains(selected.endContainer)
  ) {
    setLinkNotice("选区不在正文中，无法拆分。", "danger");
    return;
  }
  const start = resolveQuote(container, region.theory.start);
  const end = resolveQuote(container, region.theory.end);
  if (!start || !end) {
    setLinkNotice("区域文字已变化，暂时无法拆分。", "danger");
    return;
  }
  const boundary = document.createRange();
  boundary.setStart(selected.startContainer, selected.startOffset);
  boundary.collapse(true);
  if (
    start.range.compareBoundaryPoints(Range.START_TO_START, boundary) >= 0 ||
    boundary.compareBoundaryPoints(Range.START_TO_START, end.range) >= 0
  ) {
    setLinkNotice("拆分位置必须在区域内部。", "danger");
    return;
  }
  const leftRange = document.createRange();
  leftRange.setStart(start.range.startContainer, start.range.startOffset);
  leftRange.setEnd(selected.startContainer, selected.startOffset);
  const rightRange = document.createRange();
  rightRange.setStart(selected.startContainer, selected.startOffset);
  rightRange.setEnd(end.range.endContainer, end.range.endOffset);
  if (leftRange.collapsed || rightRange.collapsed) {
    setLinkNotice("拆分位置太靠近区域边界。", "danger");
    return;
  }
  const left = captureRegionAnchors(container, leftRange);
  const right = captureRegionAnchors(container, rightRange);
  if (!left || !right) {
    setLinkNotice("无法计算拆分后的区域范围。", "danger");
    return;
  }
  const anchors = {
    left: {
      start: { ...left.start, hash: await quoteHash(left.start.text) },
      end: { ...left.end, hash: await quoteHash(left.end.text) },
    },
    right: {
      start: { ...right.start, hash: await quoteHash(right.start.text) },
      end: { ...right.end, hash: await quoteHash(right.end.text) },
    },
  };
  const label = `${region.label}（续）`;
  const result = splitRegion(
    view.file,
    region.id,
    `reg_${newId()}`,
    label,
    unusedTone(view),
    anchors,
  );
  if (!result) {
    return;
  }
  const ok = await persistFile(view, result.file);
  if (!ok) {
    setLinkNotice(linksError.value ?? "拆分失败。", "danger");
    return;
  }
  selectedRegionId.value = result.newRegionId;
  selection.removeAllRanges();
  theorySelection.value = null;
  setLinkNotice(`已拆分区域「${region.label}」，新增「${label}」。`, "success");
}

async function mergeEditingRegion() {
  const view = linksView.value;
  const editing = regionEditingId.value
    ? view?.file.regions.find((item) => item.id === regionEditingId.value)
    : undefined;
  const targetId = mergeTargetId.value;
  if (!view || !editing || !targetId) {
    return;
  }
  if (!mergeConfirm.value) {
    mergeConfirm.value = true;
    return;
  }
  const target = currentRegions.value.find((item) => item.id === targetId);
  const container = documentContainer();
  if (!target || target.theory.path !== editing.theory.path) {
    regionError.value = "只能合并同一文档中的区域。";
    return;
  }
  if (!container) {
    regionError.value = "文档尚未就绪，暂时无法合并。";
    return;
  }
  const ranges: { start: Range; end: Range }[] = [];
  for (const region of [editing, target]) {
    const start = resolveQuote(container, region.theory.start);
    const end = resolveQuote(container, region.theory.end);
    if (!start || !end) {
      regionError.value = `区域「${region.label}」在正文中无法定位，无法合并。`;
      return;
    }
    ranges.push({ start: start.range, end: end.range });
  }
  const [first, second] = ranges;
  const firstStart =
    first.start.compareBoundaryPoints(Range.START_TO_START, second.start) <= 0
      ? first.start
      : second.start;
  const lastEnd =
    first.end.compareBoundaryPoints(Range.END_TO_END, second.end) >= 0
      ? first.end
      : second.end;
  const union = document.createRange();
  union.setStart(firstStart.startContainer, firstStart.startOffset);
  union.setEnd(lastEnd.endContainer, lastEnd.endOffset);
  const anchors = captureRegionAnchors(container, union);
  if (!anchors) {
    regionError.value = "无法计算合并后的区域范围。";
    return;
  }
  const start = { ...anchors.start, hash: await quoteHash(anchors.start.text) };
  const end = { ...anchors.end, hash: await quoteHash(anchors.end.text) };
  const moved = view.file.links.filter((link) => link.regionId === editing.id).length;
  const ok = await persistFile(
    view,
    mergeRegions(view.file, editing.id, target.id, { start, end }),
  );
  if (!ok) {
    regionError.value = linksError.value ?? "合并失败。";
    return;
  }
  selectedRegionId.value = target.id;
  closeRegionForm();
  setLinkNotice(`已将「${editing.label}」并入「${target.label}」，移动 ${moved} 条关联。`, "success");
}

async function undoLastChange() {
  const view = linksView.value;
  const snapshot = undoStack.value[undoStack.value.length - 1];
  if (!view || !snapshot || saving.value) {
    return;
  }
  const current = view.file;
  const ok = await persistFile(view, snapshot, false);
  if (ok) {
    undoStack.value = undoStack.value.slice(0, -1);
    redoStack.value = pushUndo(redoStack.value, current);
    acknowledgeEdit("已撤销上一步改动。");
  }
}

async function redoLastChange() {
  const view = linksView.value;
  const snapshot = redoStack.value[redoStack.value.length - 1];
  if (!view || !snapshot || saving.value) {
    return;
  }
  const current = view.file;
  const ok = await persistFile(view, snapshot, false);
  if (ok) {
    redoStack.value = redoStack.value.slice(0, -1);
    undoStack.value = pushUndo(undoStack.value, current);
    acknowledgeEdit("已重做上一步改动。");
  }
}

function onRegionMenuKeydown(event: KeyboardEvent) {
  const menu = event.currentTarget as HTMLElement;
  const buttons = Array.from(menu.querySelectorAll<HTMLButtonElement>(".doc-region-menu-item, .doc-region"));
  if (buttons.length === 0) {
    return;
  }
  const current = buttons.indexOf(document.activeElement as HTMLButtonElement);
  let next = -1;
  if (event.key === "ArrowDown") {
    next = (current + 1) % buttons.length;
  } else if (event.key === "ArrowUp") {
    next = (current - 1 + buttons.length) % buttons.length;
  } else if (event.key === "Home") {
    next = 0;
  } else if (event.key === "End") {
    next = buttons.length - 1;
  } else if (event.key === "Escape" && menu.id === "doc-region-menu") {
    regionMenuOpen.value = false;
    moreButton.value?.focus();
    return;
  } else {
    return;
  }
  event.preventDefault();
  buttons[next].focus();
}
type NoticeTone = "success" | "danger" | "info";
const linkNotice = ref<string | null>(null);
const linkNoticeTone = ref<NoticeTone>("info");
const receipt=ref("");
let receiptTimer=0;
function acknowledgeEdit(text:string) {
  if (!props.compactFeedback || reviewOpen.value) return setLinkNotice(text,"success");
  if (linkNoticeTone.value==="success") linkNotice.value=null;
  receipt.value=text;
  window.clearTimeout(receiptTimer);
  receiptTimer=window.setTimeout(()=>{receipt.value="";},2400);
}

function setLinkNotice(text: string, tone: NoticeTone = "info") {
  linkNotice.value = text;
  linkNoticeTone.value = tone;
}

const linkNoticeToneLabel = computed(() =>
  linkNoticeTone.value === "success"
    ? "成功"
    : linkNoticeTone.value === "danger"
      ? "错误"
      : "提示",
);
const linksView = ref<TheoryLinksView | null>(null);
let linksRoot: string | null = null;
let projectGeneration = 0;
let linksGeneration = 0;
let codeSelectionGeneration = 0;
let partitionRequest = 0;
let currentLinksGeneration = 0;
let skipContextFocus = false;
watch(() => workspace.state.project?.root, () => { projectGeneration++; }, { flush: "sync" });
watch(() => workspace.state.codeSelection, () => { codeSelectionGeneration++; }, { flush: "sync" });
function currentLinks(view: TheoryLinksView | null, generation: number): boolean {
  return !!view && view === linksView.value && linksRoot === workspace.state.project?.root && generation === projectGeneration && currentLinksGeneration === linksGeneration;
}

interface CodeLinkSnapshot {
  selection: CodeSelection;
  root: string;
  projectGeneration: number;
  selectionGeneration: number;
  view: TheoryLinksView;
  linksGeneration: number;
}

function captureCodeLinkSnapshot(): CodeLinkSnapshot | null {
  const selection = workspace.state.codeSelection;
  const root = workspace.state.project?.root;
  const view = linksView.value;
  if (!selection?.text.trim() || !root || !view) {
    return null;
  }
  return {
    selection: { ...selection },
    root,
    projectGeneration,
    selectionGeneration: codeSelectionGeneration,
    view,
    linksGeneration,
  };
}

/** Revalidate every frozen input after each await and before the registry write. */
function codeLinkSnapshotProblem(snapshot: CodeLinkSnapshot): string | null {
  if (snapshot.root !== workspace.state.project?.root || snapshot.projectGeneration !== projectGeneration) {
    return "项目已切换，未保存关联；请重新选择代码。";
  }
  const current = workspace.state.codeSelection;
  if (
    snapshot.selectionGeneration !== codeSelectionGeneration ||
    !current ||
    current.path !== snapshot.selection.path ||
    current.startLine !== snapshot.selection.startLine ||
    current.endLine !== snapshot.selection.endLine ||
    current.text !== snapshot.selection.text
  ) {
    return "代码选区已改变，未保存关联；请重新选择代码。";
  }
  if (
    !currentLinks(snapshot.view, snapshot.projectGeneration) ||
    snapshot.linksGeneration !== linksGeneration
  ) {
    return "关联数据已更新，未保存关联；请重试。";
  }
  return null;
}
const linksError = ref<string | null>(null);
const registryLoadError = ref<string | null>(null);
const registrySaveError = ref<string | null>(null);
const registryConflict = ref(false);
const registryWriteBlocked = ref(false);
const registryWarnings = computed(() => linksView.value?.warnings ?? []);
const registrySummary = computed(() => {
  const view = linksView.value;
  if (!view || !registryWarnings.value.length) return "";
  const { regions, links, evidence } = view.file;
  const loaded = regions.length + links.length + (evidence?.length ?? 0);
  return `已读取 ${loaded} 条，跳过 ${view.skippedRecords ?? registryWarnings.value.length} 条。修复后可写。`;
});
const theorySelection = ref<TheorySelection | null>(null);
const selectedRegionId = ref<string | null>(null);
const regionFormOpen = ref(false);
const cardMode = ref(false);
const libraryOpen = ref(false);
const cardPins = ref<InstanceType<typeof CardPins>>();
const hideAnnotations = ref(false);
const zoomTarget = ref<HTMLElement>();
const cards = computed(() => (linksView.value?.file.regions ?? []).filter(
  region => !region.muted && (region.summary.trim() || region.source === "user"),
));
function openCards() { libraryOpen.value = true; }
// Code-side comments belong to the connection. Include their paper anchors
// even for imported regions that have no separate card text.
const pinRegions = computed(() => {
  const file = linksView.value?.file;
  const noted = new Set(file?.links.filter(l=>!l.muted && l.note.trim()).map(l=>l.regionId));
  return (file?.regions ?? []).filter(r=>!r.muted && r.theory.path === workspace.state.theoryPath &&
    (r.summary.trim() || noted.has(r.id)));
});
const regionSummaryInput = ref<HTMLTextAreaElement>();
const {editor:cardEditor,style:cardPosition,prepare:anchorCard} = useNoteSurface(() => {
  const original = currentRegions.value.find(r => r.id === regionEditingId.value);
  if (quickCard.value && original && !saving.value && !regionError.value &&
      original.label === regionForm.value.label && original.summary === regionForm.value.summary) {
    closeRegionForm();
  }
});
const quickCard = ref(false);
function writeBlockCard(id: string) {
  if (remark.value) return focusRemark();
  if (regionFormOpen.value) return cardEditor.value?.querySelector("textarea")?.focus({preventScroll:true});
  const region = currentRegions.value.find(item => item.id === id);
  if (!region || saving.value) {
    setLinkNotice("原文块正在更新，请重新选择后再试。", "info");
    return;
  }
  hideAnnotations.value = false;
  anchorCard();
  quickCard.value = true;
  writeCard(region);
  void nextTick(() => regionSummaryInput.value?.focus({preventScroll:true}));
}
function writeCard(region?: TheoryRegion) {
  if (region) editRegion(region);
  else openRegionForm();
  cardMode.value = true;
  if (!quickCard.value) void nextTick(() => regionNameInput.value?.select());
}
const regionDraft = ref<TheorySelection | null>(null);
const regionEditingId = ref<string | null>(null);
const mergeTargetId = ref<string | null>(null);
const mergeConfirm = ref(false);
const regionForm = ref({
  kind: "definition" as RegionKind,
  label: "",
  summary: "",
  parentId: null as string | null,
});
const summaryBytes = computed(() => labelByteLength(regionForm.value.summary.trim()));
const summaryOver = computed(() => summaryBytes.value > REGION_SUMMARY_MAX_BYTES);
const regionError = ref<string | null>(null);
const reviewDrawer = ref<HTMLElement | null>(null);
const reviewTrigger = ref<HTMLButtonElement | null>(null);
const moreButton = ref<HTMLButtonElement | null>(null);
const moreMenuOpen = ref(false);
const reviewOpen = ref(false);
const reviewSelection = ref<TheorySelection | null>(null);
const reviewCode = ref<CodeSelection | null>(null);
const pendingDelete = ref<string | null>(null);
const saving = ref(false);

const regionKinds: { value: RegionKind; label: string }[] = [
  { value: "assumption", label: "假设" },
  { value: "definition", label: "定义" },
  { value: "derivation", label: "推导" },
  { value: "objective", label: "目标" },
  { value: "algorithm", label: "算法" },
  { value: "experiment", label: "实验" },
  { value: "caveat", label: "注意" },
];

const currentRegions = computed(() => {
  const path = workspace.state.theoryPath;
  if (!path) {
    return [];
  }
  return (linksView.value?.file.regions ?? []).filter(
    (region) => region.theory.path === path && !region.muted,
  );
});

const regionEntriesView = computed(() => regionEntries(currentRegions.value));

const mergeOptions = computed(() => {
  const editing = regionEditingId.value;
  if (!editing) return [];
  const blocked = descendantIds(currentRegions.value, editing);
  return currentRegions.value
    .filter((region) => region.id !== editing && !blocked.has(region.id))
    .map((region) => ({ id: region.id, label: region.label }));
});

const parentOptions = computed(() => {
  const editing = regionEditingId.value;
  const blocked = editing ? descendantIds(currentRegions.value, editing) : new Set<string>();
  return regionEntriesView.value
    .filter(({ region }) => region.id !== editing && !blocked.has(region.id))
    .map(({ region, depth }) => ({
      id: region.id,
      label: `${"— ".repeat(depth)}${region.label}`,
    }));
});

const docRegionHighlights = computed(() =>
  currentRegions.value.filter(region => !region.theory.area).map((region) => ({
    id: region.id,
    tone: regionTone(region.id, region.color),
    start: region.theory.start,
    end: region.theory.end,
  })),
);

const selectedRegion = computed(
  () =>
    currentRegions.value.find(
      (region) => region.id === selectedRegionId.value,
    ) ?? null,
);

const regionCardQuote = computed(() => {
  const editing = regionEditingId.value
    ? currentRegions.value.find((item) => item.id === regionEditingId.value)
    : null;
  return editing?.theory.start.text ?? theorySelection.value?.quote.text ?? "";
});

const canCreateRegion = computed(() =>
  Boolean(theorySelection.value && linksView.value && !saving.value),
);

const canLinkCode = computed(
  () =>
    Boolean(workspace.state.codeSelection?.text.trim()) &&
    Boolean(linksView.value) &&
    !saving.value,
);

const pickableRegions = computed(() =>
  (linksView.value?.file.regions ?? [])
    .filter((region) => !region.muted)
    .map((region) => ({
      id: region.id,
      label: region.label,
      path: region.theory.path,
    })),
);

async function refreshLinks(): Promise<boolean> {
  const request = ++linksGeneration;
  const generation = projectGeneration;
  linksRoot = null;
  linksError.value = null;
  registrySaveError.value = null;
  registryConflict.value = false;
  const load = bridge.loadTheoryLinks;
  if (!load) {
    linksView.value = null;
    return false;
  }
  const root = workspace.state.project?.root;
  if (!root) {
    linksView.value = null;
    return false;
  }
  try {
    const view = await load();
    if (request === linksGeneration && generation === projectGeneration && root === workspace.state.project?.root) {
      const previous = linksView.value;
      if (previous && (previous.exists !== view.exists || previous.hash !== view.hash)) {
        undoStack.value = [];
        redoStack.value = [];
      }
      linksRoot = root;
      currentLinksGeneration = request;
      linksView.value = view;
      linksError.value = null;
      registryLoadError.value = null;
      registryConflict.value = false;
      registryWriteBlocked.value = false;
      window.dispatchEvent(new Event("heron:registry-ready"));
      return true;
    }
  } catch (cause) {
    if (request === linksGeneration && generation === projectGeneration && root === workspace.state.project?.root) {
      registryLoadError.value = errorMessage(cause);
    }
  }
  return false;
}

async function reloadRegistryDetails() {
  const trigger = footerTrigger.value;
  const ok = await refreshLinks();
  if (!ok) {
    await nextTick();
    const retry = footerPanel.value?.querySelector<HTMLButtonElement>("[data-registry-retry]") ?? registryRetry.value;
    retry?.focus({ preventScroll: true });
    return;
  }
  if (footerDisclosure.value === "registry" && footerTrigger.value === trigger) {
    if (!registrySummary.value && !registrySaveError.value && !registryConflict.value) {
      closeFooterDisclosure();
    } else if (document.activeElement === document.body) {
      footerPanel.value?.focus({ preventScroll: true });
    }
  }
}

const selectionBar = ref<{ left: number; top: number } | null>(null);

function placeSelectionBar() {
  const selection = document.defaultView?.getSelection();
  if (!selection || selection.rangeCount === 0) {
    selectionBar.value = null;
    return;
  }
  const range = selection.getRangeAt(0);
  const rect = range.getBoundingClientRect();
  if (!rect || (rect.width === 0 && rect.height === 0)) {
    selectionBar.value = null;
    return;
  }
  const width = 200;
  const left = Math.min(
    Math.max(8, rect.left),
    Math.max(8, window.innerWidth - width - 8),
  );
  const top = rect.top > 52 ? rect.top - 42 : rect.bottom + 8;
  selectionBar.value = { left, top };
}

function onTheorySelection(value: TheorySelection | null) {
  theorySelection.value = value;
  if (value) {
    placeSelectionBar();
  } else {
    selectionBar.value = null;
  }
}

function closeRegionForm() {
  quickCard.value = false;
  cardMode.value = false;
  regionFormOpen.value = false;
  regionDraft.value = null;
  regionEditingId.value = null;
  regionError.value = null;
  mergeTargetId.value = null;
  mergeConfirm.value = false;
}

function newId(): string {
  const random =
    globalThis.crypto?.randomUUID?.() ??
    `${Date.now()}-${Math.random().toString(16).slice(2)}`;
  return random.replace(/[^a-zA-Z0-9]/g, "").slice(0, 40);
}

function isRegistryConflict(message: string): boolean {
  return message.includes("changed outside Heron") || message.includes("already exists; load it before saving") || message.includes("was removed outside Heron");
}

async function persistFile(
  view: TheoryLinksView,
  file: TheoryLinksView["file"],
  recordUndo = true,
  base = view,
): Promise<boolean> {
  if (saving.value || !currentLinks(view, projectGeneration)) {
    linksError.value = "关联数据已更新，请重试。";
    return false;
  }
  const root = workspace.state.project?.root;
  const generation = projectGeneration;
  const save = bridge.saveTheoryLinks;
  if (base.warnings?.length) {
    registrySaveError.value = null;
    registryConflict.value = false;
    registryWriteBlocked.value = true;
    linksError.value = "未保存。请修复 theory/links.yaml 中的无效记录并重新读取。";
    return false;
  }
  if (!save || !root) {
    linksError.value = "当前环境不支持保存关联。";
    registrySaveError.value = linksError.value;
    return false;
  }
  saving.value = true;
  linksError.value = null;
  try {
    const saved = await save(file, base.exists ? base.hash : null, root);
    if (generation !== projectGeneration || root !== workspace.state.project?.root) {
      return false;
    }
    const request = ++linksGeneration;
    linksRoot = root;
    currentLinksGeneration = request;
    linksView.value = saved;
    registryLoadError.value = null;
    registrySaveError.value = null;
    registryConflict.value = false;
    registryWriteBlocked.value = false;
    if (recordUndo) {
      const sameBase = view.exists === base.exists && view.hash === base.hash;
      undoStack.value = pushUndo(sameBase ? undoStack.value : [], base.file);
      redoStack.value = [];
    }
    window.dispatchEvent(new Event("heron-links-changed"));
    return true;
  } catch (cause) {
    if (generation === projectGeneration && root === workspace.state.project?.root) {
      const message = errorMessage(cause);
      if (isRegistryConflict(message)) {
        registrySaveError.value = null;
        linksError.value = "关联数据已更新，请重试。";
        const refreshed = await refreshLinks();
        if (refreshed && generation === projectGeneration && root === workspace.state.project?.root) {
          linksError.value = "关联数据已更新，请重试。";
          registryConflict.value = true;
          window.dispatchEvent(new Event("heron-links-changed"));
        }
      } else {
        linksError.value = message;
        registrySaveError.value = message;
      }
    }
    return false;
  } finally {
    saving.value = false;
  }
}

function onRegistrySaveRequest(event: Event) {
  const request = (event as CustomEvent<RegistrySaveRequest>).detail;
  if (request.handled) {
    return;
  }
  const root = workspace.state.project?.root;
  if (!root || request.projectRoot !== root || linksRoot !== root) {
    return;
  }
  request.handled = true;
  const view = linksView.value;
  if (!view) {
    linksError.value = "理论关联面板尚未就绪，请打开双栏视图后重试。";
    request.resolve(false);
    return;
  }
  void persistFile(view, request.file, true, request.base).then(request.resolve);
}

const regionCard = ref<{ left: number; top: number } | null>(null);
const regionNameInput = ref<HTMLInputElement | null>(null);
const regionCardStyle = computed(() =>
  regionCard.value
    ? { left: `${regionCard.value.left}px`, top: `${regionCard.value.top}px` }
    : {},
);

function openRegionForm() {
  if (!theorySelection.value) {
    setLinkNotice("先在正文中选择一段文字。", "info");
    return;
  }
  if (!linksView.value) {
    setLinkNotice(linksError.value ?? "关联文件尚未加载。", "danger");
    return;
  }
  regionDraft.value = theorySelection.value;
  regionEditingId.value = null;
  mergeTargetId.value = null;
  mergeConfirm.value = false;
  regionForm.value = {
    kind: "definition",
    label: defaultRegionLabel(theorySelection.value.quote.text),
    summary: "",
    parentId: null,
  };
  regionError.value = null;
  regionFormOpen.value = true;
  const anchor = selectionBar.value ?? {
    left: Math.max(16, window.innerWidth / 2 - 190),
    top: 96,
  };
  const width = 372;
  regionCard.value = {
    left: Math.max(12, Math.min(anchor.left, window.innerWidth - width - 12)),
    top: Math.min(anchor.top + 6, Math.max(12, window.innerHeight - 420)),
  };
  void nextTick(() => regionNameInput.value?.focus());
}

function unusedTone(view: TheoryLinksView): number {
  const used = new Set(
    view.file.regions.flatMap((item) => (item.color === null ? [] : [item.color])),
  );
  let tone = 0;
  while (tone < 7 && used.has(tone)) {
    tone += 1;
  }
  return tone;
}

async function saveRegion() {
  const selection = regionDraft.value;
  const view = linksView.value;
  const path = workspace.state.theoryPath;
  if (!view || !path || (!selection && !regionEditingId.value)) {
    return;
  }
  if (summaryOver.value) { regionSummaryInput.value?.focus(); return; }
  const label = regionForm.value.label.trim();
  if (!label) {
    regionError.value = "请填写区域名称。";
    return;
  }
  if (labelByteLength(label) > REGION_LABEL_MAX_BYTES) {
    regionError.value = "名称超过 200 字节（约 66 个汉字），请缩短后保存。";
    return;
  }
  const editing = regionEditingId.value
    ? view.file.regions.find((item) => item.id === regionEditingId.value)
    : undefined;
  if (editing) {
    const blocked = descendantIds(currentRegions.value, editing.id);
    const parentId =
      regionForm.value.parentId &&
      regionForm.value.parentId !== editing.id &&
      !blocked.has(regionForm.value.parentId) &&
      currentRegions.value.some((item) => item.id === regionForm.value.parentId)
        ? regionForm.value.parentId
        : null;
    const now = new Date().toISOString();
    const ok = await persistFile(view, {
      ...view.file,
      regions: view.file.regions.map((item) =>
        item.id === editing.id
          ? {
              ...item,
              kind: regionForm.value.kind,
              label,
              summary: regionForm.value.summary.trim(),
              parentId,
              updatedAt: now,
            }
          : item,
      ),
    });
    if (!ok) {
      regionError.value = linksError.value ?? "保存失败。";
      return;
    }
    if (cardMode.value) void nextTick(() => cardPins.value?.showSaved(editing.id));
    closeRegionForm();
    acknowledgeEdit(`已更新「${label}」`);
    return;
  }
  if (!selection) {
    return;
  }
  let anchors;
  try {
    anchors = await anchorsFromSelection(selection);
  } catch (cause) {
    regionError.value = errorMessage(cause);
    return;
  }
  const now = new Date().toISOString();
  const region: TheoryRegion = {
    id: `reg_${newId()}`,
    parentId: null,
    theory: {
      path,
      heading: [],
      ...anchors,
    },
    kind: regionForm.value.kind,
    label,
    summary: regionForm.value.summary.trim(),
    source: "user",
    review: "confirmed",
    muted: false,
    color: unusedTone(view),
    createdAt: now,
    updatedAt: now,
  };
  const ok = await persistFile(view, {
    ...view.file,
    regions: [...view.file.regions, region],
  });
  if (!ok) {
    regionError.value = linksError.value ?? "保存失败。";
    return;
  }
  selectedRegionId.value = region.id;
  if (cardMode.value) void nextTick(() => cardPins.value?.showSaved(region.id));
  closeRegionForm();
  acknowledgeEdit(`已保存「${label}」`);
  document.defaultView?.getSelection()?.removeAllRanges();
}

const candidates = ref<CodeCandidate[] | null>(null);
const candidatesLoading = ref(false);

function editRegion(region: TheoryRegion) {
  regionEditingId.value = region.id;
  regionDraft.value = null;
  mergeTargetId.value = null;
  mergeConfirm.value = false;
  regionForm.value = {
    kind: region.kind,
    label: region.label,
    summary: region.summary,
    parentId:
      region.parentId && currentRegions.value.some((item) => item.id === region.parentId)
        ? region.parentId
        : null,
  };
  regionError.value = null;
  regionFormOpen.value = true;
  const width = 372;
  regionCard.value = {
    left: Math.max(12, window.innerWidth / 2 - width / 2),
    top: Math.max(12, Math.min(96, window.innerHeight - 420)),
  };
  if (!quickCard.value) void nextTick(() => regionNameInput.value?.focus());
}

const pendingRegionDelete = ref<string | null>(null);

async function deleteRegion(region: TheoryRegion) {
  const view = linksView.value;
  if (!view) {
    return;
  }
  if (view.file.regions.some((item) => item.parentId === region.id)) {
    setLinkNotice("该区域包含子区域，请先删除子区域。", "info");
    return;
  }
  const linkCount = view.file.links.filter(
    (link) => link.regionId === region.id,
  ).length;
  if (pendingRegionDelete.value !== region.id) {
    pendingRegionDelete.value = region.id;
    setLinkNotice(`再次点击「确认删除」：删除区域「${region.label}」会同时删除 ${linkCount} 条关联。`, "info");
    return;
  }
  const ok = await persistFile(view, {
    ...view.file,
    regions: view.file.regions.filter((item) => item.id !== region.id),
    links: view.file.links.filter((link) => link.regionId !== region.id),
    evidence: (view.file.evidence ?? []).filter(
      (item) => item.regionId !== region.id,
    ),
  });
  pendingRegionDelete.value = null;
  if (ok) {
    if (selectedRegionId.value === region.id) {
      selectedRegionId.value = null;
    }
    setLinkNotice(`已删除区域「${region.label}」${
      linkCount ? `及 ${linkCount} 条关联` : ""
    }`, "success");
  }
}
const candidateFiles = computed<CandidateFile[]>(() => {
  const index = algorithmIndex?.state.index;
  if (!index) {
    return [];
  }
  return index.modules.map((module) => ({
    path: module.path,
    module: {
      doc: module.doc,
      summary: module.summary,
      interfaces: module.interfaces,
    },
  }));
});

watch(selectedRegionId, () => {
  candidates.value = null;
  agentDrafts.value = null;
  pendingRegionDelete.value = null;
});

// The split workspace outlines the selected region and its linked code range.
watch(selectedRegionId, (id) => {
  window.dispatchEvent(
    new CustomEvent("heron-region-selected", {
      detail: { path: workspace.state.theoryPath, regionId: id },
    }),
  );
});

// Code-primary mode: the cursor entering a linked code range locates its theory
// region. Scrolling does not move the cursor, so wheel reading stays put.
watch(
  () => [workspace.state.selectedPath, workspace.state.activeLine, workspace.state.file] as const,
  ([path, line]) => {
    if (workMode?.mode.value !== "code" || !path || !linksView.value) {
      return;
    }
    const view = linksView.value;
    const hit = view.file.links.find(
      (link) =>
        !link.muted &&
        link.regionId &&
        link.code.path === path &&
        workspace.state.file?.path === path &&
        (() => {
          const range = resolveCodeRange(workspace.state.file!.content, link.code);
          return range.status !== "stale" && line >= range.start && line <= range.end;
        })(),
    );
    if (!hit?.regionId || hit.regionId === selectedRegionId.value) {
      return;
    }
    const region = view.file.regions.find((item) => item.id === hit.regionId);
    if (!region || region.theory.path !== workspace.state.theoryPath) {
      return;
    }
    openRegion(region);
  },
);

async function findCandidates() {
  const region = selectedRegion.value;
  if (!region) {
    return;
  }
  candidatesLoading.value = true;
  try {
    const quote = region.theory.start.text;
    // codebase-memory-mcp is the default locator; the local Python index fills
    // gaps when the external index is unavailable or excludes a file.
    const remotePromise = locateCode(quote, 5);
    if (candidateFiles.value.length === 0) {
      await algorithmIndex?.ensure();
    }
    const remote = memoryCandidates(await remotePromise);
    const local = suggestCodeCandidates(quote, candidateFiles.value, 5);
    candidates.value = mergeCodeCandidates(remote, local, 5);
    if (candidates.value.length === 0) {
      setLinkNotice(
        candidateFiles.value.length === 0 && !bridge?.codeMemoryLocate
          ? "算法索引尚未就绪，稍后再试。"
          : "没有找到候选实现；可在代码区手动选择区间后关联。",
        "info",
      );
    }
  } finally {
    candidatesLoading.value = false;
  }
}

async function locateCode(query: string, limit = 5): Promise<CodeLocation[]> {
  const locate = bridge?.codeMemoryLocate;
  if (!locate) return [];
  try {
    return await locate.call(bridge, query, limit);
  } catch {
    return [];
  }
}

async function candidatesForRegion(
  region: TheoryRegion,
  limit = 5,
): Promise<CodeCandidate[]> {
  const quote = region.theory.start.text;
  const remote = memoryCandidates(await locateCode(quote, limit));
  const local = suggestCodeCandidates(quote, candidateFiles.value, limit);
  return mergeCodeCandidates(remote, local, limit);
}

function jumpToCandidate(candidate: CodeCandidate) {
  workspace.selectCode(candidate.path);
  workspace.setActiveLine(candidate.start);
  candidates.value = null;
}

async function linkFromCandidate(
  region: TheoryRegion,
  candidate: CodeCandidate,
): Promise<TheoryLink> {
  const file = await bridge.readProjectFile(candidate.path);
  const text = file.content
    .split(/\r?\n/)
    .slice(candidate.start - 1, candidate.end)
    .join("\n");
  const code = await codeAnchorFromSelection({
    path: candidate.path,
    startLine: candidate.start,
    endLine: candidate.end,
    text: `${text}\n`,
  });
  const now = new Date().toISOString();
  return {
    id: `lnk_${newId()}`,
    regionId: region.id,
    role: "implements",
    theory: {
      path: region.theory.path,
      heading: region.theory.heading,
      quote: region.theory.start,
    },
    code,
    note: "",
    source: "user",
    review: "confirmed",
    muted: false,
    createdAt: now,
    updatedAt: now,
  };
}

async function linkCandidate(candidate: CodeCandidate) {
  const region = selectedRegion.value;
  const view = linksView.value;
  if (!region || !view) {
    return;
  }
  let link;
  try {
    link = await linkFromCandidate(region, candidate);
  } catch (cause) {
    setLinkNotice(errorMessage(cause), "danger");
    return;
  }
  const ok = await persistFile(view, {
    ...view.file,
    links: [...view.file.links, link],
  });
  if (ok) {
    candidates.value = null;
    setLinkNotice(`已关联 ${candidate.path} → ${region.label}`, "success");
  }
}

interface LinkProposal {
  region: TheoryRegion;
  candidate: CodeCandidate;
}

const linkProposals = ref<LinkProposal[] | null>(null);
const proposalsBusy = ref(false);

const unboundRegions = computed(() =>
  currentRegions.value.filter((region) => regionLinks(region).length === 0),
);

function nextUnbound() {
  const list = unboundRegions.value;
  if (list.length === 0) {
    setLinkNotice("所有区域都已绑定代码。", "info");
    return;
  }
  const index = list.findIndex((region) => region.id === selectedRegionId.value);
  openRegion(list[(index + 1) % list.length]);
}

async function suggestAllLinks() {
  proposalsBusy.value = true;
  try {
    if (candidateFiles.value.length === 0) {
      await algorithmIndex?.ensure();
    }
    if (candidateFiles.value.length === 0 && !bridge?.codeMemoryLocate) {
      setLinkNotice("算法索引尚未就绪，稍后再试。", "info");
      return;
    }
    const proposals: LinkProposal[] = [];
    let empty = 0;
    for (const region of unboundRegions.value) {
      const [top] = await candidatesForRegion(region, 1);
      if (top) {
        proposals.push({ region, candidate: top });
      } else {
        empty += 1;
      }
    }
    linkProposals.value = proposals.length ? proposals : null;
    if (proposals.length === 0) {
      setLinkNotice("没有找到可用的候选实现；可在代码区手动选择区间后关联。", "info");
      return;
    }
    setLinkNotice(`为 ${proposals.length} 个未绑定区域找到候选实现，请逐条确认${
      empty ? `；${empty} 个区域没有候选` : ""
    }。`, "info");
  } finally {
    proposalsBusy.value = false;
  }
}

function dismissProposal(proposal: LinkProposal) {
  const next = (linkProposals.value ?? []).filter((item) => item !== proposal);
  linkProposals.value = next.length ? next : null;
}

async function adoptProposal(proposal: LinkProposal) {
  const view = linksView.value;
  if (!view) {
    return;
  }
  let link;
  try {
    link = await linkFromCandidate(proposal.region, proposal.candidate);
  } catch (cause) {
    setLinkNotice(errorMessage(cause), "danger");
    return;
  }
  const ok = await persistFile(view, {
    ...view.file,
    links: [...view.file.links, link],
  });
  if (ok) {
    dismissProposal(proposal);
    setLinkNotice(`已关联 ${proposal.candidate.path} → ${proposal.region.label}`, "success");
  }
}

async function adoptAllProposals() {
  const view = linksView.value;
  const proposals = linkProposals.value;
  if (!view || !proposals?.length || proposalsBusy.value) {
    return;
  }
  proposalsBusy.value = true;
  const links: TheoryLink[] = [];
  const adopted: LinkProposal[] = [];
  let failed = 0;
  try {
    for (const proposal of proposals) {
      try {
        links.push(await linkFromCandidate(proposal.region, proposal.candidate));
        adopted.push(proposal);
      } catch {
        failed += 1;
      }
    }
    if (links.length === 0) {
      setLinkNotice("候选实现都无法读取；请重新选择区域或手动关联。", "danger");
      return;
    }
    const ok = await persistFile(view, {
      ...view.file,
      links: [...view.file.links, ...links],
    });
    if (ok) {
      const rest = proposals.filter((proposal) => !adopted.includes(proposal));
      linkProposals.value = rest.length ? rest : null;
      setLinkNotice(`已关联 ${links.length} 个区域${
        failed ? `，${failed} 个候选读取失败` : ""
      }`, "danger");
    }
  } finally {
    proposalsBusy.value = false;
  }
}

async function askAgentToExplain() {
  const selection = theorySelection.value;
  if (!agent || !selection) {
    return;
  }
  if (agent.state.running) {
    setLinkNotice("Agent 正在运行，等这一轮结束再试。", "info");
    return;
  }
  const region = selectedRegion.value;
  const links = region
    ? regionLinks(region).map((link) => ({
        path: link.code.path,
        start: link.code.start,
        end: link.code.end,
        role: linkRoleLabel(link.role),
      }))
    : [];
  agent.state.prompt = buildExplainRequest({
    theoryPath: workspace.state.theoryPath ?? "",
    quote: selection.quote.text,
    links,
  });
  setLinkNotice("已把这段原理发给 Agent，回答会出现在右侧对话里。", "success");
  await agent.send();
}

const agentDrafts = ref<AgentSuggestion[] | null>(null);
const agentBusy = ref(false);

function canAskAgent(): boolean {
  return Boolean(
    selectedRegion.value &&
      agent &&
      !agent.state.running &&
      !agentBusy.value,
  );
}

async function askAgentForAlignment() {
  const region = selectedRegion.value;
  if (!region || !agent) {
    return;
  }
  if (agent.state.running) {
    setLinkNotice("Agent 正在运行，等这一轮结束再试。", "info");
    return;
  }
  agentBusy.value = true;
  const locations = await locateCode(region.theory.start.text, 4);
  agent.state.prompt = buildAlignmentRequest({
    theoryPath: region.theory.path,
    quote: region.theory.start.text,
    codeRoots: workspace.state.project?.codeRoots,
    locations,
  });
  try {
    await agent.send();
  } finally {
    agentBusy.value = false;
  }
  const reply = [...agent.state.messages]
    .reverse()
    .find((message) => message.role === "agent");
  const suggestions = reply ? parseAgentSuggestions(reply.text) : [];
  candidates.value = null;
  if (suggestions.length === 0) {
    agentDrafts.value = null;
    setLinkNotice("AI 没有返回可用的对应草稿；可先用本地候选或手动关联。", "info");
    return;
  }
  agentDrafts.value = suggestions;
}

function dismissDraft(suggestion: AgentSuggestion) {
  const next = (agentDrafts.value ?? []).filter((item) => item !== suggestion);
  agentDrafts.value = next.length ? next : null;
}

interface PartitionDraftEntry {
  draft: PartitionDraft;
  location: PartitionLocation | null;
  issue: string | null;
}

const partitionDrafts = ref<PartitionDraftEntry[] | null>(null);
const partitionScope = ref<string | null>(null);
const partitionRequestScope = ref<PartitionScope | null>(null);
const partitionBusy = ref(false);

watch(partitionDrafts, (drafts) => {
  if (!drafts?.length) {
    partitionScope.value = null;
    partitionRequestScope.value = null;
    clearPartitionPreview();
  }
});

/** The element whose text nodes back quote anchors: Markdown or PDF pages. */
function documentContainer(): HTMLElement | null {
  return (
    scrollEl.value?.querySelector<HTMLElement>(".doc-markdown, .pdf-pages") ?? null
  );
}

const FIND_HIGHLIGHT = "doc-find";
type HighlightCtor = new (...ranges: Range[]) => unknown;
type HighlightRegistry = {
  set(name: string, value: unknown): void;
  delete(name: string): void;
};

function highlightSupport(): { registry: HighlightRegistry; Highlight: HighlightCtor } | null {
  const HighlightClass = (globalThis as { Highlight?: HighlightCtor }).Highlight;
  const registry = (CSS as unknown as { highlights?: HighlightRegistry }).highlights;
  return HighlightClass && registry ? { registry, Highlight: HighlightClass } : null;
}

function applyFindHighlights() {
  const support = highlightSupport();
  if (!support) return;
  if (!findMatches.value.length) {
    support.registry.delete(FIND_HIGHLIGHT);
    return;
  }
  support.registry.set(FIND_HIGHLIGHT, new support.Highlight(...findMatches.value));
}

function clearFindHighlights() {
  highlightSupport()?.registry.delete(FIND_HIGHLIGHT);
}

const PARTITION_HIGHLIGHT = "partition-preview";
let partitionPreviewTimer: number | undefined;

function clearPartitionPreview() {
  highlightSupport()?.registry.delete(PARTITION_HIGHLIGHT);
  if (partitionPreviewTimer !== undefined) {
    window.clearTimeout(partitionPreviewTimer);
    partitionPreviewTimer = undefined;
  }
}

/** Flash the resolved draft range in the document without selecting it. */
function previewPartitionDraft(entry: PartitionDraftEntry) {
  const container = documentContainer();
  const support = highlightSupport();
  if (!container || !support || !entry.location) return;
  const range = rangeFromOffsets(container, entry.location.start, entry.location.end);
  if (!range) return;
  support.registry.set(PARTITION_HIGHLIGHT, new support.Highlight(range));
  range.startContainer.parentElement?.scrollIntoView({ block: "center" });
  if (partitionPreviewTimer !== undefined) {
    window.clearTimeout(partitionPreviewTimer);
  }
  partitionPreviewTimer = window.setTimeout(clearPartitionPreview, 2500);
}

function revealFindMatch(index: number) {
  const range = findMatches.value[index];
  if (!range) return;
  const selection = window.getSelection();
  selection?.removeAllRanges();
  selection?.addRange(range);
  range.startContainer.parentElement?.scrollIntoView({ block: "center" });
}

function runFind(reset = true) {
  const container = documentContainer();
  findMatches.value = container ? findTextRanges(container, findQuery.value) : [];
  findIndex.value = reset ? 0 : Math.min(findIndex.value, Math.max(0, findMatches.value.length - 1));
  applyFindHighlights();
  revealFindMatch(findIndex.value);
}

function stepFind(delta: number) {
  if (!findMatches.value.length) {
    runFind();
    return;
  }
  const count = findMatches.value.length;
  findIndex.value = (findIndex.value + delta + count) % count;
  revealFindMatch(findIndex.value);
}

function openFind() {
  findOpen.value = true;
  void nextTick(() => findInput.value?.focus());
  if (findQuery.value) runFind();
}

function closeFind() {
  findOpen.value = false;
  window.getSelection()?.removeAllRanges();
  clearFindHighlights();
}

function scheduleFind() {
  window.clearTimeout(findTimer);
  findTimer = window.setTimeout(() => runFind(), 150);
}

function onFindKeydown(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229) {
    return;
  }
  if (event.key === "Enter") {
    event.preventDefault();
    stepFind(event.shiftKey ? -1 : 1);
  } else if (event.key === "Escape") {
    event.preventDefault();
    closeFind();
  }
}

// Later pages append matches, so keep the current index while text arrives.
function onPdfTextReady() {
  if (pendingFocusRegion && pdfBinary.value) tryFocusPendingRegion();
  refreshLinkStatus();
  revalidatePartitionDrafts();
  if (findOpen.value && findQuery.value.trim()) runFind(false);
}

function inEditableTarget(event: KeyboardEvent): boolean {
  const target = event.target instanceof Element ? event.target : null;
  return Boolean(
    target?.closest(".monaco-editor, input, textarea, select, [contenteditable=true]"),
  );
}

function onGlobalKeydown(event: KeyboardEvent) {
  if (event.key === "Escape" && footerDisclosure.value) {
    event.preventDefault();
    closeFooterDisclosure();
    return;
  }
  if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
  if (inEditableTarget(event)) return;
  if (event.key.toLowerCase() === "z" && event.shiftKey) {
    if (!redoStack.value.length) return;
    event.preventDefault();
    void redoLastChange();
    return;
  }
  if (event.key.toLowerCase() === "y") {
    if (!redoStack.value.length) return;
    event.preventDefault();
    void redoLastChange();
    return;
  }
  if (event.key.toLowerCase() === "z") {
    if (!undoStack.value.length) return;
    event.preventDefault();
    void undoLastChange();
    return;
  }
  if (event.key !== "f") return;
  if (!workspace.state.theoryPath) return;
  event.preventDefault();
  openFind();
}

function canPartition(): boolean {
  return Boolean(
    agent &&
      (workspace.state.theoryFile || pdfBinary.value) &&
      !agent.state.running &&
      !partitionBusy.value,
  );
}

function partitionTitle(): string {
  if (!agent) {
    return "先配置本地 Agent";
  }
  if (agent.state.running) {
    return "Agent 正在运行，等这一轮结束再试";
  }
  if (partitionBusy.value) {
    return "分区请求正在处理中";
  }
  const selected = theorySelection.value?.quote.text.trim().length ?? 0;
  if (selected >= PARTITION_SELECTION_MIN) {
    return "选择分区范围：整篇文档，或仅当前选段";
  }
  if (selected > 0) {
    return `当前选区只有 ${selected} 字，不足 ${PARTITION_SELECTION_MIN} 字；可对整篇文档分区，或扩大选区`;
  }
  return `选择分区范围：整篇文档，或先在正文中选择至少 ${PARTITION_SELECTION_MIN} 字`;
}

function partitionChildReason(mode: PartitionMode): string | undefined {
  if (!agent) {
    return "先配置本地 Agent";
  }
  if (agent.state.running) {
    return "Agent 正在运行，等这一轮结束再试";
  }
  if (partitionBusy.value) {
    return "分区请求正在处理中";
  }
  if (!workspace.state.theoryFile && !pdfBinary.value) {
    return "当前文档尚未加载完成";
  }
  if (mode === "selection") {
    const length = theorySelection.value?.quote.text.trim().length ?? 0;
    if (length === 0) {
      return "先在正文中选择一段文字";
    }
    if (length < PARTITION_SELECTION_MIN) {
      return `当前选区只有 ${length} 字，至少需要 ${PARTITION_SELECTION_MIN} 字`;
    }
  }
  return undefined;
}

function partitionMenuItems(): ContextMenuAction[] {
  return [
    {
      id: "toolbar:partition:document",
      label: "整篇文档",
      title: "让本地 Agent 对当前整篇文档分区；选区不会限制范围",
      disabledReason: partitionChildReason("document"),
      select: () => askAgentForPartition("document"),
    },
    {
      id: "toolbar:partition:selection",
      label: "仅当前选段",
      title: `只对当前选区分区（至少 ${PARTITION_SELECTION_MIN} 字）`,
      disabledReason: partitionChildReason("selection"),
      select: () => askAgentForPartition("selection"),
    },
  ];
}

async function askAgentForPartition(mode: PartitionMode = "auto") {
  const path = workspace.state.theoryPath;
  if (!agent || !path) {
    return;
  }
  if (agent.state.running) {
    setLinkNotice("Agent 正在运行，等这一轮结束再试。", "info");
    return;
  }
  const selection = theorySelection.value;
  if (mode === "selection" && !selection?.quote.text.trim()) {
    setLinkNotice("先在正文中选择一段文字。", "info");
    return;
  }
  // Anchors resolve against rendered text, so the agent must quote the
  // rendered document rather than the Markdown source. PDF text layers build
  // lazily, so wait for all pages before composing the prompt.
  const generation = projectGeneration;
  const request = ++partitionRequest;
  const isCurrent = () =>
    request === partitionRequest &&
    generation === projectGeneration &&
    workspace.state.theoryPath === path;
  partitionBusy.value = true;
  let drafts: PartitionDraft[] = [];
  try {
    const pdfReader = reader.value as { documentText?: () => Promise<string> } | null;
    const container = documentContainer();
    const text = (
      pdfReader?.documentText
        ? await pdfReader.documentText()
        : container?.innerText ?? workspace.state.theoryFile?.content ?? ""
    ).trim();
    if (!isCurrent()) {
      return;
    }
    if (!text) {
      setLinkNotice("正文尚未渲染完成，稍后再试。", "info");
      return;
    }
    const source = partitionSource({
      selection: selection?.quote.text,
      document: text,
      mode,
    });
    if (!isCurrent()) {
      return;
    }
    if (source.shortSelection) {
      setLinkNotice(`当前选区只有 ${source.originalLength} 字，不足以自动分区；请扩大选区，或明确对整篇文档分区。`, "info");
      return;
    }
    // Keep the selected document range with the request. Adoption resolves
    // draft quotes inside this scope instead of the whole document.
    const scope = capturePartitionScope(
      path,
      container,
      source.scoped ? selection : null,
      source,
    );
    if (!isCurrent()) {
      return;
    }
    partitionRequestScope.value = scope;
    agent.state.prompt = buildPartitionRequest({
      theoryPath: path,
      text: source.text,
      scoped: source.scoped,
      truncated: source.truncated,
    });
    await agent.send({
      partition: (reply) => {
        drafts = parsePartitionDrafts(reply);
        return drafts.length;
      },
    });
    if (!isCurrent()) {
      return;
    }
    if (drafts.length === 0) {
      partitionDrafts.value = null;
      partitionRequestScope.value = null;
      setLinkNotice("AI 没有返回可用的分区草稿；可继续手动建立区域。", "info");
      return;
    }
    partitionDrafts.value = reviewPartitionDrafts(drafts);
    partitionScope.value = source.scoped
      ? "仅当前选段"
      : source.truncated
        ? `仅文档前 ${source.text.length} 字符（原文 ${source.originalLength} 字符）`
        : "整篇文档";
    const needsReview = (partitionDrafts.value ?? []).filter((entry) => entry.issue).length;
    setLinkNotice(needsReview
      ? `AI 返回 ${drafts.length} 个分区草稿（${partitionScope.value}），${needsReview} 个需要复核。`
      : `AI 返回 ${drafts.length} 个分区草稿（${partitionScope.value}），请逐条确认。`, "info");
  } finally {
    if (request === partitionRequest) {
      partitionBusy.value = false;
    }
  }
}

function dismissPartitionDraft(entry: PartitionDraftEntry) {
  const next = (partitionDrafts.value ?? []).filter((item) => item !== entry);
  partitionDrafts.value = next.length ? next : null;
}

function closePartitionDrafts() {
  partitionDrafts.value = null;
}

/**
 * Single adoption and batch adoption share this check: resolve the request
 * scope once, then jointly locate every draft inside it. A draft that fails
 * keeps its review reason and never falls back to another occurrence.
 */
function checkPartitionDrafts(
  container: HTMLElement,
  drafts: PartitionDraft[],
): { location: PartitionLocation | null; reason: string | null }[] {
  const scope = partitionRequestScope.value;
  const resolution = scope
    ? resolvePartitionScope(container, scope, workspace.state.theoryPath)
    : { resolved: null, reason: "分区范围未保存，请重新请求 AI 分区。" };
  if (!resolution.resolved) {
    return drafts.map(() => ({ location: null, reason: resolution.reason }));
  }
  const { text, from, to, scoped } = resolution.resolved;
  const scopeName = scoped ? "选段" : "文档";
  return drafts.map((draft) =>
    locatePartitionDraft(text, from, to, draft.quote, draft.endQuote, scopeName),
  );
}

function reviewPartitionDrafts(drafts: PartitionDraft[]): PartitionDraftEntry[] {
  const container = documentContainer();
  if (!container) {
    return drafts.map((draft) => ({
      draft,
      location: null,
      issue: "正文尚未渲染完成，无法定位草稿。",
    }));
  }
  const checks = checkPartitionDrafts(container, drafts);
  return drafts.map((draft, index) => ({
    draft,
    location: checks[index].location,
    issue: checks[index].reason,
  }));
}

/** Re-check every draft after the document text or PDF layers change. */
function revalidatePartitionDrafts() {
  const entries = partitionDrafts.value;
  if (!entries?.length) return;
  const container = documentContainer();
  if (!container) return;
  const checks = checkPartitionDrafts(
    container,
    entries.map((entry) => entry.draft),
  );
  partitionDrafts.value = entries.map((entry, index) => ({
    ...entry,
    location: checks[index].location,
    issue: checks[index].reason,
  }));
}

function setPartitionIssue(entry: PartitionDraftEntry, issue: string) {
  const entries = partitionDrafts.value;
  if (!entries) return;
  partitionDrafts.value = entries.map((item) =>
    item.draft === entry.draft ? { ...item, location: null, issue } : item,
  );
}

async function regionFromLocation(
  draft: PartitionDraft,
  location: PartitionLocation,
  container: HTMLElement,
  path: string,
  tone: number,
): Promise<TheoryRegion | null> {
  const range = rangeFromOffsets(container, location.start, location.end);
  const anchors = range ? captureRegionAnchors(container, range) : null;
  if (!anchors) {
    return null;
  }
  const now = new Date().toISOString();
  return {
    id: `reg_${newId()}`,
    parentId: null,
    theory: {
      path,
      heading: [],
      start: { ...anchors.start, hash: await quoteHash(anchors.start.text) },
      end: { ...anchors.end, hash: await quoteHash(anchors.end.text) },
    },
    kind: draft.kind,
    label: draft.label,
    summary: draft.summary,
    source: "agent",
    review: "confirmed",
    muted: false,
    color: tone,
    createdAt: now,
    updatedAt: now,
  };
}

async function adoptPartitionEntries(entries: PartitionDraftEntry[]) {
  const view = linksView.value;
  const path = workspace.state.theoryPath;
  const container = documentContainer();
  if (!view || !path || !container || !entries.length || partitionBusy.value) return;
  partitionBusy.value = true;
  try {
    const checks = checkPartitionDrafts(container, entries.map((entry) => entry.draft));
    const used = new Set(view.file.regions.flatMap((item) => item.color === null ? [] : [item.color]));
    const regions: TheoryRegion[] = [];
    const adopted: PartitionDraft[] = [];
    for (let index = 0; index < entries.length; index += 1) {
      const entry = entries[index];
      const check = checks[index];
      if (!check.location) {
        setPartitionIssue(entry, check.reason ?? "无法定位草稿。 ");
        continue;
      }
      let tone = 0;
      while (tone < 7 && used.has(tone)) tone += 1;
      const region = await regionFromLocation(entry.draft, check.location, container, path, tone);
      if (!region) {
        setPartitionIssue(entry, "正文已变化，无法定位草稿。");
        continue;
      }
      used.add(tone);
      regions.push(region);
      adopted.push(entry.draft);
    }
    if (!regions.length) {
      setLinkNotice("草稿需要复核，未写入区域。", "info");
      return;
    }
    // Hashing yields to the event loop; verify all candidates again before writing.
    const finalChecks = checkPartitionDrafts(container, adopted);
    if (finalChecks.some((check, index) => {
      const initial = checks[entries.findIndex((entry) => entry.draft === adopted[index])].location;
      return !check.location || !initial || check.location.start !== initial.start || check.location.end !== initial.end;
    })) {
      revalidatePartitionDrafts();
      setLinkNotice("正文已变化，请复核草稿后重试。", "danger");
      return;
    }
    const ok = await persistFile(view, { ...view.file, regions: [...view.file.regions, ...regions] });
    if (ok) {
      const rest = (partitionDrafts.value ?? []).filter((entry) => !adopted.includes(entry.draft));
      partitionDrafts.value = rest.length ? rest : null;
      selectedRegionId.value = regions[regions.length - 1].id;
      setLinkNotice(`已采纳 ${regions.length} 个分区${entries.length > regions.length ? `，${entries.length - regions.length} 个需要复核` : ""}`, "success");
    }
  } finally {
    partitionBusy.value = false;
  }
}

function adoptPartitionDraft(entry: PartitionDraftEntry) {
  return adoptPartitionEntries([entry]);
}

function adoptAllPartitionDrafts() {
  return adoptPartitionEntries(partitionDrafts.value ?? []);
}

async function adoptSuggestionForRegion(
  region: TheoryRegion,
  suggestion: AgentSuggestion,
): Promise<boolean> {
  const view = linksView.value;
  if (!view) {
    return false;
  }
  let code;
  try {
    const file = await bridge.readProjectFile(suggestion.path);
    const text = file.content
      .split(/\r?\n/)
      .slice(suggestion.start - 1, suggestion.end)
      .join("\n");
    code = await codeAnchorFromSelection({
      path: suggestion.path,
      startLine: suggestion.start,
      endLine: suggestion.end,
      text: `${text}\n`,
    });
  } catch (cause) {
    setLinkNotice(errorMessage(cause), "danger");
    return false;
  }
  const now = new Date().toISOString();
  const link: TheoryLink = {
    id: `lnk_${newId()}`,
    regionId: region.id,
    role: "implements",
    theory: {
      path: region.theory.path,
      heading: region.theory.heading,
      quote: region.theory.start,
    },
    code,
    note: suggestion.evidence,
    source: "agent",
    review: "confirmed",
    muted: false,
    createdAt: now,
    updatedAt: now,
  };
  const ok = await persistFile(view, {
    ...view.file,
    links: [...view.file.links, link],
  });
  if (ok) {
    setLinkNotice(`已采纳 AI 草稿：${suggestion.path} → ${region.label}`, "success");
  }
  return ok;
}

async function adoptDraft(suggestion: AgentSuggestion) {
  const region = selectedRegion.value;
  if (!region) {
    return;
  }
  if (await adoptSuggestionForRegion(region, suggestion)) {
    dismissDraft(suggestion);
  }
}

interface BatchDraft {
  regionId: string;
  regionLabel: string;
  suggestion: AgentSuggestion;
}

const BATCH_LIMIT = 8;
const batchDrafts = ref<BatchDraft[]>([]);
const batchBusy = ref(false);
const batchCancel = ref(false);
const batchProgress = ref<{ done: number; total: number } | null>(null);

async function askAiForAllUnbound() {
  if (!agent) {
    return;
  }
  if (agent.state.running || batchBusy.value) {
    setLinkNotice("Agent 正在运行，等这一轮结束再试。", "info");
    return;
  }
  const queue = unboundRegions.value.slice(0, BATCH_LIMIT);
  if (!queue.length) {
    setLinkNotice("所有区域都已绑定代码。", "info");
    return;
  }
  batchDrafts.value = [];
  batchBusy.value = true;
  batchCancel.value = false;
  let empty = 0;
  try {
    for (const [index, region] of queue.entries()) {
      if (batchCancel.value) {
        break;
      }
      batchProgress.value = { done: index, total: queue.length };
      setLinkNotice(`AI 正在为 ${queue.length} 个区域找实现（${index + 1}/${queue.length}）：${region.label}`, "info");
      const before = agent.state.messages.length;
      const locations = await locateCode(region.theory.start.text, 4);
      agent.state.prompt = buildAlignmentRequest({
        theoryPath: region.theory.path,
        quote: region.theory.start.text,
        codeRoots: workspace.state.project?.codeRoots,
        locations,
      });
      try {
        await agent.send();
      } catch {
        empty += 1;
        continue;
      }
      const reply = [...agent.state.messages.slice(before)]
        .reverse()
        .find((message) => message.role === "agent");
      const suggestions = reply ? parseAgentSuggestions(reply.text) : [];
      if (!suggestions.length) {
        empty += 1;
        continue;
      }
      batchDrafts.value = [
        ...batchDrafts.value,
        {
          regionId: region.id,
          regionLabel: region.label,
          suggestion: suggestions[0],
        },
      ];
    }
  } finally {
    batchBusy.value = false;
    batchProgress.value = null;
  }
  const stopped = batchCancel.value ? "（已停止后续区域）" : "";
  setLinkNotice(`AI 批量找实现结束：${batchDrafts.value.length} 条草稿${
    empty ? `，${empty} 个区域没有结果` : ""
  }${stopped}。`, "info");
  batchCancel.value = false;
}

async function adoptBatchDraft(draft: BatchDraft) {
  const region = linksView.value?.file.regions.find(
    (item) => item.id === draft.regionId,
  );
  if (!region) {
    setLinkNotice("区域已不存在，这条草稿已作废。", "danger");
    batchDrafts.value = batchDrafts.value.filter((item) => item !== draft);
    return;
  }
  if (await adoptSuggestionForRegion(region, draft.suggestion)) {
    batchDrafts.value = batchDrafts.value.filter((item) => item !== draft);
  }
}

function dismissBatchDraft(draft: BatchDraft) {
  batchDrafts.value = batchDrafts.value.filter((item) => item !== draft);
}

function pickRegionForLink(snapshot: CodeLinkSnapshot) {
  pendingLinkSnapshot.value = snapshot;
  regionPickOpen.value = true;
}

function onRegionPicked(id: string) {
  regionPickOpen.value = false;
  const snapshot = pendingLinkSnapshot.value;
  pendingLinkSnapshot.value = null;
  if (!snapshot) {
    setLinkNotice("代码选区已失效，未保存关联；请重新选择代码。", "danger");
    return;
  }
  const region = snapshot.view.file.regions.find(
    (item) => item.id === id && !item.muted,
  );
  if (region) {
    void createLinkForRegion(region, snapshot);
  }
}

const pendingLinkSnapshot = ref<CodeLinkSnapshot | null>(null);

async function createLink() {
  const selection = workspace.state.codeSelection;
  if (!selection || !selection.text.trim()) {
    setLinkNotice("先在源码中选择一段代码。", "info");
    return;
  }
  if (!linksView.value) {
    setLinkNotice(linksError.value ?? "关联文件尚未加载。", "danger");
    return;
  }
  const snapshot = captureCodeLinkSnapshot();
  if (!snapshot) {
    setLinkNotice("关联文件尚未加载。", "danger");
    return;
  }
  if (!selectedRegion.value) {
    if (!pickableRegions.value.length) {
      setLinkNotice("还没有原理区域；先在论文中建立区域。", "info");
      return;
    }
    // Code-first flow: pick the target region from every document.
    pickRegionForLink(snapshot);
    return;
  }
  await createLinkForRegion(selectedRegion.value, snapshot);
}

async function createLinkForRegion(region: TheoryRegion, snapshot: CodeLinkSnapshot) {
  const problem = codeLinkSnapshotProblem(snapshot);
  if (problem) {
    setLinkNotice(problem, "danger");
    return;
  }
  const selection = snapshot.selection;
  const view = snapshot.view;
  if (selection.startLine < 1 || selection.endLine < selection.startLine) {
    setLinkNotice("代码选区无效，请重新选择。", "danger");
    return;
  }
  if (view.file.links.some(link => link.regionId === region.id && link.code.path === selection.path && link.code.start <= selection.endLine && link.code.end >= selection.startLine)) {
    setLinkNotice("该区域已有关联覆盖此代码选区，未重复创建。", "danger");
    return;
  }
  let code;
  try {
    code = await codeAnchorFromSelection(selection);
  } catch (cause) {
    setLinkNotice(errorMessage(cause), "danger");
    return;
  }
  const afterAnchor = codeLinkSnapshotProblem(snapshot);
  if (afterAnchor) {
    setLinkNotice(afterAnchor, "danger");
    return;
  }
  const now = new Date().toISOString();
  const link: TheoryLink = {
    id: `lnk_${newId()}`,
    regionId: region.id,
    role: "implements",
    theory: {
      path: region.theory.path,
      heading: region.theory.heading,
      quote: region.theory.start,
    },
    code,
    note: "",
    source: "user",
    review: "confirmed",
    muted: false,
    createdAt: now,
    updatedAt: now,
  };
  const ok = await persistFile(view, {
    ...view.file,
    links: [...view.file.links, link],
  });
  setLinkNotice(ok
    ? `已关联 ${selection.path} → ${region.label}`
    : (linksError.value ?? "保存失败。"), ok ? "success" : "danger");
}

function pointerAnchor(event: MouseEvent): { x: number; y: number } {
  return { x: event.clientX, y: event.clientY };
}

function elementAnchor(element: HTMLElement): { x: number; y: number } {
  const bounds = element.getBoundingClientRect();
  return { x: bounds.left, y: bounds.bottom };
}

function isContextMenuKey(event: KeyboardEvent): boolean {
  return event.key === "ContextMenu" || (event.shiftKey && event.key === "F10");
}

function isTextEditingTarget(target: EventTarget | null): boolean {
  return target instanceof Element && Boolean(
    target.closest("input, textarea, select, [contenteditable=true]"),
  );
}

function currentTheorySelection(): {
  selection: TheorySelection;
  range: Range;
} | null {
  const container = documentContainer();
  const selection = window.getSelection();
  if (
    !container ||
    !selection ||
    selection.rangeCount === 0 ||
    selection.isCollapsed
  ) {
    return null;
  }
  const range = selection.getRangeAt(0);
  if (!container.contains(range.commonAncestorContainer)) {
    return null;
  }
  const quote = captureQuote(container, range);
  const anchors = captureRegionAnchors(container, range);
  return quote && anchors
    ? { selection: { quote, start: anchors.start, end: anchors.end }, range }
    : null;
}

async function copyTheorySelection() {
  const text = theorySelection.value?.quote.text ?? "";
  const copy = bridge.copyText;
  if (!text) {
    return;
  }
  if (!copy) {
    setLinkNotice("当前环境不支持复制。", "danger");
    return;
  }
  try {
    await copy(text);
    setLinkNotice("已复制选区文字。", "success");
  } catch (cause) {
    setLinkNotice(`复制失败：${errorMessage(cause)}`, "danger");
  }
}

async function copyTheoryLatex(range: Range) {
  const latex = latexForSelection(range);
  if (!latex || !bridge.copyText) return;
  try {
    await bridge.copyText(latex);
    setLinkNotice("已复制原始 LaTeX 公式。", "success");
  } catch (cause) { setLinkNotice(`复制失败：${errorMessage(cause)}`, "danger"); }
}

function theoryComparisonPrompt(intent: TheoryAiIntent = "explain"): string {
  const current = theorySelection.value;
  if (!current) return "";
  const region = selectedTheoryRegion.value;
  const links = region ? linksForRegion(region).map(link => ({ path: link.code.path, start: link.code.start, end: link.code.end, role: linkRoleLabel(link.role) })) : [];
  return buildExplainRequest({ theoryPath: workspace.state.theoryPath ?? "", quote: current.quote.text, links, intent });
}

async function askTheoryIntent(intent: TheoryAiIntent) {
  if (!agent || !theorySelection.value) return;
  if (!agent.configured.value) { agent.openSettings(); setLinkNotice("请先配置本地 Agent。", "info"); return; }
  if (agent.state.running) { setLinkNotice("Agent 正在处理上一项请求。", "info"); return; }
  agent.state.prompt = theoryComparisonPrompt(intent);
  setLinkNotice("正在请求 Agent；请在 Agent 面板查看结果。", "info");
  await agent.send().catch((cause: unknown) => { setLinkNotice(errorMessage(cause), "danger"); });
}

function handoffTheorySelection() {
  if (!agent || !theorySelection.value) return;
  if (!agent.configured.value) { agent.openSettings(); setLinkNotice("请先配置本地 Agent。", "info"); return; }
  agent.state.prompt = theoryComparisonPrompt("compare");
  setLinkNotice("选区及上下文已填入 Agent 输入框，尚未发送。", "info");
}

function moreMenuItems(): ContextMenuEntry[] {
  const hasToc = Boolean(tocHeadings.value.length || pdfBookmarks.value.length);
  const directoryTitle = pdfBinary.value ? "PDF 书签" : "文档目录";
  const regionTitle = theorySelection.value
    ? "用当前选区建立原理区域"
    : "先在正文中选择一段文字";
  const regionReason = canCreateRegion.value
    ? undefined
    : theorySelection.value
      ? saving.value
        ? "正在保存关联"
        : (linksError.value ?? "关联文件尚未加载。")
      : regionTitle;
  const items: ContextMenuEntry[] = [
    {
      id: "toolbar:toc",
      label: "目录",
      title: hasToc ? directoryTitle : "文档没有目录",
      disabledReason: hasToc ? undefined : "文档没有目录",
      select: toggleToc,
    },
    {
      id: "toolbar:find",
      label: "查找",
      title: "在文档中查找（Ctrl/Cmd+F）",
      shortcut: "Ctrl/Cmd+F",
      select: () => {
        skipContextFocus = true;
        openFind();
      },
    },
  ];
  if (agent) {
    const partitionReason = canPartition() ? undefined : partitionTitle();
    items.push({
      id: "toolbar:partition",
      label: partitionBusy.value ? "分区中…" : "AI 分区",
      title: partitionTitle(),
      disabledReason: partitionReason,
      children: partitionMenuItems(),
    });
  }
  items.push({
    id: "toolbar:region",
    label: "建区域",
    title: regionTitle,
    disabledReason: regionReason,
    select: openRegionForm,
  });
  const linkReason = !workspace.state.codeSelection?.text.trim()
    ? "先在源码中选择一段代码"
    : !linksView.value
      ? (linksError.value ?? "关联文件尚未加载。")
      : saving.value
        ? "正在保存关联"
        : undefined;
  items.push({
    id: "toolbar:link-code",
    label: "关联代码",
    title: selectedRegion.value
      ? workspace.state.codeSelection?.text.trim()
        ? "把当前代码选区关联到选中区域"
        : "先在源码中选择一段代码"
      : workspace.state.codeSelection?.text.trim()
        ? "把当前代码选区关联到任一原理区域"
        : "先在源码中选择一段代码",
    disabledReason: linkReason,
    select: createLink,
  });
  if (undoStack.value.length) {
    items.push({
      id: "toolbar:undo",
      label: "撤销",
      title: "撤销上一步关联或区域改动（Ctrl/Cmd+Z）",
      shortcut: "Ctrl/Cmd+Z",
      disabledReason: saving.value ? "正在保存关联" : undefined,
      select: undoLastChange,
    });
  }
  if (redoStack.value.length) {
    items.push({
      id: "toolbar:redo",
      label: "重做",
      title: "重做上一步撤销（Ctrl/Cmd+Shift+Z）",
      shortcut: "Ctrl/Cmd+Shift+Z",
      disabledReason: saving.value ? "正在保存关联" : undefined,
      select: redoLastChange,
    });
  }
  items.push(
    { kind: "separator", id: "toolbar:overview-separator" },
    {
      id: "toolbar:overview",
      label: "总览",
      title: "所有理论文档的分区与关联覆盖，点击区域可跳转",
      select: () => { overviewOpen.value = true; },
    },
    {
      id: "toolbar:regions",
      label: `原理区域 ${currentRegions.value.length}`,
      title: "打开当前文档的原理区域列表",
      select: () => {
        const button = moreButton.value;
        if (button) openFooterDisclosure("regions", button);
      },
    },
    {
      id: "toolbar:links",
      label: `关联代码 ${linkCount.value}`,
      title: "打开当前文档的关联代码列表",
      select: () => {
        const button = moreButton.value;
        if (button) openFooterDisclosure("links", button);
      },
    },
  );
  if (registryLinks.value.length || reviewLinks.value.length || currentRegions.value.length) {
    items.push({
      id: "toolbar:review",
      label: "复核关联",
      title: attentionLinks.value.length
        ? `${attentionLinks.value.length} 条关联需要复核`
        : "复核或管理当前文档的关联",
      select: openLinkReview,
    });
  }
  if (cards.value.length) items.push({
    id:"toolbar:notes", label:hideAnnotations.value ? "显示原文批注" : "隐藏原文批注",
    select:()=>{hideAnnotations.value=!hideAnnotations.value;},
  });
  if (props.workspaceTools.length) {
    items.push({ kind: "separator", id: "toolbar:workspace-separator" }, ...props.workspaceTools);
  }
  return items;
}

function openMoreMenu(): void {
  const button = moreButton.value;
  if (!button) {
    return;
  }
  contextMenuLinkId.value = null;
  skipContextFocus = false;
  moreMenuOpen.value = true;
  contextMenu.value = {
    anchor: elementAnchor(button),
    items: moreMenuItems(),
    returnFocus: button,
    ariaLabel: "更多文档操作",
  };
}

const selectedTheoryRegion = ref<TheoryRegion | null>(null);

function regionAtSelection(range: Range): TheoryRegion | null {
  const container = scrollEl.value;
  const regions = linksView.value?.file.regions ?? [];
  return regions.filter(region => !region.muted && region.theory.path === workspace.state.theoryPath).filter(region => {
    const start = container && resolveQuote(container, region.theory.start)?.range;
    const end = container && resolveQuote(container, region.theory.end)?.range;
    if (!start || !end) return false;
    return start.compareBoundaryPoints(Range.START_TO_START, range) <= 0 && end.compareBoundaryPoints(Range.END_TO_END, range) >= 0;
  }).sort((a, b) => a.theory.start.text.length - b.theory.start.text.length)[0] ?? null;
}

function focusSelectedLink(link: TheoryLink) {
  openLinkReview();
  void nextTick(() => document.querySelector<HTMLElement>(`[data-review-link-id="${link.id}"]`)?.scrollIntoView({ block: "nearest" }));
}

function linksForRegion(region: TheoryRegion | null): TheoryLink[] {
  if (!region) return [];
  return (linksView.value?.file.links ?? []).filter(
    (link) => !link.muted && link.regionId === region.id,
  );
}

function linkCodeForSelection(region: TheoryRegion | null) {
  if (region) {
    selectedRegionId.value = region.id;
  }
  void createLink();
}

function findImplementationForSelection(region: TheoryRegion | null) {
  if (!region) {
    setLinkNotice("先在选区上创建理论区域，再查找对应实现。", "info");
    return;
  }
  selectedRegionId.value = region.id;
  findCandidates();
}

function editRegionForSelection(region: TheoryRegion) {
  selectedRegionId.value = region.id;
  editRegion(region);
}

function splitRegionForSelection(region: TheoryRegion) {
  selectedRegionId.value = region.id;
  void splitSelectedRegion();
}

function selectionMenuItems(range: Range): ContextMenuEntry[] {
  const region = regionAtSelection(range);
  selectedTheoryRegion.value = region;
  const regionLinks = linksForRegion(region);
  const firstRegionLink = regionLinks[0] ?? null;
  const latex = latexForSelection(range);
  const codeSelected = Boolean(workspace.state.codeSelection?.text.trim());
  const regionReason = !linksView.value
    ? (linksError.value ?? "关联文件尚未加载。")
    : saving.value
      ? "正在保存关联"
      : undefined;
  const linkReason = !codeSelected
    ? "先在源码中选择一段代码"
    : !linksView.value
      ? (linksError.value ?? "关联文件尚未加载。")
      : saving.value
        ? "正在保存关联"
        : undefined;
  const findReason = !region
    ? "先在选区上创建理论区域，再查找对应实现"
    : regionReason;
  const items: ContextMenuEntry[] = [
    { id: "selection:copy", label: "复制选区", disabledReason: bridge.copyText ? undefined : "当前环境不支持复制", select: copyTheorySelection },
  ];
  if (latex) {
    items.push({ id: "selection:latex", label: "复制 LaTeX", disabledReason: bridge.copyText ? undefined : "当前环境不支持复制", select: () => copyTheoryLatex(range) });
  }
  items.push(
    { kind: "separator", id: "selection:association-separator" },
    { id: "selection:region", label: "创建理论区域", disabledReason: regionReason, select: openRegionForm },
    { id: "selection:link", label: "关联代码", disabledReason: linkReason, select: () => linkCodeForSelection(region) },
    { id: "selection:find", label: "查找对应实现", disabledReason: findReason, select: () => findImplementationForSelection(region) },
  );
  if (region) {
    items.push({
      id: "selection:edit-region",
      label: "编辑区域",
      title: "修改区域类型、名称和摘要",
      disabledReason: regionReason,
      select: () => editRegionForSelection(region),
    });
    if (theorySelection.value) {
      items.push({
        id: "selection:split-region",
        label: "拆分区域",
        title: "以当前选区的起点为界，把区域拆成前后两个",
        disabledReason: regionReason,
        select: () => splitRegionForSelection(region),
      });
    }
  }
  if (firstRegionLink) {
    items.push(
      { id: "selection:focus-link", label: "定位关联代码", title: "在源码中打开这条关联", select: () => openRegistryLink(firstRegionLink) },
      {
        id: "selection:edit-link",
        label: regionLinks.length > 1 ? `管理 ${regionLinks.length} 条关联` : "编辑关联",
        title: "在复核面板中编辑关联角色、说明或解除关联",
        select: () => focusSelectedLink(firstRegionLink),
      },
    );
    const unlinkReason = saving.value ? "正在保存关联" : undefined;
    if (regionLinks.length === 1) {
      items.push({
        id: "selection:unlink",
        label: pendingDelete.value === firstRegionLink.id ? "确认解除关联" : "解除关联",
        danger: true,
        disabledReason: unlinkReason,
        select: () => requestLinkDelete(firstRegionLink),
      });
    } else {
      items.push({
        id: "selection:unlink",
        label: "解除关联",
        danger: true,
        disabledReason: unlinkReason,
        children: regionLinks.map((link) => ({
          id: `selection:unlink:${link.id}`,
          label: pendingDelete.value === link.id
            ? `确认解除 ${link.code.path} L${link.code.start}–L${link.code.end}`
            : `${link.code.path} L${link.code.start}–L${link.code.end}`,
          danger: true,
          select: () => requestLinkDelete(link),
        })),
      });
    }
  }
  if (agent) {
    items.push(
      { kind: "separator", id: "selection:agent-separator" },
      {
        id: "selection:ai",
        label: "AI 解读",
        title: "只把当前选区、文档位置和已有关联发给本地 Agent",
        children: [
          { id: "selection:ai:explain", label: "解释理论", select: () => askTheoryIntent("explain") },
          { id: "selection:ai:derive", label: "推导公式", select: () => askTheoryIntent("derive") },
          { id: "selection:ai:symbols", label: "解释符号与变量", select: () => askTheoryIntent("symbols") },
          { id: "selection:ai:pseudocode", label: "生成伪代码", select: () => askTheoryIntent("pseudocode") },
          { id: "selection:ai:compare", label: "对照代码实现", select: () => askTheoryIntent("compare") },
        ],
      },
      { id: "selection:handoff", label: "发送至 Agent", select: handoffTheorySelection },
    );
  }
  items.push(
    { kind: "separator", id: "selection:extension-separator" },
    {
      id: "selection:note",
      label: region?.summary.trim() ? "编辑笔记" : "添加笔记",
      title: "在这段原文旁贴卡片",
      disabledReason: regionReason,
      select: () => writeCard(region ?? undefined),
    },
  );
  return items;
}

function openSelectionContextMenu(
  current: { selection: TheorySelection; range: Range },
  anchor: { x: number; y: number },
): void {
  theorySelection.value = current.selection;
  placeSelectionBar();
  const preserved = current.range.cloneRange();
  contextMenuLinkId.value = null;
  moreMenuOpen.value = false;
  skipContextFocus = false;
  contextMenu.value = {
    anchor,
    items: selectionMenuItems(current.range),
    returnFocus: scrollEl.value,
    ariaLabel: "选区操作",
    restoreSelection: () => {
      const selection = window.getSelection();
      selection?.removeAllRanges();
      selection?.addRange(preserved);
    },
  };
}

function onTheoryContextMenu(event: MouseEvent): void {
  const current = currentTheorySelection();
  if (!current) {
    return;
  }
  event.preventDefault();
  event.stopPropagation();
  openSelectionContextMenu(current, pointerAnchor(event));
}

function reviewLinkMenuItems(link: TheoryLink): ContextMenuEntry[] {
  const disabledReason = saving.value ? "正在保存关联" : undefined;
  return [
    {
      id: `review:${link.id}:code`,
      label: "打开代码",
      select: () => openRegistryLink(link),
    },
    {
      id: `review:${link.id}:review`,
      label: "打开复核",
      select: focusReviewDrawer,
    },
    { kind: "separator", id: `review:${link.id}:separator` },
    {
      id: `review:${link.id}:toggle`,
      label: link.muted ? "恢复提醒" : "忽略",
      disabledReason,
      select: () => toggleLinkMute(link),
    },
    {
      id: `review:${link.id}:delete`,
      label: pendingDelete.value === link.id ? "确认删除" : "删除",
      danger: true,
      disabledReason,
      select: () => requestLinkDelete(link),
    },
  ];
}

function openReviewLinkContextMenu(
  link: TheoryLink,
  anchor: { x: number; y: number },
  returnFocus: HTMLElement | null,
): void {
  contextMenuLinkId.value = link.id;
  moreMenuOpen.value = false;
  skipContextFocus = false;
  contextMenu.value = {
    anchor,
    items: reviewLinkMenuItems(link),
    returnFocus,
    ariaLabel: `${link.code.path} 的关联操作`,
  };
}

function onReviewLinkContextMenu(link: TheoryLink, event: MouseEvent): void {
  if (isTextEditingTarget(event.target)) {
    return;
  }
  event.preventDefault();
  event.stopPropagation();
  const row = event.currentTarget as HTMLElement;
  const focused = event.target instanceof Element
    ? event.target.closest<HTMLElement>("button")
    : null;
  openReviewLinkContextMenu(
    link,
    pointerAnchor(event),
    focused ?? row.querySelector<HTMLElement>("button") ?? row,
  );
}

function closeTheoryContextMenu(): void {
  const menu = contextMenu.value;
  const linkId = contextMenuLinkId.value;
  const skipFocus = skipContextFocus;
  skipContextFocus = false;
  moreMenuOpen.value = false;
  contextMenu.value = null;
  contextMenuLinkId.value = null;
  void nextTick(() => {
    if (skipFocus) {
      return;
    }
    if (linkId) {
      const row = [...document.querySelectorAll<HTMLElement>("[data-review-link-id]")]
        .find((element) => element.dataset.reviewLinkId === linkId);
      const target = row?.querySelector<HTMLElement>("button");
      if (target) {
        target.focus();
      } else {
        reviewDrawer.value?.focus();
      }
      return;
    }
    if (regionFormOpen.value) {
      regionNameInput.value?.focus();
      return;
    }
    if (!regionPickOpen.value) {
      menu?.returnFocus?.focus();
      menu?.restoreSelection?.();
    }
  });
}

function focusReviewDrawer(): void {
  skipContextFocus = true;
  reviewOpen.value = true;
  void nextTick(() => reviewDrawer.value?.focus());
}

function requestLinkDelete(link: TheoryLink): void {
  if (pendingDelete.value === link.id) {
    void deleteLink(link);
    return;
  }
  pendingDelete.value = link.id;
  setLinkNotice("再次选择“确认删除”以删除这条关联。", "info");
}

function onTheoryPanelKeydown(event: KeyboardEvent): void {
  if (!isContextMenuKey(event) || event.defaultPrevented || isTextEditingTarget(event.target)) {
    return;
  }
  const target = event.target instanceof Element ? event.target : null;
  const row = target?.closest<HTMLElement>("[data-review-link-id]");
  if (row) {
    const id = row.dataset.reviewLinkId;
    const link = linksView.value?.file.links.find((item) => item.id === id);
    if (link) {
      event.preventDefault();
      openReviewLinkContextMenu(
        link,
        elementAnchor(row),
        target?.closest<HTMLElement>("button") ?? row.querySelector<HTMLElement>("button") ?? row,
      );
    }
    return;
  }
  if (!scrollEl.value?.contains(event.target as Node)) {
    return;
  }
  const current = currentTheorySelection();
  if (!current) {
    return;
  }
  event.preventDefault();
  const bounds = current.range.getBoundingClientRect();
  const anchor = bounds.width || bounds.height
    ? { x: bounds.left, y: bounds.bottom }
    : elementAnchor(scrollEl.value);
  openSelectionContextMenu(current, anchor);
}

function onOverviewReviewLink(payload: { path: string; linkId: string }): void {
  overviewOpen.value = false;
  if (payload.path && payload.path !== workspace.state.theoryPath) {
    workspace.selectTheory(payload.path);
  }
  openLinkReview();
}

function onOverviewToggleLink(id: string) {
  const link = linksView.value?.file.links.find((item) => item.id === id);
  if (link) {
    void toggleLinkMute(link);
  }
}

function regionLinks(region: TheoryRegion) {
  return (linksView.value?.file.links ?? []).filter(
    (link) =>
      link.regionId === region.id &&
      link.theory.path === region.theory.path &&
      !link.muted,
  );
}

function regionKindLabel(kind: TheoryRegion["kind"]): string {
  switch (kind) {
    case "assumption":
      return "假设";
    case "definition":
      return "定义";
    case "derivation":
      return "推导";
    case "objective":
      return "目标";
    case "algorithm":
      return "算法";
    case "experiment":
      return "实验";
    case "caveat":
      return "注意";
    case "other":
      return "其他";
    default:
      return "区域";
  }
}

function regionTitle(region: TheoryRegion): string {
  const links = regionLinks(region);
  return links.length
    ? `${region.label}：${links.map((link) => link.code.path).join("、")}`
    : `${region.label}：尚未绑定代码`;
}

const readPanelSource = (path:string) => readResearchSource(bridge,workspace.state.project?.root,path);
const fileCaption = (path:string) => displaySource(path,workspace.state.sourceFolders);

async function openRegistryLink(link: TheoryLink) {
  const view = linksView.value;
  const generation = projectGeneration;
  if (!currentLinks(view, generation)) return;
  if (linkStatus(link) === "missing") {
    setLinkNotice(`关联代码不存在：${link.code.path}`, "danger");
    return;
  }
  let line = link.code.start;
  try {
    const file = await readPanelSource(link.code.path);
    if (!currentLinks(view, generation)) return;
    const resolved = resolveCodeRange(file.content, link.code);
    if (resolved.status === "stale") {
      setLinkNotice("关联代码已变化，无法定位原区间；请在复核中重新绑定。", "danger");
      return;
    }
    if (resolved.status === "moved") {
      line = resolved.start;
      setLinkNotice(`关联代码已移动：L${link.code.start}–L${link.code.end} → L${resolved.start}–L${resolved.end}`, "info");
    }
  } catch (cause) {
    if (currentLinks(view, generation)) setLinkNotice(errorMessage(cause), "danger");
    return;
  }
  openCode(link.code.path, line);
  closeFooterDisclosure();
}

const colorPicker = ref<string | null>(null);
type FooterDisclosure = "regions" | "links" | "registry";
const footerDisclosure = ref<FooterDisclosure | null>(null);
const readingFrame = ref<HTMLElement | null>(null);
const footerPanel = ref<HTMLElement | null>(null);
const footerTrigger = ref<HTMLElement | null>(null);
const registryRetry = ref<HTMLButtonElement | null>(null);
const footerBudget = ref(0);
const disclosureGap = 6;
const listOnly = computed(() => {
  const kind = footerDisclosure.value;
  if (!kind) return false;
  if (kind === "registry") return true;
  const count = kind === "regions" ? currentRegions.value.length : linkCount.value;
  return footerBudget.value < (count > 3 ? 224 : 112);
});
let disclosureScroll = 0;
let disclosureKey: string | null = null;
let scrollRestoreToken = 0;
let readingObserver: ResizeObserver | undefined;

function measureFooterBudget() {
  if (!readingFrame.value || !scrollEl.value) return;
  const style = getComputedStyle(scrollEl.value);
  const readerPadding = (parseFloat(style.paddingTop) || 0) + (parseFloat(style.paddingBottom) || 0);
  const footer = readingFrame.value.querySelector(".doc-footer")?.getBoundingClientRect().height ?? 0;
  const available = Math.floor(readingFrame.value.getBoundingClientRect().height) - footer;
  footerBudget.value = Math.max(0, available - readerPadding - 128 - disclosureGap);
  if (!footerDisclosure.value) return;
  const output = readingFrame.value.closest(".center-workspace")?.querySelector<HTMLElement>(".output-panel");
  const declared = parseFloat(output?.style.height ?? "0");
  // Keep the drawer from squeezing the pane-local disclosure below a usable height.
  readingFrame.value.closest(".center-workspace")?.classList.toggle("is-disclosure-open", declared > 160);
  document.documentElement.style.setProperty("--output-disclosure-cap", `${declared}px`);
}

function releaseOutputCap() {
  document.documentElement.style.removeProperty("--output-disclosure-cap");
  readingFrame.value?.closest(".center-workspace")?.classList.remove("is-disclosure-open");
}
const linkCount = computed(() => registryLinks.value.length + associations.value.length);

function closeFooterDisclosure(returnFocus = true, restoreScroll = true) {
  if (!footerDisclosure.value) {
    return;
  }
  const trigger = footerTrigger.value;
  const restoreKey = disclosureKey;
  const top = disclosureScroll;
  const token = ++scrollRestoreToken;
  footerDisclosure.value = null;
  colorPicker.value = null;
  releaseOutputCap();
  void nextTick(() => {
    if (token !== scrollRestoreToken || restoreKey !== currentKey) return;
    if (returnFocus) {
      (trigger?.isConnected ? trigger : scrollEl.value)?.focus({ preventScroll: true });
    }
    if (restoreScroll) restoreReaderScroll(token, restoreKey, top);
  });
}

function restoreReaderScroll(token: number, key: string | null, top: number) {
  let attempts = 0;
  const apply = () => {
    if (token !== scrollRestoreToken || footerDisclosure.value || key !== currentKey || !scrollEl.value) return;
    scrollEl.value.scrollTop = top;
    if (Math.abs(scrollEl.value.scrollTop - top) > 0.5 && attempts < 6) {
      attempts += 1;
      window.setTimeout(apply, 40);
    }
  };
  apply();
}

function openFooterDisclosure(kind: FooterDisclosure, trigger: HTMLElement) {
  scrollRestoreToken += 1;
  if (!footerDisclosure.value) {
    disclosureScroll = scrollEl.value?.scrollTop ?? 0;
    disclosureKey = currentKey;
  }
  measureFooterBudget();
  footerTrigger.value = trigger;
  footerDisclosure.value = kind;
  void nextTick(() => {
    measureFooterBudget();
    footerPanel.value?.focus({ preventScroll: true });
  });
}

function toggleFooterDisclosure(kind: FooterDisclosure, event: MouseEvent) {
  if (footerDisclosure.value === kind) {
    closeFooterDisclosure();
    return;
  }
  openFooterDisclosure(kind, event.currentTarget as HTMLElement);
}

function onFooterFocusIn(event: FocusEvent) {
  const target = event.target;
  if (footerDisclosure.value && target instanceof Node &&
    !footerPanel.value?.contains(target) && !footerTrigger.value?.contains(target)) {
    closeFooterDisclosure(false);
  }
}

function onFooterOutside(event: PointerEvent) {
  if (!footerDisclosure.value) {
    return;
  }
  const target = event.target;
  if (!(target instanceof Node)) {
    return;
  }
  if (footerPanel.value?.contains(target) || footerTrigger.value?.contains(target)) {
    return;
  }
  const focusTarget = target instanceof Element && target.closest('button, a[href], input, select, textarea, [tabindex]');
  closeFooterDisclosure(!focusTarget && Boolean(footerPanel.value?.contains(document.activeElement)));
}

const pickerRegion = computed(
  () =>
    currentRegions.value.find((region) => region.id === colorPicker.value) ??
    null,
);

async function setRegionColor(region: TheoryRegion, tone: number) {
  const view = linksView.value;
  if (!view) {
    return;
  }
  const ok = await persistFile(view, {
    ...view.file,
    regions: view.file.regions.map((item) =>
      item.id === region.id
        ? { ...item, color: tone, updatedAt: new Date().toISOString() }
        : item,
    ),
  });
  if (ok) {
    colorPicker.value = null;
    setLinkNotice("已更新区域颜色。", "success");
  }
}

function openRegion(region: TheoryRegion) {
  selectedRegionId.value = region.id;
  const closedDisclosure = footerDisclosure.value !== null;
  let token: number;
  if (closedDisclosure) {
    // Closing the disclosure advances scrollRestoreToken, so capture the
    // token afterwards; otherwise the continuation below sees a stale token
    // and silently does nothing on the first click.
    closeFooterDisclosure(true, false);
    token = scrollRestoreToken;
  } else {
    token = ++scrollRestoreToken;
  }
  const scrollToRegion = async () => {
    if (region.theory.area) {
      const viewport = scrollEl.value?.querySelector<HTMLElement>(".pdf-reader");
      const box = viewport && measureArea(viewport, region.theory.area);
      if (!viewport || !box) {
        setLinkNotice("论文版本或页码已变化，请核对原来的框选位置", "danger");
        return;
      }
      viewport.scrollTop += box.top - viewport.getBoundingClientRect().top -
        Math.max(12, Math.min(100, (viewport.clientHeight - box.height) / 2));
      return;
    }
    const located = await reader.value?.scrollToQuote(region.theory.start);
    if (token !== scrollRestoreToken || selectedRegionId.value !== region.id) {
      return;
    }
    if (!located) {
      setLinkNotice(`区域文字已变化，暂时无法定位：${region.label}`, "danger");
    }
  };
  const locate = () => {
    void scrollToRegion().catch((cause) => {
      setLinkNotice(
        `定位区域失败：${cause instanceof Error ? cause.message : String(cause)}`,
        "danger",
      );
    });
  };
  if (closedDisclosure) {
    void nextTick(() => {
      if (token === scrollRestoreToken) locate();
    });
  } else {
    locate();
  }
}

watch(
  selectedRegionId,
  (id) => reader.value?.setSelectedRegion(id),
  { flush: "post" },
);

let pendingFocusRegion: string | null = null;

function tryFocusPendingRegion(attempt = 0) {
  const id = pendingFocusRegion;
  const path = workspace.state.theoryPath;
  if (!id || !path || !linksView.value) {
    return;
  }
  if (workspace.state.theoryFile?.path !== path && !pdfBinary.value) {
    return;
  }
  const region = linksView.value.file.regions.find(
    (item) => item.id === id && item.theory.path === path && !item.muted,
  );
  if (!region) {
    return;
  }
  if (!reader.value) {
    if (attempt < 60) {
      window.requestAnimationFrame(() => tryFocusPendingRegion(attempt + 1));
    }
    return;
  }
  // Area-anchored regions can scroll as soon as the destination sheet exists:
  // they use the stored page box, not quote resolution across every text layer.
  // Quote-only regions still wait for textReady (retried by onPdfTextReady).
  if (pdfBinary.value && "textReady" in reader.value && !reader.value.textReady) {
    if (!region.theory.area) return;
    const viewport = scrollEl.value?.querySelector<HTMLElement>(".pdf-reader");
    if (!viewport || !measureArea(viewport, region.theory.area)) {
      if (attempt < 300) {
        window.requestAnimationFrame(() => tryFocusPendingRegion(attempt + 1));
      }
      return;
    }
  }
  pendingFocusRegion = null;
  openRegion(region);
}

// Global search jumps to a stored region through this window event.
function onFocusRegion(event: Event) {
  const detail = (event as CustomEvent<{ path?: string; regionId?: string }>)
    .detail;
  if (!detail?.regionId) {
    return;
  }
  pendingFocusRegion = detail.regionId;
  if (detail.path && detail.path !== workspace.state.theoryPath) {
    workspace.selectTheory(detail.path);
  }
  void nextTick(() => tryFocusPendingRegion());
}

const overviewCodePaths = computed(() =>
  knownPaths.value.filter((path) =>
    isCodePath(path, workspace.state.project?.codeRoots),
  ),
);

async function onOverviewSelectCode(payload: {
  path: string;
  line: number | null;
}) {
  overviewOpen.value = false;
  if (!payload.path) return;
  const view = linksView.value;
  const generation = projectGeneration;
  if (!currentLinks(view, generation)) return;
  const link = view?.file.links.find((item) =>
    !item.muted && item.code.path === payload.path && item.code.start === payload.line,
  );
  if (!link) {
    navigation.openCode(payload.path);
    return;
  }
  const result = await resolveCodeFile(link.code, readPanelSource, workspace.state.tree);
  if (!currentLinks(view, generation)) return;
  if (result.status === "exact" || result.status === "moved") {
    navigation.openCode(payload.path, result.start);
  } else {
    setLinkNotice("关联代码无法定位，请在复核中重新绑定。", "danger");
    navigation.openCode(payload.path);
  }
}

function onOverviewSelect(payload: {
  path: string;
  regionId: string | null;
}) {
  overviewOpen.value = false;
  if (!payload.path) {
    return;
  }
  if (payload.path !== workspace.state.theoryPath) {
    workspace.selectTheory(payload.path);
  }
  if (payload.regionId) {
    pendingFocusRegion = payload.regionId;
    void nextTick(() => tryFocusPendingRegion());
  }
}

watch(
  [() => workspace.state.theoryPath, () => workspace.state.theoryFile?.path,
    () => workspace.state.theoryBinary?.path, linksView],
  () => void nextTick(() => tryFocusPendingRegion()),
);

watch(
  () => workspace.state.project?.root,
  () => {
    pendingFocusRegion = null;
    undoStack.value = [];
    redoStack.value = [];
    void refreshLinks();
  },
  { immediate: true },
);

const knownPaths = computed(() =>
  (workspace.state.tree?.entries ?? [])
    .filter((entry) => entry.kind === "file")
    .map((entry) => entry.path),
);

const rendered = computed(() => {
  const path = workspace.state.theoryPath;
  const file = workspace.state.theoryFile;
  if (!path || !file || file.path !== path) {
    return null;
  }
  return renderDocument(file.content, path, knownPaths.value);
});

const pdfBinary = computed(() => {
  const path = workspace.state.theoryPath;
  const binary = workspace.state.theoryBinary;
  return path && binary?.path === path ? binary : null;
});

const tocHeadings = computed(() =>
  (rendered.value?.headings ?? []).filter(
    (heading) =>
      heading.id !== "" && heading.level >= 2 && heading.level <= 3,
  ),
);

const associations = computed(() =>
  codeAssociations(rendered.value?.links ?? []),
);

const documentLinks = computed(() =>
  (linksView.value?.file.links ?? []).filter(
    (link) => link.theory.path === workspace.state.theoryPath,
  ),
);
const registryLinks = computed(() =>
  documentLinks.value.filter((link) => !link.muted),
);

function linkedRegion(link: TheoryLink) {
  if (!link.regionId) {
    return undefined;
  }
  return linksView.value?.file.regions.find((region) => {
    const { path, start } = region.theory;
    const { quote } = link.theory;
    return (
      region.id === link.regionId && path === link.theory.path &&
      start.text === quote.text && start.prefix === quote.prefix &&
      start.suffix === quote.suffix && start.ordinal === quote.ordinal
    );
  });
}

const staleLinkIds = ref(new Set<string>());

function refreshLinkStatus() {
  const stale = new Set<string>();
  const doc = reader.value;
  if (doc && typeof doc.quoteResolves === "function") {
    for (const link of documentLinks.value) {
      const region = linkedRegion(link);
      if (
        !doc.quoteResolves(link.theory.quote) ||
        (region && !doc.quoteResolves(region.theory.end))
      ) {
        stale.add(link.id);
      }
    }
  }
  staleLinkIds.value = stale;
}

const codeResolutions = ref<Record<string, CodeResolution>>({});
let codeResolutionGeneration = 0;
watch(
  [documentLinks, () => workspace.state.tree, () => workspace.state.file, () => workspace.state.sourceFolders],
  async ([links]) => {
    const generation = ++codeResolutionGeneration;
    const view = linksView.value;
    const project = projectGeneration;
    codeResolutions.value = {};
    if (!currentLinks(view, project)) return;
    const sources = new Map<string, ReturnType<typeof readPanelSource>>();
    const read = (path:string) => {
      if (!sources.has(path)) sources.set(path,readPanelSource(path));
      return sources.get(path)!;
    };
    const results = await Promise.all(links.map(async (link) => {
      const file = workspace.state.file;
      const result = file?.path === link.code.path
        ? resolveCodeRange(file.content, link.code)
        : await resolveCodeFile(link.code, read, workspace.state.tree);
      return [link.id, result] as const;
    }));
    if (generation === codeResolutionGeneration && currentLinks(view, project)) codeResolutions.value = Object.fromEntries(results);
  },
  { immediate: true },
);

watch(
  () => workspace.state.project?.root,
  () => {
    linksRoot = null;
    linksView.value = null;
    linksError.value = null;
    registryLoadError.value = null;
    registrySaveError.value = null;
    registryConflict.value = false;
    registryWriteBlocked.value = false;
    codeResolutions.value = {};
    staleLinkIds.value = new Set();
    partitionRequest += 1;
    partitionBusy.value = false;
    partitionDrafts.value = null;
  },
  { flush: "sync" },
);

function codeStatus(link: TheoryLink): CodeResolution["status"] {
  return codeResolutions.value[link.id]?.status ?? "unavailable";
}

function linkStatus(link: TheoryLink): "linked" | "stale" | "missing" | "unavailable" {
  const status = codeStatus(link);
  if (status === "missing" || status === "unavailable") return status;
  return status === "stale" || staleLinkIds.value.has(link.id) ? "stale" : "linked";
}

function codeLocation(link: TheoryLink): string {
  const result = codeResolutions.value[link.id];
  if (result?.status === "exact" || result?.status === "moved") {
    return `L${result.start}–L${result.end}${result.status === "moved" ? "（已移动）" : ""}`;
  }
  return `原 L${link.code.start}–L${link.code.end}（未定位）`;
}

function linkTitle(link: TheoryLink): string {
  return [linkRoleLabel(link.role), fileCaption(link.code.path), codeLocation(link), ...linkIssues(link)].join(" · ");
}

async function setLinkRole(link: TheoryLink, role: LinkRole) {
  const view = linksView.value;
  if (!view || link.role === role) {
    return;
  }
  const now = new Date().toISOString();
  const ok = await persistFile(view, {
    ...view.file,
    links: view.file.links.map((item) =>
      item.id === link.id ? { ...item, role, updatedAt: now } : item,
    ),
  });
  if (ok) {
    setLinkNotice(`已更新关联类型：${linkRoleLabel(role)}`, "success");
  }
}

function onRoleChange(link: TheoryLink, event: Event) {
  void setLinkRole(link, (event.target as HTMLSelectElement).value as LinkRole);
}

interface RemarkTarget {
  id:string;
  label:string;
  context:string;
  file:string;
  text:string;
}
const remark = ref<{target:RemarkTarget; choices:RemarkTarget[]; text:string; hash:string; error:string}>();
const {editor:remarkEditor,style:remarkPosition,prepare:anchorRemark} = useNoteSurface(() => {
  if (!saving.value && !remarkDirty.value && !remark.value?.error) remark.value=undefined;
});
const editingNote = computed(()=>!!remark.value || regionFormOpen.value);
const LINK_NOTE_LIMIT=4096;
const remarkBytes=computed(()=>labelByteLength(remark.value?.text.trim() ?? ""));
const remarkTooLong=computed(()=>remarkBytes.value>LINK_NOTE_LIMIT);
const remarkDirty=computed(()=>remark.value?.text!==remark.value?.target.text);
watch([() => workspace.state.project?.root, () => workspace.state.theoryPath], () => { remark.value=undefined; });
function focusRemark() {
  void nextTick(()=>remarkEditor.value?.querySelector("textarea")?.focus({preventScroll:true}));
}
function editLinkNote(id:string, ids:string[]=[id]) {
  if (regionFormOpen.value) return regionSummaryInput.value?.focus();
  if (remark.value) return focusRemark();
  const view = linksView.value;
  if (!view || saving.value) return;
  const group = new Set(ids);
  const links = view.file.links.filter(l=>group.has(l.id) && !l.muted);
  const samePaper = links.every(l=>l.regionId===links[0].regionId);
  const files = sourceLabels(links.map(l=>l.code.path));
  const choices = links.map(link=>{
    const region=view.file.regions.find(r=>r.id===link.regionId);
    const code=link.code;
    const where=codeResolutions.value[link.id];
    const line=where?.status==="exact" || where?.status==="moved" ? where.start : code.start;
    const file=files.get(code.path) || basename(code.path);
    const name=files.size>1 ? file : code.symbol || fileCaption(code.path);
    return { id:link.id, text:link.note, label:samePaper ? "L"+line+" · "+name : region?.label || name,
      file:files.size>1 && code.symbol ? code.symbol+" · "+file : file,
      context:[region?.label,[code.path,code.symbol,"L"+line].filter(Boolean).join(" · ")].filter(Boolean).join("  ↔  ") };
  });
  const target=choices.find(t=>t.id===id);
  if (!target) return setLinkNotice("关联已变化，请重新选择。","info");
  hideAnnotations.value=false;
  anchorRemark();
  remark.value={target,choices,hash:view.hash,text:target.text,error:""};
  focusRemark();
}
function changeRemarkTarget(target:RemarkTarget) {
  const draft=remark.value;
  if (!draft || saving.value || remarkDirty.value) return;
  draft.target=target;
  draft.text=target.text;
  draft.error="";
  focusRemark();
}
function noteKeys(event:KeyboardEvent) {
  if (event.isComposing || saving.value) return;
  if (event.key==="Escape") {
    event.preventDefault();
    if (remark.value) remark.value=undefined;
    else closeRegionForm();
  } else if ((remark.value || cardMode.value) && event.key==="Enter" && (event.ctrlKey || event.metaKey)) {
    event.preventDefault();
    if (remark.value) void saveRemark();
    else void saveRegion();
  }
}
watch(()=>remark.value?.target.id,()=>{
  void nextTick(()=>{
    const button=remarkEditor.value?.querySelector<HTMLElement>('[aria-pressed="true"]');
    button?.scrollIntoView?.({block:"nearest",inline:"nearest"});
  });
});
async function saveRemark() {
  const draft=remark.value;
  const view=linksView.value;
  const link=view?.file.links.find(l=>l.id===draft?.target.id && !l.muted);
  if (!draft || saving.value || remarkTooLong.value) return;
  if (!link || view?.hash !== draft.hash) {
    draft.error="关联已变化，请保留输入，重新打开核对。";
    return;
  }
  const ok=await writeLinkNote(link,draft.text);
  if (remark.value!==draft) return;
  if (ok) remark.value=undefined;
  else draft.error=linksError.value || "未能保存，请重试。";
}
async function setLinkNote(link: TheoryLink, event: Event) {
  return writeLinkNote(link,(event.target as HTMLInputElement).value);
}
async function writeLinkNote(link: TheoryLink, value:string) {
  const view = linksView.value;
  if (!view) {
    return;
  }
  const note = value.trim();
  if (note === link.note) return true;
  const now = new Date().toISOString();
  const ok = await persistFile(view, {
    ...view.file,
    links: view.file.links.map((item) =>
      item.id === link.id ? { ...item, note, updatedAt: now } : item,
    ),
  });
  if (ok) {
    acknowledgeEdit(note ? "已更新关联备注。" : "已清空关联备注。");
  }
  return ok;
}

const evidencePreview = ref<{
  path: string;
  base64: string;
  mime: string;
} | null>(null);

function imageMime(path: string): string | null {
  const extension = path.split(".").pop()?.toLowerCase();
  if (extension === "png") {
    return "image/png";
  }
  if (extension === "jpg" || extension === "jpeg") {
    return "image/jpeg";
  }
  if (extension === "webp") {
    return "image/webp";
  }
  return null;
}

async function previewEvidence(entry: TheoryEvidence) {
  const mime = imageMime(entry.path);
  if (!mime) {
    setLinkNotice("只有 png/jpg/webp 证据可以在应用内预览。", "info");
    return;
  }
  const read = bridge.readProjectBinaryFile;
  if (!read) {
    return;
  }
  try {
    const file = await read(entry.path);
    evidencePreview.value = { path: entry.path, base64: file.base64, mime };
  } catch (cause) {
    setLinkNotice(errorMessage(cause), "danger");
  }
}

const evidencePicker = ref<string | null>(null);

function linkEvidence(link: TheoryLink): TheoryEvidence[] {
  return (linksView.value?.file.evidence ?? []).filter(
    (item) => item.linkId === link.id,
  );
}

function evidenceCandidates(): string[] {
  const entries = workspace.state.tree?.entries ?? [];
  return entries
    .filter(
      (entry) =>
        entry.kind === "file" &&
        (/^(experiments|data|papers)\//.test(entry.path) ||
          /\.(png|jpe?g|svg|pdf|json|csv|tsv|log|txt|npz|npy)$/i.test(entry.path)),
    )
    .map((entry) => entry.path)
    .slice(0, 500);
}

async function addEvidence(link: TheoryLink, path: string) {
  const view = linksView.value;
  if (!view || !path) {
    return;
  }
  const entry: TheoryEvidence = {
    id: `ev_${newId()}`,
    linkId: link.id,
    regionId: null,
    path,
    note: "",
    createdAt: new Date().toISOString(),
  };
  const ok = await persistFile(view, {
    ...view.file,
    evidence: [...(view.file.evidence ?? []), entry],
  });
  evidencePicker.value = null;
  if (ok) {
    setLinkNotice(`已挂上证据：${basename(path)}`, "success");
  }
}

function onEvidenceChange(link: TheoryLink, event: Event) {
  void addEvidence(link, (event.target as HTMLSelectElement).value);
}

async function removeEvidence(entry: TheoryEvidence) {
  const view = linksView.value;
  if (!view) {
    return;
  }
  const ok = await persistFile(view, {
    ...view.file,
    evidence: (view.file.evidence ?? []).filter((item) => item.id !== entry.id),
  });
  if (ok) {
    setLinkNotice(`已移除证据：${basename(entry.path)}`, "success");
  }
}

async function alignmentText(view: TheoryLinksView, path: string): Promise<string> {
  const links = view.file.links.filter((link) => link.theory.path === path && !link.muted);
  const results = await Promise.all(links.map(async (link) => [
    link.id,
    await resolveCodeFile(link.code, readPanelSource, workspace.state.tree),
  ] as const));
  return buildAlignmentMarkdown(view.file, path, Object.fromEntries(results));
}

async function copyAlignment() {
  const view = linksView.value;
  const path = workspace.state.theoryPath;
  if (!view || !path) {
    return;
  }
  const generation = projectGeneration;
  if (!currentLinks(view, generation)) return;
  const text = await alignmentText(view, path);
  if (!currentLinks(view, generation)) return;
  if (!bridge.copyText) {
    setLinkNotice("当前环境不支持复制。", "danger");
    return;
  }
  try {
    await bridge.copyText(text);
    if (currentLinks(view, generation)) setLinkNotice("已复制对齐摘要到剪贴板。", "success");
  } catch (cause) {
    if (currentLinks(view, generation)) setLinkNotice(`复制失败：${errorMessage(cause)}`, "danger");
  }
}

async function restoreOverviewLink(id: string) {
  const view = linksView.value;
  const link = view?.file.links.find((item) => item.id === id);
  if (!view || !link) {
    return;
  }
  const ok = await persistFile(view, {
    ...view.file,
    links: view.file.links.map((item) =>
      item.id === id
        ? { ...item, muted: false, updatedAt: new Date().toISOString() }
        : item,
    ),
  });
  if (ok) {
    setLinkNotice("已恢复关联提醒。", "success");
  }
}

async function removeOverviewLink(id: string) {
  const view = linksView.value;
  if (!view) {
    return;
  }
  const ok = await persistFile(view, {
    ...view.file,
    links: view.file.links.filter((item) => item.id !== id),
    evidence: (view.file.evidence ?? []).filter((item) => item.linkId !== id),
  });
  if (ok) {
    setLinkNotice("已删除关联。", "success");
  }
}

async function openExternalLink(url: string) {
  const open = bridge.openExternalUrl;
  if (!open) {
    setLinkNotice("当前环境不支持打开链接。", "danger");
    return;
  }
  try {
    await open(externalHref(url));
  } catch (cause) {
    setLinkNotice(`无法打开链接：${errorMessage(cause)}`, "danger");
  }
}

async function exportAlignment() {
  const view = linksView.value;
  const path = workspace.state.theoryPath;
  const save = bridge.exportAlignment;
  if (!view || !path) {
    return;
  }
  if (!save) {
    setLinkNotice("当前环境不支持导出。", "danger");
    return;
  }
  const generation = projectGeneration;
  if (!currentLinks(view, generation)) return;
  const text = await alignmentText(view, path);
  if (!currentLinks(view, generation)) return;
  const base = basename(path).replace(/\.[^.]+$/, "");
  try {
    const saved = await save(`${base}·对齐摘要.md`, text);
    if (currentLinks(view, generation)) setLinkNotice(saved ? `已导出对齐摘要：${saved}` : "已取消导出。", "success");
  } catch (cause) {
    if (currentLinks(view, generation)) setLinkNotice(`导出失败：${errorMessage(cause)}`, "danger");
  }
}

const attentionLinks = computed(() =>
  registryLinks.value.filter((link) => linkStatus(link) !== "linked"),
);
const reviewLinks = computed(() => [
  ...attentionLinks.value,
  ...documentLinks.value.filter((link) => link.muted),
]);

function linkIssues(link: TheoryLink): string[] {
  const issues: string[] = [];
  const status = codeStatus(link);
  if (status === "missing") issues.push("代码文件缺失");
  if (status === "unavailable") issues.push("代码暂不可读取");
  if (status === "stale") issues.push("代码片段已变化或存在歧义");
  if (status === "moved") issues.push("代码位置已移动");
  if (staleLinkIds.value.has(link.id)) issues.push("理论文字已变化");
  return issues;
}

function openLinkReview() {
  reviewSelection.value = theorySelection.value;
  const code = workspace.state.codeSelection;
  reviewCode.value = code?.text.trim() ? code : null;
  linkNotice.value = null;
  reviewOpen.value = true;
  void nextTick(() => reviewDrawer.value?.focus());
}

function closeReview() {
  resetReview();
  void nextTick(() => reviewTrigger.value?.focus());
}

function resetReview() {
  reviewOpen.value = false;
  reviewSelection.value = null;
  reviewCode.value = null;
  pendingDelete.value = null;
}

async function reloadReview() {
  pendingDelete.value = null;
  linkNotice.value = null;
  await refreshLinks();
}

async function anchorsFromSelection(selection: TheorySelection) {
  return {
    start: { ...selection.start, hash: await quoteHash(selection.start.text) },
    end: { ...selection.end, hash: await quoteHash(selection.end.text) },
  };
}



async function updateLinkTheory(link: TheoryLink) {
  const selection = reviewSelection.value;
  const view = linksView.value;
  if (!selection || !view) {
    return;
  }
  let anchors;
  try {
    anchors = await anchorsFromSelection(selection);
  } catch (cause) {
    linksError.value = errorMessage(cause);
    return;
  }
  if (selection !== reviewSelection.value) {
    return;
  }
  const now = new Date().toISOString();
  const region = linkedRegion(link);
  const ok = await persistFile(view, {
    ...view.file,
    regions: view.file.regions.map((item) =>
      item.id === region?.id
        ? { ...item, theory: { ...item.theory, ...anchors }, updatedAt: now }
        : item,
    ),
    links: view.file.links.map((item) =>
      item.id === link.id || (region && linkedRegion(item)?.id === region.id)
        ? {
            ...item,
            theory: { ...item.theory, quote: anchors.start },
            review: item.id === link.id ? "confirmed" : item.review,
            updatedAt: now,
          }
        : item,
    ),
  });
  if (ok) setLinkNotice("已更新理论位置。", "success");
}

async function updateLinkCode(link: TheoryLink) {
  const selection = reviewCode.value;
  const view = linksView.value;
  if (!selection || !view) {
    return;
  }
  if (selection.startLine < 1 || selection.endLine < selection.startLine) {
    linksError.value = "代码选区无效，请重新选择。";
    return;
  }
  let code;
  try {
    code = await codeAnchorFromSelection(selection);
  } catch (cause) {
    linksError.value = errorMessage(cause);
    return;
  }
  if (selection !== reviewCode.value) {
    return;
  }
  const ok = await persistFile(view, {
    ...view.file,
    links: view.file.links.map((item) =>
      item.id === link.id
        ? { ...item, code, review: "confirmed", updatedAt: new Date().toISOString() }
        : item,
    ),
  });
  if (ok) setLinkNotice("已更新代码位置。", "success");
}

async function toggleLinkMute(link: TheoryLink) {
  const view = linksView.value;
  if (!view) {
    return;
  }
  const ok = await persistFile(view, {
    ...view.file,
    links: view.file.links.map((item) =>
      item.id === link.id
        ? { ...item, muted: !item.muted, updatedAt: new Date().toISOString() }
        : item,
    ),
  });
  if (ok) setLinkNotice(link.muted ? "已恢复关联提醒。" : "已忽略关联提醒。", "success");
}

async function deleteLink(link: TheoryLink) {
  const view = linksView.value;
  if (!view) {
    return;
  }
  const ok = await persistFile(view, {
    ...view.file,
    links: view.file.links.filter((item) => item.id !== link.id),
    evidence: (view.file.evidence ?? []).filter(
      (item) => item.linkId !== link.id,
    ),
  });
  if (ok) {
    pendingDelete.value = null;
    setLinkNotice("已删除关联。", "success");
  }
}

watch(
  [reader, rendered, documentLinks],
  async () => {
    await nextTick();
    refreshLinkStatus();
  },
  { immediate: true },
);

let currentKey: string | null = null;
let suppressSave = false;
let pendingRestore: number | null = null;
let pendingAnchor: string | null = null;
let pendingAnchorPath: string | null = null;
let restoreToken = 0;

function memoryKey(path: string): string {
  return `${workspace.state.project?.root ?? ""}::${path}`;
}

let scrollStoreTimer = 0;

function saveScroll() {
  selectionBar.value = null;
  if (suppressSave || footerDisclosure.value || !currentKey || !scrollEl.value) {
    return;
  }
  const top = scrollEl.value.scrollTop;
  const key = currentKey;
  scrollMemory.set(key, top);
    // PDF positions are page-relative and handled by PdfReader.
  if (workspace.state.theoryFile?.path !== workspace.state.theoryPath) {
    return;
  }
  window.clearTimeout(scrollStoreTimer);
  scrollStoreTimer = window.setTimeout(() => rememberTheoryScroll(key, top), 400);
}

function scrollToAnchor(anchor: string): boolean {
  return reader.value?.scrollToAnchor(anchor) ?? false;
}

function closeToc() {
  tocOpen.value = false;
  moreButton.value?.focus();
}

// Highlight the bookmark whose page starts the current section. Picking the
// greatest reached page also survives appendices that jump backwards.
const currentBookmarkIndex = computed(() => {
  const page = pdfPage.value?.page;
  if (!pdfBinary.value || !page) return -1;
  let best = -1;
  let bestPage = 0;
  pdfBookmarks.value.forEach((bookmark, index) => {
    if (bookmark.page !== null && bookmark.page <= page && bookmark.page > bestPage) {
      best = index;
      bestPage = bookmark.page;
    }
  });
  return best;
});

function updateTocCurrent() {
  const container = documentContainer();
  const scroll = scrollEl.value;
  if (!container || !scroll || pdfBinary.value) return;
  const line = scroll.getBoundingClientRect().top + 24;
  const entries = tocHeadings.value.flatMap((heading) => {
    const element = container.querySelector<HTMLElement>(`#${CSS.escape(heading.id)}`);
    return element
      ? [{ id: heading.id, top: element.getBoundingClientRect().top - scroll.getBoundingClientRect().top }]
      : [];
  });
  tocCurrentId.value = currentHeadingId(entries, line - scroll.getBoundingClientRect().top);
}

function scheduleTocUpdate() {
  if (tocFrame) return;
  tocFrame = window.requestAnimationFrame(() => {
    tocFrame = 0;
    updateTocCurrent();
  });
}

function onPanelScroll() {
  saveScroll();
  if (!pdfBinary.value) scheduleTocUpdate();
}

async function toggleToc() {
  tocOpen.value = !tocOpen.value;
  if (!tocOpen.value) return;
  if (!pdfBinary.value) updateTocCurrent();
  await nextTick();
  document.getElementById("doc-toc")?.querySelector(".is-current")?.scrollIntoView({ block: "nearest" });
}

function jumpToHeading(id: string) {
  if (tocOpen.value) closeToc();
  if (!scrollToAnchor(id)) {
    setLinkNotice(`未找到锚点：#${id}`, "danger");
  }
}

const outline = computed(() => ({
  page: pdfPage.value?.page ?? 0,
  count: pdfPage.value?.count ?? 0,
  sections: pdfBinary.value
    ? pdfBookmarks.value.map((item,i)=>({ title:item.title, page:item.page, depth:item.depth, current:i===currentBookmarkIndex.value }))
    : tocHeadings.value.map(item=>({ title:item.text, page:null, depth:item.level-2, current:item.id===tocCurrentId.value })),
}));
function visitSection(index:number) {
  if (pdfBinary.value) {
    const bookmark=pdfBookmarks.value[index];
    if (bookmark) jumpToBookmark(bookmark);
  } else {
    const heading=tocHeadings.value[index];
    if (heading) jumpToHeading(heading.id);
  }
}
function visitOccurrence(hit:PaperOccurrence) {
  const root=documentContainer();
  try {
    const range=root&&occurrenceRange(root,hit);
    if(range){
      const support=highlightSupport();
      clearPartitionPreview();
      if(support){
        support.registry.set(PARTITION_HIGHLIGHT,new support.Highlight(range));
        partitionPreviewTimer=window.setTimeout(clearPartitionPreview,4200);
      }
      range.startContainer.parentElement?.scrollIntoView({block:"center",inline:"nearest"});
      return;
    }
  }catch{ /* Zoom or file change while the sheet was open. */ }
  setLinkNotice("原文位置已变，请重新查找。","danger");
}
function visitPage(page:number) {
  const current=reader.value;
  if (!current || !("scrollToPageNumber" in current)) return;
  current.scrollToPageNumber(page);
}
function renderDetail(area: import("../lib/types").PageArea, signal: AbortSignal) {
  const current=reader.value;
  if (current && "renderDetail" in current) return current.renderDetail(area,signal);
}

function readingPosition(): ReaderPosition | undefined {
  const current = reader.value;
  if (!current || !scrollEl.value) return;
  if ("scrollAnchor" in current) {
    const pdf = scrollEl.value.querySelector<HTMLElement>(".pdf-reader");
    const anchor = current.scrollAnchor();
    if (!pdf || !anchor || !pdf.dataset.digest) return;
    return { top: pdf.scrollTop, left: pdf.scrollLeft, pdf: { ...anchor, digest: pdf.dataset.digest } };
  }
  return { top: scrollEl.value.scrollTop, left: scrollEl.value.scrollLeft };
}
function restoreReadingPosition(position: ReaderPosition): boolean {
  const current = reader.value;
  if (!current || !scrollEl.value) return false;
  if (position.pdf) {
    const pdf = scrollEl.value.querySelector<HTMLElement>(".pdf-reader");
    if (!("restorePosition" in current) || !pdf || !current.textReady || pdf.dataset.digest !== position.pdf.digest) return false;
    current.restorePosition(position.pdf);
    pdf.scrollLeft = position.left;
  } else {
    if ("restorePosition" in current) return false;
    scrollEl.value.scrollTop = position.top;
    scrollEl.value.scrollLeft = position.left;
  }
  scrollRestoreToken++;
  pendingFocusRegion = null;
  return true;
}
defineExpose({
  readingPosition, restoreReadingPosition, writeBlockCard, editLinkNote, editingNote, renderDetail,
  startStickyNote: () => cardPins.value?.startFreeSticky(),
  outline, visitPage, visitOccurrence, visitSection, undoLastChange, redoLastChange,
  canUndo: computed(() => !saving.value && undoStack.value.length > 0),
  canRedo: computed(() => !saving.value && redoStack.value.length > 0),
});

function jumpToBookmark(bookmark: PdfBookmark) {
  const current = reader.value;
  if (tocOpen.value) closeToc();
  if (!current || !("scrollToBookmark" in current)) return;
  if (!current.scrollToBookmark(bookmark)) {
    setLinkNotice(`无法跳到书签「${bookmark.title}」所在页。`, "danger");
  }
}

async function applyPendingScroll() {
  const token = ++restoreToken;
  await nextTick();
  await new Promise<void>((resolve) =>
    window.requestAnimationFrame(() => resolve()),
  );
  if (token !== restoreToken) {
    return;
  }
  const anchor = pendingAnchor;
  const target = pendingRestore;
  pendingAnchor = null;
  pendingAnchorPath = null;
  pendingRestore = null;
  if (anchor) {
    if (!scrollToAnchor(anchor)) {
      setLinkNotice(`未找到锚点：#${anchor}`, "danger");
    }
  } else if (scrollEl.value && target !== null) {
    scrollEl.value.scrollTop = target;
  }
  suppressSave = false;
}

function sessionScroll(key: string | null, path: string | null): number | null {
  if (!key) return null;
  const remembered = scrollMemory.get(key);
  if (remembered !== undefined) return remembered;
  if (!path || path.toLowerCase().endsWith(".pdf")) return null;
  return readTheoryScroll(key);
}

function beginPathChange(nextPath: string | null) {
  const nextKey = nextPath ? memoryKey(nextPath) : null;
  if (nextKey === currentKey) {
    return;
  }
  theorySelection.value = null;
  closeRegionForm();
  saveScroll();
  currentKey = nextKey;
  suppressSave = true;
  if (pendingAnchorPath !== nextPath) {
    pendingAnchor = null;
    pendingAnchorPath = null;
  }
  if (!pendingAnchor && nextKey) {
    pendingRestore = sessionScroll(nextKey, nextPath) ?? 0;
  } else if (!nextKey) {
    pendingRestore = null;
  }
  tocOpen.value = false;
  regionMenuOpen.value = false;
  linkNotice.value = null;
}

function selectDoc(path: string, anchor: string | null = null) {
  if (path === workspace.state.theoryPath) {
    if (anchor) {
      jumpToHeading(anchor);
    }
    return;
  }
  saveScroll();
  pendingAnchor = anchor;
  pendingAnchorPath = anchor ? path : null;
  pendingRestore = null;
  workspace.selectTheory(path);
}

function openCode(path: string, line: number | null) {
  if (line === null) {
    saveScroll();
    navigation.openCode(path);
  } else navigation.openCode(path, line);
}

// Search and source links share one navigation request. The matching editor
// consumes it once it has mounted with the requested file.
watch(() => navigation.codeJump.value, target => {
  if (target) saveScroll();
});

function openAssociation(association: CodeAssociation) {
  if (association.missing) {
    setLinkNotice(`关联目标不存在：${association.path}`, "danger");
    return;
  }
  openCode(association.path, association.startLine);
  closeFooterDisclosure();
}

function associationTitle(association: CodeAssociation): string {
  const range = lineRangeLabel(association);
  return range ? `${association.path} · ${range}` : association.path;
}

function handleNavigate(link: DocLink) {
  if (link.kind === "anchor") {
    if (!link.anchor || !scrollToAnchor(link.anchor)) {
      setLinkNotice(`未找到锚点：#${link.anchor ?? ""}`, "danger");
    }
    return;
  }
  if (link.kind === "external" && !link.missing) {
    void openExternalLink(link.href);
    return;
  }
  if (!link.path) {
    setLinkNotice("链接目标不存在。", "danger");
    return;
  }
  if (link.missing) {
    setLinkNotice(`未找到${link.kind === "doc" ? "文档" : "文件"}：${link.path}`, "danger");
    return;
  }
  if (link.kind === "doc") {
    if (link.anchor?.startsWith("heron-card-")) {
      const id = link.anchor.slice("heron-card-".length);
      const card = cards.value.find(item => item.id === id && item.theory.path === link.path);
      if (card) {
        window.dispatchEvent(new CustomEvent("heron-focus-region", {
          detail: { path: card.theory.path, regionId: card.id },
        }));
        return;
      }
      setLinkNotice("这张卡片已移除或原文位置已变化。", "info");
      selectDoc(link.path);
      return;
    }
    selectDoc(link.path, link.anchor);
    return;
  }
  if (link.kind === "code" || link.kind === "project") {
    openCode(link.path, link.startLine);
    return;
  }
  setLinkNotice(`链接目标不可用：${link.href}`, "danger");
}

watch(
  () => workspace.state.theoryPath,
  (next) => {
    partitionRequest += 1;
    partitionBusy.value = false;
    partitionDrafts.value = null;
    pdfBookmarks.value = [];
    pdfPage.value = null;
    findOpen.value = false;
    findMatches.value = [];
    clearFindHighlights();
    beginPathChange(next);
  },
  { immediate: true },
);

watch(
  () =>
    [
      workspace.state.theoryFile?.path ?? null,
      workspace.state.theoryFile?.content ?? "",
    ] as const,
  async ([filePath]) => {
    await nextTick();
    revalidatePartitionDrafts();
    if (workspace.state.theoryPath && filePath === workspace.state.theoryPath) {
      await applyPendingScroll();
    } else if (!workspace.state.theoryLoading) {
      suppressSave = false;
    }
  },
  { immediate: true },
);

onActivated(() => {
  if (!currentKey) {
    return;
  }
  suppressSave = true;
  pendingAnchor = null;
  pendingAnchorPath = null;
  pendingRestore = sessionScroll(currentKey, workspace.state.theoryPath) ?? 0;
  void applyPendingScroll();
});

watch(
  [() => workspace.state.project?.root, () => workspace.state.theoryPath],
  () => {
    scrollRestoreToken += 1;
    closeFooterDisclosure(false, false);
    if (reviewOpen.value) {
      resetReview();
    }
  },
  { flush: "sync" },
);
onActivated(() => {
  if (!saving.value) {
    void refreshLinks();
  }
});
onDeactivated(() => {
  closeFooterDisclosure(false);
  if (reviewOpen.value) {
    resetReview();
  }
  saveScroll();
});
onMounted(() => {
  if (typeof ResizeObserver !== "undefined" && readingFrame.value) {
    readingObserver = new ResizeObserver(measureFooterBudget);
    readingObserver.observe(readingFrame.value);
  }
  window.addEventListener("pdf-text-ready", onPdfTextReady);
  window.addEventListener("heron-open-cards", openCards);
  window.addEventListener("heron-focus-region", onFocusRegion);
  window.addEventListener(THEORY_REGISTRY_SAVE, onRegistrySaveRequest);
  if (linksRoot) window.dispatchEvent(new Event("heron:registry-ready"));
  window.addEventListener("keydown", onGlobalKeydown);
  window.addEventListener("pointerdown", onFooterOutside, true);
  window.addEventListener("focusin", onFooterFocusIn);
});
onBeforeUnmount(() => {
  window.clearTimeout(receiptTimer);
  scrollRestoreToken += 1;
  releaseOutputCap();
  readingObserver?.disconnect();
  projectGeneration++;
  linksGeneration++;
  window.removeEventListener("pdf-text-ready", onPdfTextReady);
  window.removeEventListener("heron-open-cards", openCards);
  window.removeEventListener("heron-focus-region", onFocusRegion);
  window.removeEventListener(THEORY_REGISTRY_SAVE, onRegistrySaveRequest);
  window.removeEventListener("keydown", onGlobalKeydown);
  window.removeEventListener("pointerdown", onFooterOutside, true);
  window.removeEventListener("focusin", onFooterFocusIn);
  window.clearTimeout(findTimer);
  window.clearTimeout(scrollStoreTimer);
  clearFindHighlights();
  if (tocFrame) {
    window.cancelAnimationFrame(tocFrame);
    tocFrame = 0;
  }
  saveScroll();
});
</script>

<template>
  <div
  class="panel theory-panel"
  @keydown="onTheoryPanelKeydown"
  @keydown.esc="
    tocOpen = false;
    regionMenuOpen = false;
    selectionBar = null;
  "
>
    <div v-if="workspace.state.theoryPath" class="doc-header">
      <div class="source-path-row doc-path-row panel-head">
        <div
          v-if="workspace.state.theoryPaths.length > 1"
          v-reveal-tab="workspace.state.theoryPath + ':' + workspace.state.theoryPaths.length"
          class="file-tabs"
          role="tablist"
          aria-label="理论文档"
        >
          <button
            v-for="path in workspace.state.theoryPaths"
            :key="path"
            class="file-tab-main is-standalone"
            :class="{ 'is-active': path === workspace.state.theoryPath }"
            type="button"
            role="tab"
            :aria-selected="path === workspace.state.theoryPath"
            :title="path"
            @click="selectDoc(path)"
          >
            {{ paperTitles.get(path) || basename(path) }}
          </button>
        </div>
        <span class="source-path-text" :class="{ 'sr-only': workspace.state.theoryPaths.length > 1 }" :title="workspace.state.theoryPath">
          {{ paperTitles.get(workspace.state.theoryPath ?? "") || workspace.state.theoryPath }}
        </span>
        <span
          v-if="pdfBinary && pdfPage"
          class="doc-page-indicator"
          :title="`第 ${pdfPage.page} 页，共 ${pdfPage.count} 页`"
        >
          {{ pdfPage.page }} / {{ pdfPage.count }}
        </span>
        <button v-if="rendered && workspace.state.theoryPath" type="button" class="doc-tool panel-action"
          title="在右侧编辑 Markdown，保存后更新原文" @click="navigation.openCode(workspace.state.theoryPath)">
          编辑文档
        </button>
        <button
          v-if="framesAvailable"
          class="doc-tool panel-action"
          :class="{ 'is-active': framesEnabled }"
          type="button"
          :aria-pressed="framesEnabled"
          :title="framesEnabled ? '隐藏区域框与拖动手柄' : '显示区域框与拖动手柄'"
          @click="emit('toggle-frames')"
        >
          标记
        </button>
        <button
          class="doc-tool panel-action"
          type="button"
          :disabled="!canLinkCode"
          :title="
            selectedRegion
              ? workspace.state.codeSelection
                ? '把当前代码选区关联到选中区域'
                : '先在源码中选择一段代码'
              : workspace.state.codeSelection
                ? '把当前代码选区关联到任一原理区域'
                : '先在源码中选择一段代码'
          "
          @click="createLink"
        >
          关联
        </button>
        <button
          ref="moreButton"
          class="doc-tool panel-more"
          type="button"
          title="更多文档操作"
          aria-haspopup="menu"
          :aria-expanded="moreMenuOpen"
          @click="openMoreMenu"
          @keydown.down.prevent="openMoreMenu"
          @keydown.up.prevent="openMoreMenu"
        >
          <span class="panel-more-label">更多</span>
        </button>
      </div>
      <div v-if="tocOpen" class="doc-toc-backdrop" @click="closeToc" />
      <div v-show="tocOpen" id="doc-toc" class="doc-toc" aria-label="文档目录" @keydown.esc="closeToc">
        <template v-if="pdfBinary">
          <button
            v-for="(bookmark, index) in pdfBookmarks"
            :key="index"
            class="doc-toc-item"
            :class="{ 'is-current': index === currentBookmarkIndex }"
            type="button"
            :style="{ paddingLeft: `${12 + Math.min(bookmark.depth, 6) * 14}px` }"
            :title="bookmark.title"
            @click="jumpToBookmark(bookmark)"
          >
            <span class="doc-toc-label">{{ bookmark.title }}</span>
            <span v-if="bookmark.page" class="doc-toc-page">{{ bookmark.page }}</span>
          </button>
        </template>
        <template v-else>
          <button
            v-for="heading in tocHeadings"
            :key="heading.id"
            class="doc-toc-item"
            :class="{ 'is-current': heading.id === tocCurrentId }"
            type="button"
            :style="{ paddingLeft: `${12 + (heading.level - 2) * 14}px` }"
            @click="jumpToHeading(heading.id)"
          >
            {{ heading.text }}
          </button>
        </template>
      </div>
      <div v-if="findOpen" id="doc-find" class="doc-find" role="search" aria-label="在文档中查找">
        <input
          ref="findInput"
          v-model="findQuery"
          class="doc-find-input"
          type="search"
          placeholder="在文档中查找"
          aria-label="查找内容"
          @input="scheduleFind"
          @keydown="onFindKeydown"
        />
        <span class="doc-find-count" aria-live="polite">
          {{
            !findQuery.trim()
              ? ""
              : findMatches.length
                ? `${findIndex + 1} / ${findMatches.length}`
                : "无匹配"
          }}
        </span>
        <button
          class="doc-find-step"
          type="button"
          title="上一个匹配（Shift+Enter）"
          :disabled="!findMatches.length"
          @click="stepFind(-1)"
        >
          上一个
        </button>
        <button
          class="doc-find-step"
          type="button"
          title="下一个匹配（Enter）"
          :disabled="!findMatches.length"
          @click="stepFind(1)"
        >
          下一个
        </button>
        <button
          class="doc-find-step"
          type="button"
          aria-label="关闭查找"
          @click="closeFind"
        >
          ×
        </button>
      </div>
      <div
        v-if="regionMenuOpen"
        class="doc-toc-backdrop"
        @click="regionMenuOpen = false"
      />
      <div
        v-show="regionMenuOpen"
        id="doc-region-menu"
        class="doc-toc"
        aria-label="原理区域"
        @keydown="onRegionMenuKeydown"
      >
        <button
          v-for="{ region, depth } in regionEntriesView"
          :key="region.id"
          class="doc-toc-item doc-region-menu-item"
          type="button"
          :style="{ paddingLeft: `${12 + depth * 14}px` }"
          @click="
            openRegion(region);
            regionMenuOpen = false;
          "
        >
          <span
            class="doc-region-tone"
            :class="`tone-${regionTone(region.id, region.color)}`"
          />
          <span class="doc-region-menu-label">{{ region.label }}</span>
          <span class="doc-region-menu-count">{{
            regionLinks(region).length
              ? `${regionLinks(region).length} 处代码`
              : "未绑定"
          }}</span>
        </button>
      </div>
    </div>

    <div
      v-if="linkNotice && !reviewOpen"
      class="doc-link-notice"
      :class="`is-${linkNoticeTone}`"
      role="status"
      aria-live="polite"
    >
      <span class="doc-notice-tone">{{ linkNoticeToneLabel }}：</span>
      <span>{{ linkNotice }}</span>
      <button class="text-button" type="button" @click="linkNotice = null">
        关闭
      </button>
    </div>

    <div v-if="registryLoadError || registryWriteBlocked || registryConflict || registrySaveError || registrySummary" class="doc-registry-status" :class="{ 'is-danger': registryLoadError || registryWriteBlocked || registrySaveError }">
      <span role="status" :title="registryLoadError ?? (registryWriteBlocked ? '未保存。请先修复 theory/links.yaml 中的无效记录，原文件未被修改。' : registryConflict ? '关联数据已更新：外部修改未被覆盖，请重试。' : registrySaveError ?? registrySummary)">
        {{ registryLoadError ? "关联文件读取失败" : registryWriteBlocked ? "未保存：请先修复无效记录。" : registryConflict ? "关联数据已更新，请重试。" : registrySaveError ? "关联文件保存失败" : registrySummary }}
      </span>
      <button
        class="doc-footer-count"
        type="button"
        aria-label="关联文件详情"
        aria-haspopup="dialog"
        aria-controls="doc-registry-panel"
        :aria-expanded="footerDisclosure === 'registry'"
        @click="toggleFooterDisclosure('registry', $event)"
      >详情</button>
    </div>

    <div ref="readingFrame" class="doc-reading-frame" :class="{ 'is-list-only': listOnly }"
      :style="{ '--note-margin': (cardPins?.margin ?? 0) + 'px', '--doc-list-budget': `${footerBudget}px`, '--doc-list-gap': `${disclosureGap}px` }">
    <div
      v-show="!listOnly"
      ref="scrollEl"
      class="theory-scroll"
      :class="{ 'has-pdf-reader': !!pdfBinary }"
      tabindex="0"
      aria-label="文档正文"
      @scroll.passive="onPanelScroll"
      @contextmenu="onTheoryContextMenu"
    >
      <section v-if="workspace.state.theoryPaths.length === 0" class="empty-paper">
        <svg width="32" height="32" viewBox="0 0 32 32" fill="none" stroke="currentColor" stroke-width="1.5"
          stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M7 3h12l6 6v19H7zM19 3v7h6M12 15h8m-8 4h5"/>
        </svg>
        <h2>添加要对照的论文</h2>
        <p>从论文库选一篇或导入 PDF。框选原文后，从边上的圆点拉线到代码块。</p>
        <button v-if="paperLibrary" type="button" class="secondary-button" @click="paperLibrary('')">从论文库添加</button>
        <p v-else>也可以把 PDF 放入 papers/，或把 Markdown 放入 theory/。</p>
      </section>
      <p v-else-if="workspace.state.theoryLoading" class="panel-loading">
        正在读取理论文档…
      </p>
      <div
        v-else-if="workspace.state.theoryError"
        class="panel-error"
        role="alert"
      >
        <p>{{ workspace.state.theoryError }}</p>
        <button
          class="secondary-button"
          type="button"
          @click="
            workspace.state.theoryPath &&
            workspace.selectTheory(workspace.state.theoryPath)
          "
        >
          重新读取
        </button>
      </div>
      <PdfReader
        v-else-if="pdfBinary"
        :key="pdfBinary.path"
        ref="reader"
        :data="pdfBinary.base64"
        :zoom-target="zoomTarget"
        :session-key="memoryKey(pdfBinary.path)"
        :name="basename(workspace.state.theoryPath ?? '')"
        :regions="docRegionHighlights"
        @bookmarks="pdfBookmarks = $event"
        @page="pdfPage = $event"
        @open-url="openExternalLink"
        @selection="onTheorySelection"
      />
      <DocReader
        v-else-if="rendered"
        ref="reader"
        :html="rendered.html"
        :regions="docRegionHighlights"
        @navigate="handleNavigate"
        @selection="onTheorySelection"
      />
      <p v-else class="panel-empty-small">选择一个理论文档开始阅读。</p>
    </div>

    <CardPins v-if="!listOnly && (rendered || pdfBinary)" ref="cardPins" :reader="scrollEl"
      :hidden="hideAnnotations" :session-key="workspace.state.project?.root + '::' + workspace.state.theoryPath"
      :source-folders="workspace.state.sourceFolders"
      :regions="pinRegions" @remark="editLinkNote"
      :links="linksView?.file.links ?? []" @select="selectedRegionId = $event" @locate="openRegion" @edit="writeBlockCard($event.id)" @code="openRegistryLink" />
    <footer
      v-if="rendered || pdfBinary"
      class="doc-footer"
      aria-label="原理区域与关联代码"
    >
      <button
        class="doc-footer-count"
        type="button"
        aria-haspopup="dialog"
        aria-controls="doc-regions-panel"
        :aria-expanded="footerDisclosure === 'regions'"
        :aria-label="`原理区域 ${currentRegions.length} 个，打开列表与操作`"
        @click="toggleFooterDisclosure('regions', $event)"
      >原理区域 <span>{{ currentRegions.length }}</span></button>
      <button
        class="doc-footer-count"
        type="button"
        aria-haspopup="dialog"
        aria-controls="doc-links-panel"
        :aria-expanded="footerDisclosure === 'links'"
        :aria-label="`关联代码 ${linkCount} 条，打开列表`"
        @click="toggleFooterDisclosure('links', $event)"
      >关联代码 <span>{{ linkCount }}</span></button>
      <span v-if="receipt" class="doc-edit-receipt" role="status" :title="receipt">{{ receipt }}</span>
      <span v-else class="doc-footer-context" :title="selectedRegion?.label ?? workspace.state.theoryPath ?? undefined">
        {{ selectedRegion?.label ?? workspace.state.theoryPath }}
      </span>
      <div v-if="pdfBinary" ref="zoomTarget" class="footer-zoom" />
    </footer>

    <section
      v-if="footerDisclosure === 'registry'"
      id="doc-registry-panel"
      ref="footerPanel"
      class="doc-footer-panel doc-registry-panel"
      role="dialog"
      aria-label="关联文件详情"
      tabindex="-1"
      @keydown.esc.stop.prevent="closeFooterDisclosure()"
    >
      <header class="doc-footer-panel-head">
        <h2>关联文件详情</h2>
        <button class="doc-footer-return" type="button" @click="closeFooterDisclosure()">返回正文</button>
      </header>
      <p v-if="registryLoadError" role="alert">读取失败：{{ registryLoadError }}</p>
      <p v-if="registryConflict">关联数据已更新：外部修改未被覆盖，请重试。</p>
      <p v-if="registrySaveError">保存失败：{{ registrySaveError }}</p>
      <button v-if="registryLoadError || registrySaveError || registryWriteBlocked || registryConflict || registrySummary" ref="registryRetry" data-registry-retry class="doc-footer-count" type="button" @click="reloadRegistryDetails">重新读取</button>
      <template v-if="registrySummary && !registryLoadError">
        <p class="doc-registry-summary">{{ registrySummary }}</p>
        <ul class="doc-registry-warnings">
          <li v-for="(warning, index) in registryWarnings" :key="index">{{ warning }}</li>
        </ul>
      </template>
    </section>

    <footer
      v-if="footerDisclosure === 'regions'"
      id="doc-regions-panel"
      ref="footerPanel"
      class="doc-regions doc-footer-panel"
      role="dialog"
      aria-modal="false"
      aria-label="原理区域与操作"
      tabindex="-1"
      @keydown.esc.stop.prevent="closeFooterDisclosure()"
    >
      <header class="doc-footer-panel-head">
        <h2>原理区域</h2>
        <span class="doc-footer-panel-count">{{ currentRegions.length }} 个</span>
        <button
          :class="listOnly ? 'doc-footer-return' : 'doc-footer-panel-close'"
          type="button"
          :aria-label="listOnly ? '返回正文' : '关闭原理区域列表'"
          @click="closeFooterDisclosure()"
        >{{ listOnly ? '返回正文' : '×' }}</button>
      </header>
      <p v-if="linksError && registrySummary" class="inline-error" role="alert">{{ linksError }}</p>
      <span v-if="!currentRegions.length" class="doc-association-empty">
        还没有原理区域；在正文中选中文字后可建立区域。
      </span>
      <div v-if="currentRegions.length" class="doc-region-list" @keydown="onRegionMenuKeydown">
        <div v-for="region in currentRegions" :key="region.id" class="doc-region-row">
          <button
            class="doc-region-tone"
            :class="`tone-${regionTone(region.id, region.color)}`"
            type="button"
            :aria-label="`更改区域颜色：${region.label}`"
            title="更改区域颜色"
            @click="colorPicker = colorPicker === region.id ? null : region.id"
          />
          <button
            class="doc-region"
            :class="{
              'is-draft': region.review === 'draft',
              'is-active': region.id === selectedRegionId,
            }"
            type="button"
            :title="regionTitle(region)"
            :aria-pressed="region.id === selectedRegionId"
            @click="openRegion(region)"
          >
            <span class="doc-region-kind">{{ regionKindLabel(region.kind) }}</span>
            <span class="doc-region-label">{{ region.label }}</span>
            <span v-if="regionLinks(region).length" class="doc-region-count">
              {{ regionLinks(region).length }} 处代码
            </span>
            <span v-else class="doc-region-unbound">未绑定</span>
          </button>
        </div>
      </div>
      <div
        v-if="pickerRegion"
        class="doc-color-picker"
        role="group"
        aria-label="区域颜色"
      >
        <span class="doc-color-picker-label">区域颜色</span>
        <button
          v-for="tone in 8"
          :key="tone"
          class="doc-color-swatch"
          :class="`tone-${tone - 1}`"
          type="button"
          :aria-label="`颜色 ${tone}`"
          :aria-pressed="regionTone(pickerRegion.id, pickerRegion.color) === tone - 1"
          @click="setRegionColor(pickerRegion, tone - 1)"
        >
          <span v-if="regionTone(pickerRegion.id, pickerRegion.color) === tone - 1">✓</span>
        </button>
      </div>
      <button
        v-if="currentRegions.length"
        class="doc-region-link"
        type="button"
        :disabled="!canLinkCode"
        :title="
          selectedRegion
            ? workspace.state.codeSelection
              ? '把当前代码选区关联到选中区域'
              : '先在源码中选择一段代码'
            : workspace.state.codeSelection
              ? '把当前代码选区关联到任一原理区域'
              : '先在源码中选择一段代码'
        "
        @click="createLink"
      >
        关联代码
      </button>
      <button
        v-if="unboundRegions.length"
        class="doc-region-link"
        type="button"
        :disabled="proposalsBusy"
        :title="
          candidateFiles.length === 0
            ? '先建立算法索引，再为未绑定区域各找一条候选实现'
            : `为 ${unboundRegions.length} 个未绑定区域各找一条候选实现，逐条确认后才写入`
        "
        @click="suggestAllLinks"
      >
        全部找实现
      </button>
      <button
        v-if="agent && unboundRegions.length && !batchBusy"
        class="doc-region-link"
        type="button"
        :disabled="agent.state.running || saving"
        title="让本地 Agent 为每个未绑定区域各出一份对应草稿；采纳前不写入"
        @click="askAiForAllUnbound"
      >
        AI 全部找实现
      </button>
      <button
        v-if="batchBusy"
        class="doc-region-link is-caution"
        type="button"
        title="停止后续区域；当前这一轮会先完成"
        @click="batchCancel = true"
      >
        停止 AI 批量
      </button>
      <button
        v-if="unboundRegions.length"
        class="doc-region-link"
        type="button"
        title="选中并滚动到下一个未绑定代码的区域"
        @click="nextUnbound"
      >
        下一个未绑定
      </button>
      <button
        v-if="selectedRegion"
        class="doc-region-link"
        type="button"
        :disabled="candidatesLoading"
        :title="
          candidateFiles.length === 0
            ? '先建立算法索引，再检索这段原理最可能的实现'
            : '用本地候选检索找到这段原理最可能的实现'
        "
        @click="findCandidates"
      >
        找实现
      </button>
      <button
        v-if="selectedRegion"
        class="doc-region-link"
        type="button"
        title="修改区域的类型、名称和摘要"
        @click="editRegion(selectedRegion)"
      >
        编辑
      </button>
      <button
        v-if="selectedRegion && theorySelection"
        class="doc-region-link"
        type="button"
        title="以当前选区的起点为界，把区域拆成前后两个"
        @mousedown.prevent
        @click="splitSelectedRegion"
      >
        拆分
      </button>
      <button
        v-if="selectedRegion"
        class="doc-region-link"
        :class="{ 'is-warning': pendingRegionDelete === selectedRegion.id }"
        type="button"
        :title="`删除区域及其关联`"
        @click="deleteRegion(selectedRegion)"
      >
        {{ pendingRegionDelete === selectedRegion.id ? "确认删除" : "删除" }}
      </button>
      <div
        v-if="candidates && candidates.length"
        class="doc-candidates"
        aria-label="候选实现"
      >
        <div class="doc-candidate-list">
          <div
            v-for="candidate in candidates"
            :key="`${candidate.path}:${candidate.start}`"
            class="doc-candidate"
          >
            <button
              class="doc-candidate-jump"
              type="button"
              :title="candidate.reason"
              @click="jumpToCandidate(candidate)"
            >
              <span class="doc-candidate-symbol">{{ candidate.symbol }}</span>
              <span class="doc-candidate-path"
                >{{ candidate.path }} · L{{ candidate.start }}–{{ candidate.end }}</span
              >
              <span class="doc-candidate-reason">{{ candidate.reason }}</span>
            </button>
            <button
              class="doc-candidate-link"
              type="button"
              :title="`把 ${candidate.path} L${candidate.start}–${candidate.end} 关联到「${selectedRegion?.label ?? ''}」`"
              @click="linkCandidate(candidate)"
            >
              关联
            </button>
          </div>
        </div>
        <button
          class="doc-candidate-close"
          type="button"
          aria-label="关闭候选列表"
          @click="candidates = null"
        >
          ×
        </button>
      </div>
      <div
        v-if="linkProposals && linkProposals.length"
        class="doc-candidates"
        aria-label="批量候选实现"
      >
        <div class="doc-candidate-list">
          <div
            v-for="(proposal, index) in linkProposals"
            :key="`${proposal.region.id}:${proposal.candidate.path}:${index}`"
            class="doc-candidate"
          >
            <button
              class="doc-candidate-jump"
              type="button"
              :title="proposal.candidate.reason"
              @click="jumpToCandidate(proposal.candidate)"
            >
              <span class="doc-candidate-symbol"
                >{{ proposal.region.label }} ← {{ proposal.candidate.symbol }}</span
              >
              <span class="doc-candidate-path"
                >{{ proposal.candidate.path }} · L{{ proposal.candidate.start }}–{{
                  proposal.candidate.end
                }}</span
              >
              <span class="doc-candidate-reason">{{ proposal.candidate.reason }}</span>
            </button>
            <button
              class="doc-candidate-link"
              type="button"
              :title="`关联到「${proposal.region.label}」`"
              @click="adoptProposal(proposal)"
            >
              采纳
            </button>
            <button
              class="doc-candidate-close"
              type="button"
              aria-label="忽略这条候选"
              @click="dismissProposal(proposal)"
            >
              ×
            </button>
          </div>
        </div>
        <button
          v-if="linkProposals.length > 1"
          class="doc-region-link"
          type="button"
          :disabled="proposalsBusy"
          title="采纳所有候选实现并写入关联"
          @click="adoptAllProposals"
        >
          全部采纳
        </button>
        <button
          class="doc-candidate-close"
          type="button"
          aria-label="关闭批量候选"
          @click="linkProposals = null"
        >
          ×
        </button>
      </div>
      <button
        v-if="selectedRegion && agent"
        class="doc-region-link"
        type="button"
        :disabled="!canAskAgent()"
        :title="
          agent.state.running
            ? 'Agent 正在运行，结束后再试'
            : '让本地 Agent 为当前区域找实现；返回草稿后由你逐条确认'
        "
        @click="askAgentForAlignment"
      >
        {{ agentBusy ? "询问中…" : "问 AI" }}
      </button>
      <div
        v-if="agentDrafts && agentDrafts.length"
        class="doc-candidates"
        aria-label="AI 对应草稿"
      >
        <div class="doc-candidate-list">
          <div
            v-for="(draft, index) in agentDrafts"
            :key="`${draft.path}:${draft.start}:${index}`"
            class="doc-candidate doc-draft"
          >
            <div class="doc-draft-body">
              <span class="doc-draft-head">
                <span class="doc-candidate-symbol"
                  >{{ draft.path }} · L{{ draft.start }}–{{ draft.end }}</span
                >
                <span
                  v-if="draft.confidence !== null"
                  class="doc-draft-confidence"
                  >{{ Math.round(draft.confidence * 100) }}%</span
                >
              </span>
              <span class="doc-draft-quote">{{ draft.quote }}</span>
              <span v-if="draft.evidence" class="doc-draft-evidence">{{
                draft.evidence
              }}</span>
            </div>
            <button
              class="doc-candidate-link"
              type="button"
              :title="`采纳并关联到「${selectedRegion?.label ?? ''}」`"
              @click="adoptDraft(draft)"
            >
              采纳
            </button>
            <button
              class="doc-candidate-close"
              type="button"
              aria-label="忽略这条草稿"
              @click="dismissDraft(draft)"
            >
              ×
            </button>
          </div>
        </div>
      </div>
      <template v-if="linksError && !registrySummary">
        <span class="inline-error" role="alert">{{ linksError }}</span>
        <button class="doc-region-link" type="button" @click="refreshLinks">
          重新读取
        </button>
      </template>
    </footer>

    <footer
      v-if="batchBusy || batchDrafts.length"
      class="doc-partitions"
      aria-label="AI 批量找实现"
    >
      <span class="doc-associations-label">AI 全部找实现</span>
      <span v-if="batchBusy" class="doc-association-hint">
        {{
          batchProgress
            ? `正在处理 ${batchProgress.done + 1} / ${batchProgress.total}`
            : "正在准备…"
        }}
      </span>
      <div v-if="batchDrafts.length" class="doc-candidate-list">
        <div
          v-for="draft in batchDrafts"
          :key="`${draft.regionId}:${draft.suggestion.path}:${draft.suggestion.start}`"
          class="doc-candidate doc-draft"
        >
          <div class="doc-draft-body">
            <span class="doc-draft-head">
              <span class="doc-candidate-symbol">{{ draft.regionLabel }}</span>
              <span class="doc-candidate-note">
                {{ draft.suggestion.path }} L{{ draft.suggestion.start }}–L{{ draft.suggestion.end }}
              </span>
            </span>
            <span class="doc-candidate-note">{{ draft.suggestion.evidence }}</span>
          </div>
          <button
            class="doc-candidate-link"
            type="button"
            :title="`为「${draft.regionLabel}」建立这条关联`"
            @click="adoptBatchDraft(draft)"
          >
            采纳
          </button>
          <button
            class="doc-candidate-close"
            type="button"
            aria-label="忽略这条批量草稿"
            @click="dismissBatchDraft(draft)"
          >
            ×
          </button>
        </div>
      </div>
    </footer>

    <footer
      v-if="footerDisclosure === 'links'"
      id="doc-links-panel"
      ref="footerPanel"
      class="doc-associations doc-footer-panel"
      role="dialog"
      aria-modal="false"
      aria-label="关联代码列表"
      tabindex="-1"
      @keydown.esc.stop.prevent="closeFooterDisclosure()"
    >
      <header class="doc-footer-panel-head">
        <h2>关联代码</h2>
        <span class="doc-footer-panel-count">{{ linkCount }} 条</span>
        <button
          :class="listOnly ? 'doc-footer-return' : 'doc-footer-panel-close'"
          type="button"
          :aria-label="listOnly ? '返回正文' : '关闭关联代码列表'"
          @click="closeFooterDisclosure()"
        >{{ listOnly ? '返回正文' : '×' }}</button>
      </header>
      <div
        v-if="associations.length || registryLinks.length"
        class="doc-association-list"
      >
        <button
          v-for="link in registryLinks"
          :key="link.id"
          class="doc-association"
          :class="{
            'is-missing': linkStatus(link) === 'missing',
            'is-stale': linkStatus(link) === 'stale' || linkStatus(link) === 'unavailable',
          }"
          type="button"
          :title="linkTitle(link)"
          :aria-label="linkTitle(link)"
          @click="openRegistryLink(link)"
        >
          <span class="doc-association-path">{{ link.code.path }}</span>
          <span class="doc-association-lines">
            {{ codeLocation(link) }}
          </span>
        </button>
        <button
          v-for="association in associations"
          :key="`${association.path}:${association.startLine}:${association.endLine}`"
          class="doc-association"
          :class="{ 'is-missing': association.missing }"
          type="button"
          :title="associationTitle(association)"
          @click="openAssociation(association)"
        >
          <span class="doc-association-path">{{ association.path }}</span>
          <span
            v-if="lineRangeLabel(association)"
            class="doc-association-lines"
          >
            {{ lineRangeLabel(association) }}
          </span>
          <span v-if="association.count > 1" class="doc-association-count">
            ×{{ association.count }}
          </span>
          <span v-if="association.missing" class="doc-association-missing">
            缺失
          </span>
        </button>
      </div>
      <template v-else>
        <span class="doc-association-empty">尚未建立关联</span>
        <span class="doc-association-hint">
          在文档中链接代码文件后显示
        </span>
      </template>
    </footer>
    </div>

    <footer
      v-if="partitionDrafts && partitionDrafts.length"
      class="doc-partitions"
      aria-label="AI 分区草稿"
    >
      <span class="doc-associations-label">AI 分区</span>
      <span v-if="partitionScope" class="doc-association-hint">{{ partitionScope }}</span>
      <button
        v-if="partitionDrafts.length > 1"
        class="doc-region-link doc-partition-all"
        type="button"
        :disabled="partitionBusy"
        title="采纳所有能在正文中定位的分区草稿"
        @click="adoptAllPartitionDrafts"
      >
        全部采纳
      </button>
      <div class="doc-candidate-list">
        <div
          v-for="(entry, index) in partitionDrafts"
          :key="`${entry.draft.label}:${index}`"
          class="doc-candidate doc-draft"
        >
          <div class="doc-draft-body">
            <span class="doc-draft-head">
              <span class="doc-candidate-symbol"
                >{{ regionKindLabel(entry.draft.kind) }} · {{ entry.draft.label }}</span
              >
              <span
                v-if="entry.draft.confidence !== null"
                class="doc-draft-confidence"
                >{{ Math.round(entry.draft.confidence * 100) }}%</span
              >
            </span>
            <span class="doc-draft-quote"
              >{{ entry.draft.quote }} … {{ entry.draft.endQuote }}</span
            >
            <span v-if="entry.draft.summary" class="doc-draft-evidence">{{ entry.draft.summary }}</span>
            <span v-if="entry.issue" class="doc-partition-issue">需要复核：{{ entry.issue }}</span>
            <button v-else class="doc-partition-preview" type="button" @click="previewPartitionDraft(entry)">预览正文位置</button>
          </div>
          <button
            class="doc-candidate-link"
            type="button"
            :disabled="!!entry.issue || partitionBusy"
            :title="entry.issue ?? `建立区域「${entry.draft.label}」`"
            @click="adoptPartitionDraft(entry)"
          >
            采纳
          </button>
          <button
            class="doc-candidate-close"
            type="button"
            aria-label="忽略这个分区草稿"
            @click="dismissPartitionDraft(entry)"
          >
            ×
          </button>
        </div>
      </div>
      <button
        class="doc-candidate-close"
        type="button"
        aria-label="关闭 AI 分区草稿"
        @click="closePartitionDrafts"
      >
        ×
      </button>
    </footer>
  </div>

  <CardLibrary v-if="libraryOpen" :cards="cards" :links="linksView?.file.links ?? []" @close="libraryOpen = false" />
  <RegionPicker
    v-if="regionPickOpen"
    :regions="pickableRegions"
    @close="regionPickOpen = false"
    @select="onRegionPicked"
  />

  <AlignmentOverview
    v-if="overviewOpen && linksView"
    :file="linksView.file"
    :paths="workspace.state.theoryPaths"
    :code-paths="overviewCodePaths"
    @close="overviewOpen = false"
    @select="onOverviewSelect"
    @select-code="onOverviewSelectCode"
    @restore="restoreOverviewLink"
    @remove="removeOverviewLink"
    @review="onOverviewReviewLink"
    @toggle="onOverviewToggleLink"
  />

  <EvidencePreview
    v-if="evidencePreview"
    :path="evidencePreview.path"
    :base64="evidencePreview.base64"
    :mime="evidencePreview.mime"
    @close="evidencePreview = null"
  />

  <Teleport to="body">
    <form v-if="remark" ref="remarkEditor" class="link-remark" aria-label="关联备注" :style="remarkPosition"
      @submit.prevent="saveRemark" @keydown.stop="noteKeys">
        <header>
          <strong>关联备注</strong>
          <span v-if="remark.choices.length===1" class="remark-label" :title="remark.target.context">{{ remark.target.label }}</span>
          <div v-else class="remark-targets" role="group" aria-label="备注对应的实现">
            <button v-for="choice in remark.choices" :key="choice.id" type="button" :data-link-id="choice.id"
              :title="choice.context" :aria-pressed="remark.target.id===choice.id"
              :disabled="saving || (remarkDirty && remark.target.id!==choice.id)" @click="changeRemarkTarget(choice)">
              {{ choice.label }}
            </button>
          </div>
        </header>
        <textarea v-model="remark.text" aria-label="备注内容" :aria-invalid="remarkTooLong" rows="3" :disabled="saving"
          aria-describedby="remark-context" placeholder="写下这段实现和原文的关系…" />
        <span v-if="remarkBytes>LINK_NOTE_LIMIT*0.75" :class="{'region-dialog-error':remarkTooLong}" role="status">
          {{ remarkTooLong ? "超出 "+(remarkBytes-LINK_NOTE_LIMIT)+" 字节，请缩短后再保存" : remarkBytes+" / 4,096 字节" }}
        </span>
        <p v-if="remark.error" class="region-dialog-error" role="alert">{{ remark.error }}</p>
        <footer class="region-dialog-actions">
          <span id="remark-context" :title="remark.target.context">{{ remark.target.file }}</span>
          <small class="remark-key">Ctrl + Enter</small>
          <button type="button" :disabled="saving" title="取消 · Esc" @click="remark=undefined">取消</button>
          <button class="is-primary" type="submit" :disabled="saving || remarkTooLong" title="保存备注 · Ctrl+Enter"
            aria-keyshortcuts="Control+Enter Meta+Enter">保存备注</button>
        </footer>
    </form>
    <div
      v-if="regionFormOpen"
      ref="cardEditor"
      class="region-card"
      :class="{ 'is-note': cardMode, 'is-quick':quickCard }"
      :style="quickCard ? cardPosition : regionCardStyle"
      role="dialog"
      aria-labelledby="region-dialog-title"
      @keydown.stop="noteKeys"
    >
      <header class="region-card-header">
        <h2 id="region-dialog-title">{{
          quickCard ? "原文笔记" : cardMode ? (regionEditingId ? "编辑卡片" : "贴到原文") : regionEditingId ? "编辑原理区域" : "建立原理区域"
        }}</h2>
        <button
          class="region-dialog-close"
          type="button"
          aria-label="关闭"
          @click="closeRegionForm()"
        >
          ×
        </button>
      </header>
        <p v-if="regionCardQuote && !quickCard" class="region-dialog-quote">
          {{ regionCardQuote }}
        </p>
        <label v-if="!cardMode" class="region-field">
          <span>类型</span>
          <select v-model="regionForm.kind">
            <option
              v-for="kind in regionKinds"
              :key="kind.value"
              :value="kind.value"
            >
              {{ kind.label }}
            </option>
          </select>
        </label>
        <label v-if="regionEditingId && !cardMode" class="region-field">
          <span>上级区域</span>
          <select v-model="regionForm.parentId">
            <option :value="null">无（顶层）</option>
            <option
              v-for="option in parentOptions"
              :key="option.id"
              :value="option.id"
            >
              {{ option.label }}
            </option>
          </select>
        </label>
        <label class="region-field">
          <span v-if="!quickCard">{{ cardMode ? "卡片标题" : "名称" }}</span>
          <input
            ref="regionNameInput"
            v-model.trim="regionForm.label"
            :aria-label="quickCard ? '卡片标题':undefined"
            placeholder="例如：前向过程"
          />
          <span v-if="!cardMode" class="region-field-hint">名称会写入 theory/links.yaml，单条不得超过 200 字节。</span>
        </label>
        <label class="region-field">
          <span v-if="!quickCard || summaryBytes >= REGION_SUMMARY_MAX_BYTES * 0.75" class="region-caption">{{ cardMode ? "我的理解" : "摘要" }}
            <span v-if="summaryBytes >= REGION_SUMMARY_MAX_BYTES * 0.75" class="region-size"
              id="region-size" :class="{ 'is-over':summaryOver }" role="status">
              {{ summaryOver ? '超出 ' + (summaryBytes - REGION_SUMMARY_MAX_BYTES) + ' 字节' : summaryBytes + ' / 2,000 字节' }}
            </span>
          </span>
          <textarea
            ref="regionSummaryInput"
            v-model.trim="regionForm.summary"
            :aria-label="cardMode ? '我的理解' : '摘要'"
            :aria-invalid="summaryOver || undefined"
            :aria-describedby="summaryBytes >= REGION_SUMMARY_MAX_BYTES * 0.75 ? 'region-size' : undefined"
            :rows="cardMode && !quickCard ? 5 : 3"
            :placeholder="cardMode ? '写下推导、疑问，或它与代码的关系…' : '这一段在原理中起什么作用（可选）'"
          />
        </label>
        <div v-if="!cardMode && regionEditingId && mergeOptions.length" class="region-field region-merge">
          <span>合并</span>
          <div class="region-merge-row">
            <select v-model="mergeTargetId" @change="mergeConfirm = false">
              <option :value="null">并入其他区域…</option>
              <option
                v-for="option in mergeOptions"
                :key="option.id"
                :value="option.id"
              >
                {{ option.label }}
              </option>
            </select>
            <button
              class="is-danger"
              type="button"
              :disabled="!mergeTargetId || saving"
              :title="mergeConfirm ? '再次点击确认合并；来源区域会删除' : '把当前区域并入所选区域'"
              @click="mergeEditingRegion"
            >
              {{ mergeConfirm ? "确认合并" : "合并" }}
            </button>
          </div>
        </div>
        <p v-if="regionError" class="region-dialog-error" role="alert">
          {{ regionError }}
        </p>
        <footer class="region-dialog-actions">
          <span v-if="quickCard" class="quick-hint">Ctrl + Enter 保存</span>
          <button type="button" :disabled="saving" @click="closeRegionForm()">取消</button>
          <button
            class="is-primary"
            type="button"
            :disabled="saving || summaryOver"
            @click="saveRegion"
          >
            {{ saving ? "保存中…" : cardMode ? "保存卡片" : "保存区域" }}
          </button>
        </footer>
    </div>
  </Teleport>

  <section
    v-if="reviewOpen"
    ref="reviewDrawer"
    class="doc-review-drawer"
    aria-labelledby="review-drawer-title"
    tabindex="-1"
    @keydown.esc="closeReview"
  >
      <header class="doc-review-header">
        <h2 id="review-drawer-title">复核关联</h2>
        <button
          class="doc-region-link"
          type="button"
          title="把当前文档的区域与关联复制为 Markdown"
          @click="copyAlignment"
        >
          复制对齐摘要
        </button>
        <button
          class="doc-region-link"
          type="button"
          title="把当前文档的对齐关系导出为 Markdown 文件"
          @click="exportAlignment"
        >
          导出摘要
        </button>
        <button
          class="region-dialog-close"
          type="button"
          aria-label="关闭复核"
          @click="closeReview"
        >
          ×
        </button>
      </header>
      <template v-if="reviewLinks.length">
        <p v-if="reviewSelection" class="region-dialog-quote">
          新理论位置：{{ reviewSelection.quote.text }}
        </p>
        <p v-if="reviewCode" class="review-hint">
          新代码位置：{{ reviewCode.path }} L{{ reviewCode.startLine }}–L{{ reviewCode.endLine }}
        </p>
        <p v-if="!reviewSelection && !reviewCode && attentionLinks.length" class="review-hint">
          重绑前，请在正文或源码中选中新位置，再打开复核。
        </p>
        <ul class="review-list">
          <li
            v-for="link in reviewLinks"
            :key="link.id"
            class="review-item"
            :data-review-link-id="link.id"
            @contextmenu="onReviewLinkContextMenu(link, $event)"
          >
            <div class="review-meta">
              <span>{{ linkTitle(link) }}</span>
              <span v-if="link.muted">已忽略</span>
            </div>
            <p class="review-quote" :title="link.theory.quote.text">
              {{ linkedRegion(link)?.label ?? link.theory.quote.text }}
            </p>
            <div v-if="pendingDelete === link.id" class="region-dialog-actions review-actions">
              <span>删除这条关联？</span>
              <button type="button" :disabled="saving" @click="pendingDelete = null">取消</button>
              <button class="is-danger" type="button" :disabled="saving" @click="deleteLink(link)">
                确认删除
              </button>
            </div>
            <div v-else class="region-dialog-actions review-actions">
              <button
                v-if="staleLinkIds.has(link.id)"
                type="button"
                :aria-label="`重绑理论：${link.code.path}`"
                :title="!reviewSelection ? '先在正文选择新位置，再打开复核' : undefined"
                :disabled="!reviewSelection || saving"
                @click="updateLinkTheory(link)"
              >
                {{ linkedRegion(link) ? "更新区域位置" : "重绑理论" }}
              </button>
              <button
                v-if="['missing', 'stale', 'unavailable'].includes(codeStatus(link))"
                type="button"
                :aria-label="`重绑代码：${link.code.path}`"
                :title="!reviewCode ? '先在源码选择新位置，再打开复核' : undefined"
                :disabled="!reviewCode || saving"
                @click="updateLinkCode(link)"
              >
                重绑代码
              </button>
              <button
                type="button"
                :aria-label="`${link.muted ? '恢复提醒' : '忽略'}：${link.code.path}`"
                :disabled="saving"
                @click="toggleLinkMute(link)"
              >
                {{ link.muted ? "恢复提醒" : "忽略" }}
              </button>
              <button
                type="button"
                :aria-label="`删除：${link.code.path}`"
                :disabled="saving"
                @click="pendingDelete = link.id"
              >
                删除
              </button>
            </div>
          </li>
        </ul>
      </template>
      <p v-else-if="linksView" class="review-hint">当前文档没有待复核的关联。</p>
      <section v-if="registryLinks.length" class="review-all" aria-label="全部关联">
        <h3>全部关联</h3>
        <ul class="review-list">
          <li
            v-for="link in registryLinks"
            :key="`all:${link.id}`"
            class="review-item"
            :data-review-link-id="link.id"
            @contextmenu="onReviewLinkContextMenu(link, $event)"
          >
            <div class="review-meta">
              <span>{{ linkedRegion(link)?.label ?? link.theory.quote.text }}</span>
              <span class="review-source">{{
                link.source === "agent"
                  ? "AI"
                  : link.source === "import"
                    ? "导入"
                    : "手动"
              }}</span>
            </div>
            <p class="review-quote">
              {{ link.code.path }} · {{ codeLocation(link) }}
            </p>
            <div v-if="linkEvidence(link).length" class="review-evidence">
              <span
                v-for="item in linkEvidence(link)"
                :key="item.id"
                class="review-evidence-chip"
                :title="item.path"
              >
                <button
                  class="review-evidence-name"
                  type="button"
                  @click="previewEvidence(item)"
                >
                  {{ basename(item.path) }}
                </button>
                <button
                  type="button"
                  :aria-label="`移除证据：${item.path}`"
                  @click="removeEvidence(item)"
                >
                  ×
                </button>
              </span>
            </div>
            <div class="review-evidence-add">
              <select
                v-if="evidencePicker === link.id"
                :value="''"
                :aria-label="`选择证据文件：${link.code.path}`"
                @change="onEvidenceChange(link, $event)"
              >
                <option value="">选择项目文件…</option>
                <option
                  v-for="path in evidenceCandidates()"
                  :key="path"
                  :value="path"
                >
                  {{ path }}
                </option>
              </select>
              <button
                v-else
                type="button"
                title="把项目里的实验产物或输出文件挂到这条关联"
                @click="evidencePicker = evidencePicker === link.id ? null : link.id"
              >
                加证据
              </button>
            </div>
            <input
              class="review-note"
              :value="link.note"
              maxlength="500"
              placeholder="备注（可选）"
              :aria-label="`关联备注：${link.code.path}`"
              @change="setLinkNote(link, $event)"
            />
            <div class="region-dialog-actions review-actions">
              <label class="review-role">
                <span>类型</span>
                <select
                  :value="link.role"
                  :aria-label="`关联类型：${link.code.path}`"
                  @change="onRoleChange(link, $event)"
                >
                  <option
                    v-for="role in linkRoles"
                    :key="role.value"
                    :value="role.value"
                  >
                    {{ role.label }}
                  </option>
                </select>
              </label>
              <button type="button" @click="openRegistryLink(link)">打开</button>
            </div>
          </li>
        </ul>
      </section>
      <template v-if="linksError">
        <p class="region-dialog-error" role="alert">{{ linksError }}</p>
        <div class="region-dialog-actions">
          <button type="button" :disabled="saving" @click="reloadReview">重新读取关联</button>
        </div>
      </template>
      <p v-else-if="linkNotice" class="review-hint" role="status">{{ linkNotice }}</p>
  </section>

  <div
    v-if="selectionBar && theorySelection && !regionFormOpen && !contextMenu"
    class="selection-bar"
    :style="{ left: `${selectionBar.left}px`, top: `${selectionBar.top}px` }"
    role="toolbar"
    aria-label="选区操作"
  >
    <button class="selection-bar-action" type="button" :disabled="!canCreateRegion"
      @mousedown.prevent @click="writeCard()">贴卡片</button>
    <button
      class="selection-bar-action"
      type="button"
      :disabled="!canCreateRegion"
      title="用当前选区建立原理区域"
      @mousedown.prevent
      @click="openRegionForm"
    >
      建区域
    </button>
    <button
      class="selection-bar-action"
      type="button"
      :disabled="!canLinkCode"
      title="在源码中选择一段代码后，把它关联到选中的原理区域"
      @mousedown.prevent
      @click="createLink"
    >
      关联代码
    </button>
    <button
      v-if="agent"
      class="selection-bar-action"
      type="button"
      :disabled="agent.state.running"
      title="让本地 Agent 解释这段原理；已选区域时会结合它的代码关联"
      @mousedown.prevent
      @click="askAgentToExplain"
    >
      问原理
    </button>
  </div>

  <ContextMenu
    v-if="contextMenu"
    :state="contextMenu"
    @close="closeTheoryContextMenu"
  />
</template>

<style scoped>
.theory-panel {
  position: relative;
  container-type: inline-size;
}

.doc-header {
  position: relative;
  flex: none;
  z-index: 20;
}

.doc-path-row {
  overflow: hidden;
  background: var(--canvas);
}

.doc-tool {
  height: 24px;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  flex: none;
  padding: 0 8px;
  border: 1px solid transparent;
  border-radius: 5px;
  background: transparent;
  color: var(--muted);
  font-size: var(--type-meta);
  transition: background-color var(--motion-hover, 160ms) var(--ease-out, ease), color var(--motion-hover, 160ms) var(--ease-out, ease);
}

.doc-tool:hover {
  background: var(--shell);
  color: var(--ink);
}

.doc-tool.is-active {
  background: var(--accent-soft);
  color: var(--accent);
}

.doc-tool.is-warning {
  background: #faf3e4;
  color: #7a5a1f;
}

.doc-tool.is-warning:hover {
  background: #f6ebd5;
  color: #614714;
}

.doc-tool-count {
  min-width: 16px;
  padding: 0 4px;
  border-radius: 999px;
  background: var(--shell-strong);
  color: var(--muted);
  font: var(--type-meta)/16px var(--mono);
  text-align: center;
}

.doc-tool.is-warning .doc-tool-count {
  background: #efe0bd;
  color: #6f5019;
}

.doc-toc-backdrop {
  position: fixed;
  inset: 0;
  z-index: 30;
  cursor: default;
}

.doc-toc {
  position: absolute;
  top: calc(100% + 4px);
  right: 8px;
  z-index: 31;
  width: min(320px, calc(100% - 16px));
  max-height: min(60vh, 420px);
  overflow: auto;
  padding: 6px;
  border: 1px solid var(--line);
  border-radius: var(--radius-control);
  background: var(--canvas);
  box-shadow: 0 10px 28px rgba(20, 32, 38, 0.14);
}

.doc-toc-item {
  display: flex;
  align-items: baseline;
  gap: 8px;
  width: 100%;
  padding: 6px 10px;
  overflow: hidden;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--body);
  font-size: var(--type-meta);
  line-height: 1.45;
  text-align: left;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.doc-toc-label {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.doc-toc-page {
  flex: none;
  color: var(--muted);
  font-size: var(--type-meta);
  font-variant-numeric: tabular-nums;
}

.doc-toc-item:hover,
.doc-toc-item.is-current {
  background: var(--accent-soft);
  color: var(--accent);
}

.doc-find {
  position: absolute;
  top: calc(100% + 4px);
  right: 8px;
  z-index: 32;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 6px 8px;
  border: 1px solid var(--line);
  border-radius: var(--radius-control);
  background: var(--canvas);
  box-shadow: 0 10px 28px rgba(20, 32, 38, 0.14);
}

.doc-find-input {
  width: 180px;
  padding: 4px 6px;
  border: 1px solid var(--line);
  border-radius: 4px;
  background: var(--shell);
  color: var(--body);
  font-size: var(--type-meta);
}

.doc-find-count {
  min-width: 46px;
  color: var(--muted);
  font-size: var(--type-meta);
  font-variant-numeric: tabular-nums;
  text-align: center;
}

.doc-find-step {
  padding: 4px 6px;
  border: none;
  border-radius: 4px;
  background: none;
  color: var(--muted);
  cursor: pointer;
  font-size: var(--type-meta);
}

.doc-find-step:hover:not(:disabled),
.doc-find-step:focus-visible {
  background: var(--accent-soft);
  color: var(--accent);
}

.doc-find-step:disabled {
  cursor: default;
  opacity: 0.45;
}

.doc-page-indicator {
  flex: none;
  color: var(--muted);
  font-size: var(--type-meta);
  font-variant-numeric: tabular-nums;
}

.doc-link-notice {
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 7px 12px;
  border-bottom: 1px solid var(--line);
  background: var(--shell);
  color: var(--body);
  font-size: var(--type-meta);
  line-height: 1.5;
}

.doc-link-notice.is-success {
  border-bottom-color: var(--accent-line);
  background: var(--accent-soft);
  color: var(--accent);
}

.doc-link-notice.is-warning {
  border-bottom-color: #ebd9b4;
  background: #fbf5e9;
  color: #6f5019;
}

.doc-link-notice.is-danger {
  border-bottom-color: #ecd7d2;
  background: var(--danger-soft);
  color: var(--danger);
}

.doc-registry-status {
  flex: none;
  min-height: 32px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 2px 12px;
  border-bottom: 1px solid var(--line);
  background: var(--shell);
  color: var(--body);
  font-size: var(--type-meta);
}

.doc-registry-status.is-danger {
  background: var(--danger-soft);
  color: var(--danger);
}

.doc-registry-status span {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.doc-reading-frame {
  position: relative;
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
}

.doc-reading-frame.is-list-only .doc-footer {
  order: 1;
}

.doc-reading-frame.is-list-only .doc-footer-panel {
  flex: 1;
  min-height: 0;
  max-height: none;
}

.doc-registry-panel p,
.doc-registry-panel li {
  overflow-wrap: anywhere;
}

.doc-registry-panel li + li {
  margin-top: 8px;
}

.doc-notice-tone {
  position: absolute;
  flex: none;
  width: 1px;
  height: 1px;
  margin: -1px;
  padding: 0;
  overflow: hidden;
  border: 0;
  clip-path: inset(50%);
  white-space: nowrap;
}

.doc-link-notice span {
  flex: 1;
  min-width: 0;
}

.theory-scroll {
  overflow-anchor: none;
  margin-inline-start: var(--note-margin, 0px);
  padding: 28px 28px 40px;
}

.empty-paper {
  display: grid;
  gap: var(--space-3);
  justify-items: start;
  max-width: 28em;
  margin: clamp(32px, 10vh, 108px) auto;
  padding-inline: var(--space-5);
  color: var(--muted);
}
.empty-paper svg { color: var(--accent-strong); }
.empty-paper h2 { margin: 0; color: var(--ink); font-size: var(--type-section); line-height: var(--line-section); }
.empty-paper p { margin: 0; font-size: var(--type-ui); line-height: var(--line-code); }
.empty-paper button { min-height: var(--control-default); }
.theory-scroll :deep(.doc-markdown) {
  max-width: var(--reading-measure);
  margin: 0 auto;
}

.theory-scroll :deep(.doc-state) {
  max-width: 800px;
  margin: 0 auto;
}

.doc-associations {
  flex: none;
  min-height: 32px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 5px 10px;
  overflow: hidden;
  border-top: 1px solid var(--line);
  background: var(--canvas);
}

.doc-regions {
  flex: none;
  min-height: 32px;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  padding: 5px 10px;
  overflow: hidden;
  border-top: 1px solid var(--line);
  background: var(--shell);
}

.doc-regions .inline-error {
  flex: 1 1 100%;
  min-width: 0;
  margin: 0;
  overflow-wrap: anywhere;
}

.doc-partitions {
  flex: none;
  display: block;
  max-height: 34%;
  overflow: auto;
  padding: 6px 10px;
  border-top: 1px solid var(--line);
  background: var(--shell);
}

.doc-partitions .doc-associations-label {
  display: block;
  margin-bottom: 6px;
}

.doc-partitions .doc-candidate-list {
  margin-bottom: 6px;
}

.doc-partition-all {
  margin-bottom: 6px;
}

.doc-region-list {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 6px;
  overflow-x: auto;
}

.doc-region {
  height: 24px;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  flex: none;
  padding: 0 7px;
  border: 1px solid var(--line);
  border-radius: 4px;
  background: var(--canvas);
  color: var(--body);
  font-size: var(--type-meta);
  white-space: nowrap;
}

.doc-region:hover {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: var(--accent);
}

.doc-region.is-draft {
  border-style: dashed;
}

.doc-region-kind {
  color: var(--body);
  font: var(--type-meta) var(--mono);
}

.doc-region-label {
  font-weight: 600;
}

.doc-region-count {
  color: var(--accent);
  font: var(--type-meta) var(--mono);
  white-space: nowrap;
}

.doc-region-unbound {
  color: var(--body);
  font: var(--type-meta) var(--mono);
  white-space: nowrap;
}

.doc-associations-label {
  flex: none;
  color: var(--muted);
  font: var(--type-meta) var(--mono);
  letter-spacing: 0.04em;
  text-transform: uppercase;
}

.doc-association-list {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 1px 0;
  overflow-x: auto;
}

.doc-association {
  height: 24px;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  flex: none;
  padding: 0 7px;
  border: 1px solid var(--line);
  border-radius: 4px;
  background: var(--shell);
  color: var(--body);
  font: var(--type-meta) var(--mono);
  white-space: nowrap;
}

.doc-association:hover {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: var(--accent);
}

.doc-association.is-stale {
  border-color: #d8b46a;
  color: #8a6425;
}

.doc-association.is-missing {
  border-color: var(--danger);
  background: var(--danger-soft);
  color: var(--danger);
}

.doc-association-path {
  max-width: 220px;
  overflow: hidden;
  text-overflow: ellipsis;
}

.doc-association-lines {
  color: var(--muted);
}

.doc-association.is-missing .doc-association-lines {
  color: var(--danger);
}

.doc-association-count {
  color: var(--faint);
  font-size: var(--type-meta);
}

.doc-association-missing {
  color: var(--danger);
  font-size: var(--type-meta);
}

.doc-association-empty {
  color: var(--muted);
  font-size: var(--type-meta);
  white-space: nowrap;
}

.doc-association-hint {
  min-width: 0;
  overflow: hidden;
  color: var(--faint);
  font-size: var(--type-meta);
  text-overflow: ellipsis;
  white-space: nowrap;
}

@container (max-width: 560px) {
  .theory-scroll {
    padding: 16px 14px 24px;
  }

  .doc-associations-label {
    font-size: var(--type-meta);
  }

  .doc-association-path {
    max-width: 150px;
  }

  .doc-association-hint {
    display: none;
  }
}

.doc-region.is-active {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: var(--accent);
}

.doc-region-link {
  flex: none;
  height: 26px;
  padding: 0 9px;
  border: 1px solid var(--line);
  border-radius: 5px;
  background: var(--shell);
  color: var(--body);
  font: var(--type-meta) var(--sans);
}

.doc-region-link:hover:not(:disabled) {
  border-color: var(--accent-line);
  color: var(--accent);
}

/* An armed destructive action keeps its danger cue without hovering. */
.doc-region-link.is-warning {
  border-color: #d9a9a2;
  background: var(--danger-soft);
  color: var(--danger);
  font-weight: 600;
}

.doc-region-link.is-warning:hover:not(:disabled) {
  border-color: var(--danger);
  background: #f6e5e2;
  color: var(--danger);
}

/* Stopping a batch is a caution, not a deletion. */
.doc-region-link.is-caution {
  border-color: #e3cfa5;
  background: #fbf5e9;
  color: #6f5019;
}

.doc-region-link.is-caution:hover:not(:disabled) {
  border-color: #c9a869;
  background: #f7edd8;
  color: #614714;
}

.doc-tool:disabled,
.doc-region-link:disabled {
  opacity: 0.45;
  cursor: default;
}

.doc-footer {
  flex: none;
  height: 32px;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 0 10px;
  overflow: hidden;
  border-top: 1px solid var(--line);
  background: var(--canvas);
}

.doc-footer-count {
  flex: none;
  height: 28px;
  padding: 0 8px;
  border: 1px solid var(--line);
  border-radius: 4px;
  background: var(--shell);
  color: var(--body);
  font: var(--type-meta) var(--sans);
  cursor: pointer;
}

.doc-footer-count span {
  margin-left: 3px;
  font-family: var(--mono);
}

.doc-footer-count:hover,
.doc-footer-count:focus-visible {
  border-color: var(--accent-line);
  color: var(--accent);
}

.footer-zoom { flex: none; margin-left: auto; }
@container (max-width: 520px) {
  .doc-footer:has(.footer-zoom) .doc-footer-context { display: none; }
}

.doc-edit-receipt {
  min-width:0; overflow:hidden; white-space:nowrap; text-overflow:ellipsis;
  font-size:var(--type-meta); color:var(--accent-strong);
}
.doc-footer-context {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  color: #5f666f;
  font-size: var(--type-meta);
  line-height: 1.3;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.doc-footer-return {
  min-height: 28px;
  margin-left: auto;
  padding: 0 8px;
  border: 1px solid var(--line);
  border-radius: 4px;
  background: var(--shell);
  color: var(--accent);
  font-size: var(--type-meta);
  white-space: nowrap;
}

.doc-footer-panel {
  display: block;
  align-self: flex-start;
  width: min(560px, calc(100% - 24px));
  max-height: min(560px, var(--doc-list-budget));
  margin: 0 12px var(--doc-list-gap);
  box-sizing: border-box;
  overflow: auto;
  padding: 6px 10px 10px;
  border: 1px solid var(--line-strong);
  border-radius: var(--radius-group);
  background: var(--canvas);
}

.doc-footer-panel-head {
  position: sticky;
  top: 0;
  z-index: 1;
  display: flex;
  align-items: center;
  gap: 8px;
  margin: -6px -10px 8px;
  padding: 6px 10px;
  border-bottom: 1px solid var(--line);
  background: var(--canvas);
}

.doc-footer-panel-head h2 {
  margin: 0;
  color: var(--ink);
  font-size: var(--type-ui);
  font-weight: 600;
}

.doc-footer-panel-count {
  color: var(--body);
  font: var(--type-meta) var(--mono);
}

.doc-footer-panel-close {
  width: 28px;
  height: 28px;
  margin-left: auto;
  padding: 0;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--muted);
  font: var(--type-section)/1 var(--sans);
  cursor: pointer;
}

.doc-footer-panel-close:hover,
.doc-footer-panel-close:focus-visible {
  background: var(--shell);
  color: var(--accent);
}

.doc-footer-panel .doc-region-list,
.doc-footer-panel .doc-association-list {
  flex-wrap: wrap;
  overflow: visible;
}

.doc-region-row {
  display: flex;
  align-items: center;
  gap: 4px;
  max-width: 100%;
}

.doc-region-row .doc-region-tone {
  border: 0;
  width: 24px;
  height: 24px;
  padding: 0;
}

.doc-footer-panel .doc-region {
  flex: 1;
  min-width: 0;
  height: auto;
  min-height: 28px;
  padding: 0 8px;
  white-space: nowrap;
  text-align: left;
  font-size: var(--type-meta);
}

.doc-footer-panel .doc-region-label {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.doc-footer > .doc-region-link,
.doc-footer-panel .doc-region-link {
  height: 28px;
  font-size: var(--type-meta);
}

.doc-footer-panel .doc-region-link {
  margin: 6px 6px 0 0;
}

.doc-footer-panel .doc-association {
  min-width: 0;
  max-width: 100%;
  min-height: 28px;
  font-size: var(--type-meta);
}

.doc-footer-panel :is(.doc-association-count, .doc-association-missing) {
  font-size: var(--type-meta);
}

.doc-footer-panel .doc-color-picker {
  margin-top: 6px;
}

.region-card {
  position: fixed;
  z-index: 50;
  display: flex;
  flex-direction: column;
  gap: 10px;
  width: 372px;
  max-height: min(480px, 72vh);
  padding: 12px 14px;
  overflow: auto;
  border: 1px solid var(--line-strong);
  border-radius: var(--radius-sheet);
  background: var(--canvas);
  box-shadow: 0 12px 32px rgb(0 0 0 / 16%);
}

.region-card-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
}
.region-card.is-note {
  padding: 19px 21px;
  gap: 14px;
  background: var(--card-paper);
  border: 1px solid #dce2f4;
  border-radius: 14px;
  box-shadow: 0 16px 52px #1a264121, 0 2px 6px #1a26410d;
}
.is-note .region-dialog-quote { font: var(--type-ui)/1.6 var(--sans); background: #f1f4fb; padding: 10px 12px; }
.is-note .region-field { font-size: var(--type-meta); gap: 6px; }
.is-note .region-field :is(input,textarea) { font-size: var(--type-label); padding: 8px 10px; border-radius: 7px; }

.region-card-header h2 {
  margin: 0;
  color: var(--ink-strong);
  font-size: var(--type-label);
  font-weight: 600;
}

.region-dialog-backdrop {
  position: fixed;
  inset: 0;
  z-index: 90;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 16px;
  background: rgba(12, 20, 24, 0.38);
}

.region-dialog {
  width: min(420px, 100%);
  max-height: calc(100vh - 32px);
  display: flex;
  flex-direction: column;
  gap: 10px;
  overflow: auto;
  padding: 16px;
  border: 1px solid var(--line);
  border-radius: var(--radius-group);
  background: var(--canvas);
  box-shadow: 0 16px 44px rgba(20, 32, 38, 0.22);
}

.region-dialog-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.region-dialog h2 {
  margin: 0;
  font-size: var(--type-ui);
  font-weight: 600;
}

.region-dialog-close {
  border: 0;
  background: transparent;
  color: var(--muted);
  font: var(--type-heading)/1 var(--sans);
  cursor: pointer;
}

.region-dialog-quote {
  max-height: 82px;
  margin: 0;
  overflow: auto;
  padding: 8px 10px;
  border-left: 2px solid var(--accent-line);
  background: var(--shell);
  color: var(--muted);
  font: var(--type-meta)/1.55 var(--mono);
  white-space: pre-wrap;
}

.region-field {
  display: flex;
  flex-direction: column;
  gap: 4px;
  color: var(--muted);
  font-size: var(--type-meta);
}

.region-field input,
.region-field select,
.region-field textarea {
  box-sizing: border-box;
  width: 100%;
  padding: 6px 8px;
  border: 1px solid var(--line);
  border-radius: 4px;
  background: var(--canvas);
  color: var(--body);
  font: var(--type-meta)/1.5 var(--sans);
}

.region-field textarea {
  resize: vertical;
  overscroll-behavior: contain;
}
.region-caption { display:flex; align-items:baseline; justify-content:space-between; gap:var(--space-2); }
.region-size { font-size:var(--type-meta); color:var(--muted); font-variant-numeric:tabular-nums; }
.region-size.is-over { color:var(--danger); }
.region-field textarea[aria-invalid=true] { border-color:var(--danger); }
.region-dialog-actions button:disabled { cursor:default; opacity:.54; }

.region-field-hint {
  color: var(--faint);
  font-size: var(--type-meta);
  line-height: 1.4;
}

.region-dialog-error {
  margin: 0;
  color: var(--danger);
  font-size: var(--type-meta);
}

.region-merge-row {
  display: flex;
  align-items: center;
  gap: 6px;
}

.region-merge-row select {
  flex: 1;
  min-width: 0;
}

.region-merge-row button {
  flex: none;
  padding: 5px 10px;
  border: 1px solid var(--line);
  border-radius: 5px;
  background: var(--canvas);
  color: var(--danger);
  cursor: pointer;
  font-size: var(--type-meta);
}

.region-merge-row button:disabled {
  cursor: default;
  opacity: 0.5;
}

.region-dialog-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}

.region-dialog-actions button {
  height: 28px;
  padding: 0 12px;
  border: 1px solid var(--line);
  border-radius: var(--radius-control);
  background: var(--shell);
  color: var(--body);
  font: var(--type-meta) var(--sans);
}

.region-dialog-actions .is-primary {
  border-color: var(--accent);
  background: var(--accent);
  color: #fff;
}

.region-dialog-actions button:disabled {
  opacity: 0.5;
}

.doc-review-drawer {
  position: absolute;
  left: 0;
  right: 0;
  bottom: 0;
  z-index: 35;
  display: flex;
  flex-direction: column;
  gap: 12px;
  max-height: min(60vh, 480px);
  padding: 14px 16px;
  overflow: auto;
  color: var(--body);
  background: var(--surface, var(--canvas));
  border-top: 1px solid var(--line);
  box-shadow: 0 -8px 24px rgb(18 22 30 / 8%);
}

.doc-review-header {
  display: flex;
  align-items: center;
  gap: 8px;
  justify-content: space-between;
}

.doc-review-header h2 {
  margin: 0 auto 0 0;
  color: var(--ink-2, var(--muted));
  font-size: var(--type-meta);
  font-weight: 600;
  letter-spacing: 0.02em;
}

.review-hint,
.review-quote {
  margin: 0;
  color: var(--muted);
  font-size: var(--type-meta);
  overflow-wrap: anywhere;
}

.review-list {
  display: grid;
  gap: 8px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.review-item {
  display: grid;
  gap: 8px;
  padding: 10px 12px;
  border: 1px solid var(--line);
  border-radius: var(--radius-group);
  background: var(--surface, var(--canvas));
}

.review-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 8px;
  overflow-wrap: anywhere;
  font-size: var(--type-meta);
}

.review-quote {
  display: -webkit-box;
  overflow: hidden;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}

.review-actions {
  flex-wrap: wrap;
  align-items: center;
  font-size: var(--type-meta);
}

.review-all h3 {
  margin: 0 0 8px;
  color: var(--muted);
  font-size: var(--type-meta);
  font-weight: 600;
}

.review-source {
  color: var(--muted);
  font-size: var(--type-meta);
}

.review-role {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--muted);
  font-size: var(--type-meta);
}

.review-evidence {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.review-evidence-chip {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 6px;
  border: 1px solid var(--line);
  border-radius: 999px;
  background: var(--accent-soft);
  font-size: var(--type-meta);
}

.review-evidence-name {
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--body);
  font-size: var(--type-meta);
  cursor: pointer;
}

.review-evidence-chip button {
  border: 0;
  background: transparent;
  color: var(--muted);
  cursor: pointer;
}

.review-evidence-add select {
  height: 26px;
  max-width: 320px;
  border: 1px solid var(--line);
  border-radius: 5px;
  background: var(--canvas);
  color: var(--body);
  font-size: var(--type-meta);
}

.link-remark, .region-card.is-note.is-quick {
  position:fixed; z-index:65; width:min(412px,calc(100vw - 16px)); max-height:calc(100vh - 16px);
  box-sizing:border-box; overflow:auto; overscroll-behavior:contain; margin:0;
  display:flex; flex-direction:column; gap:var(--space-2); padding:var(--space-3);
  color:var(--ink); background:var(--surface); border:1px solid var(--line);
  border-radius:var(--radius-group); box-shadow:var(--shadow-popover);
  font:var(--type-meta)/var(--line-meta) var(--sans);
}
.link-remark header,.link-remark .remark-targets {
  display:flex; align-items:center; gap:var(--space-2); min-width:0;
}
.link-remark header strong { flex:none; font-size:var(--type-ui); }
.remark-targets { flex-wrap:wrap; max-height:calc(3 * var(--target-min) + 2 * var(--space-2)); overflow-y:auto; scrollbar-width:thin; }
.remark-targets button,.remark-label {
  flex:0 1 auto; min-width:0; max-width:100%; min-height:var(--target-min); padding:2px 6px;
  border-radius:var(--radius-control); background:none; font:var(--type-meta)/var(--line-ui) var(--mono);
  text-overflow:ellipsis; white-space:nowrap; overflow:hidden; color:var(--muted); border:none;
}
.remark-targets button { cursor:pointer; }
.remark-targets button:disabled { opacity:.6; cursor:default; }
.remark-targets button[aria-pressed=true],.remark-label,.remark-targets button:enabled:hover {
  color:var(--accent-strong); background:var(--accent-soft);
}
.link-remark textarea,.is-note.is-quick .region-field textarea {
  display:block; width:100%; box-sizing:border-box; resize:vertical; min-height:78px; max-height:42vh;
  background:var(--canvas); color:var(--ink); padding:var(--space-2);
  border:1px solid var(--line-strong); border-radius:var(--radius-control);
  font:var(--type-ui)/var(--line-ui) var(--sans);
}
.link-remark textarea:focus,.is-note.is-quick .region-field textarea:focus {
  border-color:var(--accent); outline:2px solid var(--accent-soft);
}
.link-remark footer,.is-note.is-quick footer {align-items:center;}
.link-remark footer button {flex:none;}
.link-remark .remark-key {flex:none; font:inherit; color:var(--muted);}
.link-remark footer span,.quick-hint {
  overflow:hidden; text-overflow:ellipsis; color:var(--muted); margin-right:auto;
  font-size:var(--type-meta); white-space:nowrap;
}
.is-note.is-quick .region-field input {padding:var(--space-1) var(--space-2);}
.review-note {
  height: 26px;
  padding: 0 8px;
  border: 1px solid var(--line);
  border-radius: 5px;
  background: var(--canvas);
  color: var(--body);
  font-size: var(--type-meta);
}

.review-role select {
  height: 24px;
  padding: 0 4px;
  border: 1px solid var(--line);
  border-radius: 5px;
  background: var(--canvas);
  color: var(--body);
  font-size: var(--type-meta);
}

.review-actions .is-danger {
  color: var(--danger);
}

.doc-region-menu-item {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
}

.doc-region-menu-label {
  overflow: hidden;
  max-width: 220px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.doc-region-menu-count {
  margin-left: auto;
  color: var(--faint);
  font-size: var(--type-meta);
}

.doc-candidates {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  padding: 6px 8px;
  border: 1px solid var(--line);
  border-radius: var(--radius-control);
  background: var(--canvas);
}

.doc-candidate-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
  flex: 1;
  min-width: 0;
  overflow: hidden;
}

.doc-candidate {
  display: flex;
  align-items: center;
  gap: 4px;
  min-width: 0;
}

.doc-candidate-jump {
  display: flex;
  align-items: baseline;
  gap: 8px;
  flex: 1;
  min-width: 0;
  overflow: hidden;
  padding: 3px 6px;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--ink);
  font-size: var(--type-meta);
  text-align: left;
  cursor: pointer;
}

.doc-candidate-jump:hover {
  background: var(--shell);
}

.doc-candidate-symbol {
  flex: none;
  font-family: var(--mono);
  font-size: var(--type-meta);
  color: var(--ink-strong);
}

.doc-candidate-path {
  flex: none;
  max-width: 55%;
  overflow: hidden;
  text-overflow: ellipsis;
  font-family: var(--mono);
  font-size: var(--type-meta);
  color: var(--muted);
  white-space: nowrap;
}

.doc-candidate-reason {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  color: var(--faint);
  font-size: var(--type-meta);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.doc-candidate-link {
  flex: none;
  height: 22px;
  padding: 0 8px;
  border: 1px solid var(--line);
  border-radius: 4px;
  background: var(--canvas);
  color: var(--ink);
  font-size: var(--type-meta);
  cursor: pointer;
}

.doc-candidate-link:hover {
  border-color: var(--accent-line);
  color: var(--accent);
}

.doc-candidate-close {
  flex: none;
  width: 20px;
  height: 20px;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--muted);
  cursor: pointer;
}

.doc-draft {
  align-items: flex-start;
}

.doc-draft-body {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  max-width: 420px;
  padding: 3px 6px;
}

.doc-draft-head {
  display: flex;
  align-items: baseline;
  gap: 8px;
}

.doc-draft-confidence {
  color: var(--accent);
  font-size: var(--type-meta);
}

.doc-draft-quote {
  overflow: hidden;
  color: var(--muted);
  font-size: var(--type-meta);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.doc-partition-issue {
  color: var(--danger);
  font-size: var(--type-meta);
}

.doc-partition-preview {
  align-self: flex-start;
  border: 0;
  padding: 0;
  background: transparent;
  color: var(--accent);
  cursor: pointer;
  font-size: var(--type-meta);
}

.doc-candidate-link:disabled {
  cursor: default;
  opacity: 0.5;
}

.doc-draft-evidence {
  overflow: hidden;
  color: var(--faint);
  font-size: var(--type-meta);
  text-overflow: ellipsis;
  white-space: nowrap;
}

@media (prefers-reduced-motion: no-preference) {
  .theory-scroll {
    scroll-behavior: smooth;
  }
}
</style>
