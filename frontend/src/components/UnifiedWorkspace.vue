<script setup lang="ts">
import {
  computed,
  defineAsyncComponent,
  inject,
  nextTick,
  onBeforeUnmount,
  onMounted,
  reactive,
  shallowRef,
  ref,
  watch,
} from "vue";
import { WorkModeKey, type WorkMode } from "../composables/useWorkMode";
import { useParameterCue } from "../composables/useParameterCue";
import type { ContextMenuAction } from "./ContextMenu.vue";
import PairNavigator, { type ReadingPair } from "./PairNavigator.vue";
import WireReview from "./WireReview.vue";
import type {PaperOccurrence} from "../lib/symbolOccurrences";
import { findPrior,type PriorImplementation } from "../lib/paperAdaptation";
import { optionsFor } from "../lib/implementationCompare";
import { NavigationKey } from "../composables/useNavigation";
import { WorkspaceKey } from "../composables/useWorkspace";
import { BridgeKey } from "../lib/bridge";
import { resolveCodeFile, resolveCodeRange } from "../lib/codeAnchors";
import { folderFrom, hasReference, readResearchSource } from "../lib/sourceFolders";
import {
  codeAnchor, connectorPath,
  pickRegionAnchor,
  planConnectors,
  railHintGaps,
  wireAtMargin,
  type AnchorPoint,
  type ConnectorLink,
  type EdgeHint,
  type EdgeSide,
  type LineAnchor,
  type PlannedPath,
  type RectLike,
} from "../lib/connectorGeometry";
import { basename } from "../lib/files";
import { wireAtPointer } from "../lib/wireHit";
import { paperMarkBounds } from "../lib/paperMarkBounds";
import { dragRoutes, movingChildren } from "../lib/dragRoutes";
import { regionTone } from "../lib/regionColors";
import {
  DEFAULT_CODE_PADDING,
  DEFAULT_THEORY_PADDING,
  codeFrameRect,
  frameRectFor,
  frameStorageKey,
  parseCrops, measureCrop, type SourceCrop,
  normalizeFramePadding,
  parseFrameStore,
  resizePadding,
  unionRects,
  type CodeRangeAnchor,
  type FrameCorner,
  type FramePadding,
  type FrameRect,
} from "../lib/regionFrames";
import { formulaOwnerIds } from "../lib/theoryMarks";
import { regionEntries } from "../lib/regionTree";
import type { CodeAnchor, CodeBlock, CodeSelection, TheoryLink, TheoryLinksView, TheoryRegion, TheoryRange } from "../lib/types";
import { innermost, isGlyphBox, measureArea, pageArea, spreadPorts, type Bounds } from "../lib/blockDrawing";
import { codeKey } from "../lib/blockMap";
import { isInlineAnchor, markerLane, parameterMarks, type ParameterMark } from "../lib/parameterPairs";
import WireTrace from "./WireTrace.vue";
import BlockGesture from "./BlockGesture.vue";
import { useBlockEditor, type BlockFace } from "../composables/useBlockEditor";
import { useBlockTerms } from "../composables/useBlockTerms";
import BlockToolbar from "./BlockToolbar.vue";
import BlockActions from "./BlockActions.vue";
import { connectionsByBlock } from "../lib/blockTools";
import { badgeLayout } from "../lib/badgeLayout";
import BlockInspector from "./BlockInspector.vue";
import BlockDetail from "./BlockDetail.vue";
import BlockPairing from "./BlockPairing.vue";
import { useReadingHistory, type EditorPosition } from "../composables/useReadingHistory";
import SourcePanel from "../panels/SourcePanel.vue";
import CandidatePeek from "./CandidatePeek.vue";
import TheoryPanel from "../panels/TheoryPanel.vue";

import {
  CODE_MIN_WIDTH,
  CONNECTOR_RAIL_WIDTH as RAIL_WIDTH,
  READING_SPLIT_MIN_WIDTH,
  THEORY_TARGET_WIDTH,
} from "../lib/readingLayout";

const DEFAULT_RATIO = 0.5;
const HINT_STORAGE_KEY = "heron.unified-workspace-hint";

import type {SavedOutline} from "../lib/researchResume";
import { strokes, scrollModes, readingPreferences, compactLines } from "../lib/readingPreferences";
import { startPreference } from "../lib/readingPreferences";
import { readEditorViewMemory } from "../lib/editorSession";
import { readReadingPin, readReadingChoice, rememberReadingChoice } from "../lib/theorySession";
const emit = defineEmits<{
  resume: [id: string, link: string | undefined, pinned: true];
  defineSymbol: [id: string];
  agentReview: [];
}>();
const props = defineProps<{ readingDesk?: boolean; previewPaused?: boolean; outline?:SavedOutline }>();
const workspace = inject(WorkspaceKey)!;
const preferences = reactive(readingPreferences(workspace.state.project?.root ?? ""));
const endpoints = ref<Array<[number, number]>>([]);
const dense = computed(() => compactLines(preferences.lines, endpoints.value));
const independent = computed(() => props.readingDesk && preferences.scroll === "independent");
let followTimer = 0;
watch(preferences, value => {
  clearTimeout(followTimer);
  resumeFollowing();
  try { localStorage.setItem(value.key, JSON.stringify({ lines: value.lines, scroll: value.scroll, locked: value.locked })); }
  catch { /* Keep session options. */ }
});
const bridge = inject(BridgeKey)!;
const workMode = inject(WorkModeKey)!;
const navigation = inject(NavigationKey, null);
const root = workspace.state.project?.root ?? "project";

const storage = {
  mode: `heron.workmode:${root}`,
  ratio: (mode: WorkMode) => `heron.split:${root}:${mode}`,
  collapse: (mode: WorkMode) => `heron.collapse:${root}:${mode}`,
};

function storedRatio(mode: WorkMode, fallback: number): number {
  const value = Number(window.localStorage.getItem(storage.ratio(mode)));
  return Number.isFinite(value) && value >= 0.1 && value <= 0.9
    ? value
    : fallback;
}

function storedCollapse(mode: WorkMode): "left" | "right" | null {
  const value = window.localStorage.getItem(storage.collapse(mode));
  return value === "left" || value === "right" ? value : null;
}

const ratios = reactive<Record<WorkMode, number>>({
  theory: storedRatio("theory", DEFAULT_RATIO),
  code: storedRatio("code", DEFAULT_RATIO),
});
const panes = ref<HTMLDivElement | null>(null);
const divider = ref<HTMLElement | null>(null);
const restoreButton = ref<HTMLButtonElement | null>(null);
const availableWidth = ref(0);
const dragRatio = ref<number | null>(null);
const settledRatio = ref<number | null>(null);
let splitBounds: DOMRect | undefined;
let splitStartX = 0;
let splitHintY = 10;
let splitTimer = 0;
let pointerId: number | null = null;
let railPress: { id: string; x: number; y: number } | undefined;
const minRatio = 0.1;
const maxRatio = 0.9;
const clamp = (value: number) => Math.min(maxRatio, Math.max(minRatio, value));
const collapsed = ref<Record<WorkMode, "left" | "right" | null>>({
  theory: storedCollapse("theory"),
  code: storedCollapse("code"),
});
const ratio = computed(() => ratios[workMode.mode.value]);
const collapsedSide = computed(() => collapsed.value[workMode.mode.value]);
const constrained = computed(
  () =>
    availableWidth.value > 0 &&
    availableWidth.value < READING_SPLIT_MIN_WIDTH,
);
// At 960 the split stays, but each head gives up its extra actions so both
// panes keep a readable width. The inactive pane keeps only its path and ⋯.
const compactHeads = computed(
  () =>
    !constrained.value &&
    availableWidth.value > 0 &&
    availableWidth.value < 1180,
);
// Focus and explicit navigation can temporarily choose the visible pane during fallback.
const paneOverride = ref<WorkMode | null>(null);
const visiblePane = computed(() => paneOverride.value ?? workMode.mode.value);
// The split keeps two live panes; only the one last used shows its full head.
const activePane = ref<WorkMode>(workMode.mode.value);

function activatePane(mode: WorkMode) {
  activePane.value = mode;
}
const hiddenSide = computed<"left" | "right" | null>(() => {
  if (constrained.value) {
    return visiblePane.value === "theory" ? "right" : "left";
  }
  return collapsedSide.value;
});
function fitRatio(value: number) {
  const content = Math.max(0, availableWidth.value - RAIL_WIDTH);
  const preferred = clamp(value);
  if (!content) {
    return preferred;
  }
  if (constrained.value) {
    return preferred;
  }
  const upper = 1 - CODE_MIN_WIDTH / content;
  const lower = Math.min(THEORY_TARGET_WIDTH / content, upper);
  return Math.min(upper, Math.max(lower, preferred));
}
const effectiveRatio = computed(() => fitRatio(dragRatio.value ?? ratio.value));
const style = computed(() => {
  if (constrained.value) {
    return { gridTemplateColumns: "minmax(0, 1fr)" };
  }
  if (collapsedSide.value === "right") {
    return { gridTemplateColumns: "minmax(0, 1fr) 32px" };
  }
  if (collapsedSide.value === "left") {
    return { gridTemplateColumns: "32px minmax(0, 1fr)" };
  }
  const preview = fitRatio(settledRatio.value ?? ratio.value);
  return {
    // fitRatio already reserves the code minimum. A second CSS minimum can
    // freeze that track on fractional rounding, leaving the other sub-1fr track
    // to consume only part of the remaining width.
    gridTemplateColumns: `minmax(0, ${preview}fr) ${RAIL_WIDTH}px minmax(0, ${1 - preview}fr)`,
  };
});

const splitPercent = computed(() => Math.round(effectiveRatio.value * 100));
const splitCollapse = computed(() => {
  const next = dragRatio.value;
  return next === null ? "" : next < minRatio ? "松开收起原文" : next > maxRatio ? "松开收起代码" : "";
});
const splitValueText = computed(
  () => splitCollapse.value || `理论 ${splitPercent.value}%，代码 ${100 - splitPercent.value}%`,
);
const splitGuide = computed(() => {
  if (dragRatio.value === null || !splitBounds) return;
  const width = splitBounds.width;
  const x = splitCollapse.value
    ? Math.max(4,Math.min(width-4,dragRatio.value * width))
    : effectiveRatio.value * (width - RAIL_WIDTH) + RAIL_WIDTH / 2;
  return {
    transform: "translateX(" + Math.round(x) + "px)",
    "--hint-offset": Math.max(74-x, Math.min(0,width-x-74)) + "px",
    "--hint-y": splitHintY + "px",
  };
});

function persistLayout() {
  const mode = workMode.mode.value;
  window.localStorage.setItem(storage.ratio(mode), String(ratios[mode]));
  const side = collapsed.value[mode];
  if (side) {
    window.localStorage.setItem(storage.collapse(mode), side);
  } else {
    window.localStorage.removeItem(storage.collapse(mode));
  }
}

function resetReadingPreferences() {
  cancelDrag();
  paneOverride.value = null;
  ratios.theory = DEFAULT_RATIO;
  ratios.code = DEFAULT_RATIO;
  collapsed.value.theory = null;
  collapsed.value.code = null;
  workMode.set("theory");
  for (const mode of ["theory", "code"] as const) {
    window.localStorage.removeItem(storage.ratio(mode));
    window.localStorage.removeItem(storage.collapse(mode));
  }
  window.localStorage.removeItem(storage.mode);
  void nextTick(() => window.localStorage.removeItem(storage.mode));
  void nextTick(scheduleConnectors);
}

function restorePane() {
  collapsed.value[workMode.mode.value] = null;
  onTheoryPointerLeave();
  persistLayout();
  void nextTick(() => {
    divider.value?.focus();
    scheduleConnectors();
  });
}

const paneSwitch = ref<HTMLElement | null>(null);

function showPane(mode: WorkMode) {
  paneOverride.value = null;
  workMode.set(mode);
}

function focusPaneSwitch() {
  void nextTick(() => paneSwitch.value?.querySelector<HTMLElement>('[aria-pressed="true"]')?.focus());
}

watch(constrained, (isConstrained) => {
  const active = document.activeElement;
  if (isConstrained) {
    cancelDrag();
    if (theoryPane.value?.contains(active) || collapsedSide.value === "right") {
      paneOverride.value = "theory";
    } else if (codePane.value?.contains(active) || collapsedSide.value === "left") {
      paneOverride.value = "code";
    }
    if (active === divider.value || active === restoreButton.value || active?.closest(".unified-tool-button:not(.unified-tool-help)")) {
      focusPaneSwitch();
    }
  } else {
    paneOverride.value = null;
    if (paneSwitch.value?.contains(active)) {
      void nextTick(() => (divider.value ?? restoreButton.value)?.focus());
    }
  }
});

function revealPane(mode: WorkMode) {
  if (!constrained.value || mode === visiblePane.value) return;
  const previous = visiblePane.value === "theory" ? theoryPane.value : codePane.value;
  const containedFocus = previous?.contains(document.activeElement);
  paneOverride.value = mode;
  if (containedFocus) focusPaneSwitch();
}

const revealTheoryPane = () => revealPane("theory");
if (navigation?.readingTarget) {
  watch(navigation.readingTarget, (target) => {
    if (target?.pane === "code" && navigation.codeJump?.value) {
      needsInitialAlignment = false;
      firstReading = false;
      followGeneration++;
    }
    if (target) revealPane(target.pane);
  });
}

function resetRatio() {
  ratios[workMode.mode.value] = DEFAULT_RATIO;
  persistLayout();
  scheduleConnectors();
}

function collapsePane(side: "left" | "right") {
  if (pointerId !== null) return;
  collapsed.value[workMode.mode.value] = side;
  onTheoryPointerLeave();
  persistLayout();
  void nextTick(() => {
    restoreButton.value?.focus();
    scheduleConnectors();
  });
}

function togglePane(side: "left" | "right") {
  dismissFirstUseHint();
  if (collapsedSide.value === side) {
    restorePane();
  } else {
    collapsePane(side);
  }
}

function nudge(delta: number) {
  if (pointerId !== null) return;
  ratios[workMode.mode.value] = clamp(effectiveRatio.value + delta * 0.03);
  persistLayout();
  scheduleConnectors();
}

watch(
  () => workMode.mode.value,
  (mode) => {
    cancelDrag();
    paneOverride.value = null;
    activePane.value = mode;
    window.localStorage.setItem(storage.mode, mode);
    void nextTick(scheduleConnectors);
  },
);

function onDrag(event: PointerEvent) {
  if (event.pointerId !== pointerId || !panes.value) {
    return;
  }
  // The same slop keeps a click on a wire or the separator from moving it.
  if (dragRatio.value === null && Math.abs(event.clientX - splitStartX) < 4) return;
  railPress = undefined;
  const rect = splitBounds;
  if (!rect?.width) return;
  const offset = event.clientX - rect.left;
  const edge = offset / rect.width;
  const next = edge < minRatio || edge > maxRatio || rect.width <= RAIL_WIDTH
    ? edge
    : clamp((offset - RAIL_WIDTH / 2) / (rect.width - RAIL_WIDTH));
  if (dragRatio.value === next) return;
  dragRatio.value = next;
  // The guide tracks every move. Rewrapping the editor and resizing the
  // paper on each pixel was much slower than the pointer. Preview the real
  // layout on a pause, committing only on release. Escape restores both.
  window.clearTimeout(splitTimer);
  if (!splitCollapse.value) {
    splitTimer = window.setTimeout(() => { settledRatio.value = next; }, 280);
  }
}

function startDrag(event: PointerEvent, link?: string) {
  const target = divider.value;
  if (!target || event.button !== 0 || pointerId !== null || (link && !event.isPrimary)) return;
  pointerId = event.pointerId;
  splitStartX = event.clientX;
  splitBounds = panes.value?.getBoundingClientRect();
  const y = event.clientY - (splitBounds?.top ?? 0);
  splitHintY = Math.max(6, Math.min((splitBounds?.height ?? 48) - 31, y < 46 ? y + 14 : y - 39));
  window.addEventListener("resize", cancelDrag);
  railPress = link ? { id: wireAtPointer(event,link), x: event.clientX, y: event.clientY } : undefined;
  event.preventDefault();
  target.setPointerCapture(event.pointerId);
  window.addEventListener("keydown", cancelSplitOnEscape, true);
  window.addEventListener("blur", cancelDrag);
}

function cancelSplitOnEscape(event: KeyboardEvent) {
  if (event.key !== "Escape" || event.isComposing) return;
  event.preventDefault();
  event.stopPropagation();
  cancelDrag();
}

function cancelDrag() {
  window.clearTimeout(splitTimer);
  window.removeEventListener("resize", cancelDrag);
  splitBounds = undefined;
  settledRatio.value = null;
  window.removeEventListener("keydown", cancelSplitOnEscape, true);
  window.removeEventListener("blur", cancelDrag);
  const pointer = pointerId;
  pointerId = null;
  if (pointer !== null && divider.value?.hasPointerCapture?.(pointer)) {
    divider.value.releasePointerCapture(pointer);
  }
  dragRatio.value = null;
  railPress = undefined;
}

function cancelSplitPointer(event: PointerEvent) {
  if (event.pointerId === pointerId) cancelDrag();
}

function endDrag(event: PointerEvent) {
  if (event.pointerId !== pointerId) return;
  // A quick release can carry a newer position than the last pointermove.
  // In particular, the user can reverse an edge collapse before lifting.
  onDrag(event);
  const next = dragRatio.value;
  const press = railPress;
  cancelDrag();
  if (press && Math.hypot(press.x - event.clientX, press.y - event.clientY) < 4) {
    selectRailWire(press.id);
    return;
  }
  // Keep the handle mounted until pointer-up so the drag can reverse at an edge.
  if (next === null) {
    return;
  }
  if (next < minRatio || next > maxRatio) {
    collapsePane(next < minRatio ? "left" : "right");
  } else {
    ratios[workMode.mode.value] = next;
    persistLayout();
    scheduleConnectors();
  }
}

function onDividerPointerDown(event: PointerEvent) {
  dismissFirstUseHint();
  startDrag(event);
}

const theoryPane = ref<HTMLElement | null>(null);
const codePane = ref<HTMLElement | null>(null);
const sourcePane = ref<{
  draftText?: (path: string) => string | undefined;
  readingPosition?: () => EditorPosition | undefined;
  restoreReadingPosition?: (saved: EditorPosition) => boolean | undefined;
  getLineAnchor: (line: number) => LineAnchor | null;
  getRangeAnchor?: (start: number, end: number, code?: Pick<CodeAnchor, "startColumn" | "endColumn">) => CodeRangeAnchor | null;
  selectionForBox?: (box: Bounds, precise: boolean) => CodeSelection | null;
  wordAtPoint?: (x:number, y:number) => CodeSelection | null;
  relayout?: () => void;
} | null>(null);
const linksView = ref<TheoryLinksView | null>(null);
const { descriptions: termDescriptions, preview: termPreview, hide: hideTerms, reveal: showTerms } = useBlockTerms({
  registry: linksView,
  document: () => ({ root: workspace.state.project?.root, path: workspace.state.theoryPath }),
});
const followLinks = computed(() => {
  const firstLinkByRegion = new Map<string, TheoryLink>();
  const file = linksView.value?.file;
  if (file) {
    const regionIds = new Set(
      file.regions
        .filter((region) => !region.muted && region.theory.path === workspace.state.theoryPath)
        .map((region) => region.id),
    );
    for (const link of file.links) {
      const id = link.regionId;
      if (props.readingDesk && link.review === "draft") continue;
      if (id && !link.muted && regionIds.has(id) &&
          (!firstLinkByRegion.has(id) || (link.code.path === workspace.state.selectedPath &&
            firstLinkByRegion.get(id)?.code.path !== workspace.state.selectedPath))) {
        firstLinkByRegion.set(id, link);
      }
    }
  }
  return firstLinkByRegion;
});
const followPaused = ref(false);
const followTarget = ref<{ regionId: string; path: string; start: number; startColumn?: number | null } | null>(null);
let followFrame = 0;
let followGeneration = 0;
let resolvingChoice: number | null = null;
let linksGeneration = 0;
let needsInitialAlignment = true;
const navigator = ref<InstanceType<typeof PairNavigator>>();
const chosenLink = ref<string | null>(null);
let scrollingToChoice = false;
function releaseChoiceScroll() {
  scrollingToChoice = false;
}
const pairNotice = ref("");
const unresolvedChoice = ref<string>();
watch([pairNotice,chosenLink], () => { unresolvedChoice.value = undefined; }, {flush:"sync"});
const readingOrder = ref<string[]>([]);
const cardPages = ref(new Map<string, number>());

function syncReadingOrder() {
  const marks = theoryPane.value?.querySelectorAll<HTMLElement>(".theory-region-mark[data-region-id]");
  const positions = new Map<string, number>();
  for (const mark of marks ?? []) {
    const page = mark.closest<HTMLElement>(".pdf-page")?.dataset.page;
    for (const id of markOwnerIds(mark)) {
      if (!positions.has(id)) positions.set(id, page === undefined ? 0 : Number(page) + 1);
    }
  }
  for (const region of currentRegions.value) {
    if (region.theory.area) positions.set(region.id, region.theory.area.page);
  }
  const ids = [...positions.keys()].sort((a, b) => positions.get(a)! - positions.get(b)!);
  if (positions.size !== cardPages.value.size || ids.some(id => positions.get(id) !== cardPages.value.get(id))) {
    cardPages.value = positions;
  }
  if (ids.length !== readingOrder.value.length || ids.some((id, i) => id !== readingOrder.value[i])) {
    readingOrder.value = ids;
  }
}

let firstReading = true;
function alignFirstVisiblePair() {
  if (trail.restoring) return;
  if (!needsInitialAlignment || !readingOrder.value.length || !followLinks.value.size ||
      !workspace.state.file || !theoryPane.value?.querySelector(".theory-scroll")) return;
  const pdf = theoryPane.value.querySelector(".pdf-reader");
  if (pdf?.getAttribute("data-text-ready") === "false") return;
  needsInitialAlignment = false;
  if (props.readingDesk && firstReading) {
    firstReading = false;
    const { project, theoryPath, file } = workspace.state;
    if (project && theoryPath && !chosenLink.value && !activeCardId.value) {
      if (startPreference(project.root) === "pinned") {
        const pin = readReadingPin(project.root + "::" + theoryPath);
        if (pin && documentCards.value.some(c => c.region.id === pin.card)) {
          emit("resume", pin.card, pin.link, true);
          return;
        }
      }
      // The same visible page may have several implementations in one file.
      // Avoid revealing a line over the editor's restored selection and scroll.
      const prior = readReadingChoice(project.root, theoryPath, file.path);
      if (prior && documentCards.value.some(c => c.region.id === prior.card)) {
        const target = documentPairs.value.find(p => p.link.id === prior.link &&
          p.region.id === prior.card && p.link.code.path === file.path);
        if (!prior.link || target) {
          selectedRegionId.value = activeCardId.value = prior.card;
          chosenLink.value = target?.link.id ?? null;
        }
      }
      if (prior || Object.hasOwn(readEditorViewMemory(project.root), file.path)) return;
    }
  }
  // The initial aligned pair is distinct from following a user's scroll.
  if (preferences.locked || props.readingDesk && startPreference(workspace.state.project?.root??"")==="last") return;
  // Do not replace a restored or manually opened source tab just to show a link.
  if ((pdf || !(workspace.state.activeLine > 1)) && !followTarget.value && !chosenLink.value) onTheoryScroll(true);
}
watch([readingOrder, followLinks, () => workspace.state.file], alignFirstVisiblePair, { flush: "post" });

watch(() => workspace.state.project?.root, () => {
  firstReading = true;
  linksGeneration++;
  linksView.value = null;
  void loadLinks();
}, { flush: "sync" });

watch([() => workspace.state.theoryPath, () => workspace.state.project?.root], () => {
  followGeneration++;
  needsInitialAlignment = true;
  chosenLink.value = null;
  selectedRegionId.value = null;
  activeCardId.value = null;
  releaseChoiceScroll();
  pairNotice.value = "";
  readingOrder.value = [];
  cardPages.value = new Map();
  followTarget.value = null;
}, { flush: "sync" });

watch(
  () => workspace.state.selectedPath,
  path => {
    followGeneration++;
    // A pinned passage can open a different file with several implementations.
    // Keep the chosen endpoint only when it belongs to this passage and file.
    const choice=chosenLink.value && linksById.value.get(chosenLink.value);
    if (!choice || choice.code.path!==path || choice.regionId!==activeCardId.value ||
        choice.theory.path!==workspace.state.theoryPath) chosenLink.value=null;
    pairNotice.value = "";
  },
  { flush: "sync" },
);

watch([() => workspace.state.selectedPath, workMode.mode], ([path, mode]) => {
  if ((mode !== "theory" && !chosenLink.value) || followTarget.value?.path !== path) {
    followTarget.value = null;
  }
});

async function loadLinks() {
  const load = bridge.loadTheoryLinks;
  if (!load) {
    return;
  }
  const request = ++linksGeneration;
  const root = workspace.state.project?.root;
  try {
    const view = await load();
    if (request === linksGeneration && root === workspace.state.project?.root) {
      linksView.value = view;
      readingOrderDirty = true;
      void nextTick(scheduleConnectors);
    }
  } catch {
    if (request === linksGeneration && root === workspace.state.project?.root) {
      linksView.value = null;
      void nextTick(scheduleConnectors);
    }
  }
}

function onTheoryScroll(initial = false) {
  if (trail.restoring || (!initial && (independent.value || blocks.tool !== "read"))) return;
  // Smooth scrolling can cross several unrelated marks before the chosen
  // passage enters the reading band. Keep drawing, but don't navigate again.
  if (scrollingToChoice) return;
  if (workMode.mode.value !== "theory" || followPaused.value || followFrame || resolvingChoice === followGeneration) {
    return;
  }
  const generation = ++followGeneration;
  followFrame = window.requestAnimationFrame(async () => {
    followFrame = 0;
    if (followPaused.value || workMode.mode.value !== "theory") {
      return;
    }
    const pane = theoryPane.value;
    const links = followLinks.value;
    if (!pane || links.size === 0) {
      return;
    }
    const paneRect = pane.getBoundingClientRect();
    const reader = pane.querySelector<HTMLElement>(".pdf-reader") ?? pane.querySelector<HTMLElement>(".theory-scroll");
    if (reader?.dataset.textReady === "false") return;
    const bandTop = initial || reader?.scrollTop === 0 ? paneRect.top : paneRect.top + paneRect.height * 0.2;
    const bandBottom = paneRect.top + paneRect.height * (initial ? 1 : 0.6);
    if (generation !== followGeneration || !paneRect.height) return;
    // PDF boxes, including figures without a text layer, participate in the
    // same reading band and ambiguity checks as text-anchored regions.
    const candidates: { owners: string[]; rect: RectLike; mark?: HTMLElement }[] = [];
    const measureMark = paperMarkBounds();
    for (const mark of pane.querySelectorAll<HTMLElement>(".theory-region-mark[data-region-id]")) {
      const rect = measureMark(mark);
      if (rect.bottom >= bandTop && rect.top <= bandBottom) candidates.push({ owners: markOwnerIds(mark), rect, mark });
    }
    for (const region of currentRegions.value) {
      const area = region.theory.area;
      if (!area || !links.has(region.id)) continue;
      const rect = measureArea(pane, area);
      if (rect && rect.bottom >= bandTop && rect.top <= bandBottom) candidates.push({ owners: [region.id], rect });
    }
    if (chosenLink.value && followTarget.value && candidates.some(c => c.owners.includes(followTarget.value!.regionId))) return;
    candidates.sort((a,b) => a.rect.top - b.rect.top);
    for (const { mark, owners } of candidates) {
      for (const id of owners) {
        const link = links.get(id);
        if (!link) {
          continue;
        }
        if (id !== followTarget.value?.regionId) {
          if (initial && (link.code.path !== workspace.state.file?.path || link.review === "draft")) continue;
          if (props.readingDesk && !initial) {
            const matches = documentPairs.value.filter(p => p.region.id === id && p.link.review === "confirmed"
              && p.region.review === "confirmed" && p.link.code.path === workspace.state.file?.path);
            if (matches.length !== 1) {
              pairNotice.value = matches.length ? "有多处实现，点击选择" : link.code.path!==workspace.state.file?.path ? "对应实现位于其他文件，点击选择" : "请选择已确认的实现";
              return;
            }
            if (sourcePane.value?.draftText?.(link.code.path) !== undefined) return;
          }
          const result = await resolveCodeFile(link.code, readLinkedSource, workspace.state.tree);
          if (generation !== followGeneration || followPaused.value || workMode.mode.value !== "theory") return;
          // Selecting another owner of the same formula may not scroll the reader.
          const currentOwners = mark ? markOwnerIds(mark) : owners;
          if (
            (mark && !pane.contains(mark)) || links !== followLinks.value ||
            currentOwners.length !== owners.length || owners.some((owner, i) => owner !== currentOwners[i])
          ) return;
          if (result.status !== "exact" && result.status !== "moved") continue;
          chosenLink.value = null;
          pairNotice.value = "";
          if (props.readingDesk && !initial && sourcePane.value?.getLineAnchor(result.start)?.visible) {
            selectedRegionId.value = activeCardId.value = id;
            followTarget.value = null;
          } else revealCodeTarget(link.code.path, result.start, id);
        }
        return;
      }
    }
  });
}

function onTheoryViewportScroll() {
  scheduleConnectors();
  if (!props.readingDesk) { onTheoryScroll(); return; }
  if (independent.value || preferences.locked || scrollingToChoice || activePane.value !== "theory") return;
  clearTimeout(followTimer);
  followTimer = window.setTimeout(() => onTheoryScroll(), 350);
}

function codeScrolled() {
  blocks.clearWord();
  scheduleConnectors();
  if (trail.restoring || blocks.tool !== "read" || preferences.locked || preferences.scroll !== "both" || activePane.value !== "code" || followPaused.value) return;
  clearTimeout(followTimer);
  followTimer = window.setTimeout(() => {
    const source = sourcePane.value, pane = theoryPane.value;
    if (!source || !pane || activePane.value !== "code" || followPaused.value ||
        source.draftText?.(workspace.state.selectedPath ?? "") !== undefined) return;
    const visible = framePairs.value.flatMap(pair => {
      if (pair.link.review !== "confirmed" || pair.region.review !== "confirmed" || pair.status === "stale") return [];
      const line = source.getLineAnchor(pair.start);
      if (!line?.visible) return [];
      return [{ pair, distance: Math.abs(line.top - line.viewportTop - .35 * (line.viewportBottom - line.viewportTop)) }];
    }).sort((a, b) => a.distance - b.distance);
    const closest = visible[0];
    if (!closest || closest.distance === visible[1]?.distance) return;
    const { region } = closest.pair;
    const rect = pane.getBoundingClientRect();
    const area = region.theory.area && measureArea(pane, region.theory.area);
    const shown = area ? area.bottom >= rect.top && area.top <= rect.bottom :
      Array.from(pane.querySelectorAll<HTMLElement>(".theory-region-mark[data-region-id]")).some(m =>
      markOwnerIds(m).includes(region.id) && m.getBoundingClientRect().bottom >= rect.top && m.getBoundingClientRect().top <= rect.bottom);
    if (shown) selectedRegionId.value = activeCardId.value = region.id;
    else if (activeCardId.value !== region.id) focusRegion(region);
  }, 350);
}

function pauseFollowing() {
  clearTimeout(followTimer);
  if (independent.value || preferences.locked || preferences.scroll === "both") return;
  followGeneration++;
  followPaused.value = true;
  followTarget.value = null;
}

function resumeFollowing() {
  followPaused.value = false;
}

const regionsById = computed(
  () => new Map((linksView.value?.file.regions ?? []).map((region) => [region.id, region])),
);
const linksById = computed(
  () => new Map((linksView.value?.file.links ?? []).map((link) => [link.id, link])),
);
const currentRegions = computed(() =>
  (linksView.value?.file.regions ?? []).filter(
    (region) => region.theory.path === workspace.state.theoryPath,
  ),
);
interface FramePair {
  link: TheoryLink;
  displayCode: CodeAnchor;
  region: TheoryRegion;
  tone: number;
  status: "exact" | "moved" | "stale";
  start: number;
  end: number;
}

/**
 * Every visible association between the open theory document and the open code
 * file. Stale pairs keep their theory frame (dashed) and enter review through
 * the existing rules; only resolved pairs draw a code frame and a connector.
 */
const framePairs = computed<FramePair[]>(() => {
  const file = linksView.value?.file;
  const current = workspace.state.file;
  const content = current?.content;
  if (!file || !current || content === undefined) {
    return [];
  }
  const regions = new Map(file.regions.map((region) => [region.id, region]));
  return file.links.flatMap((link) => {
    if (link.muted || !link.regionId || link.code.path !== current.path) {
      return [];
    }
    const region = regions.get(link.regionId);
    if (!region || region.muted || region.theory.path !== workspace.state.theoryPath) {
      return [];
    }
    const located = resolveCodeRange(content, link.code);
    return [{
      link,
      region,
      tone: regionTone(region.id, region.color),
      displayCode: located.startColumn ? { ...link.code, startColumn: located.startColumn, endColumn: located.endColumn! } : link.code,
      status: located.status,
      start: located.start,
      end: located.end,
    }];
  });
});
const parameters = computed(() => {
  const lines = workspace.state.file?.content?.split(/\r?\n/) ?? [];
  return parameterMarks(framePairs.value.flatMap(pair => {
    const code = pair.displayCode;
    if (pair.status === "stale" || !isInlineAnchor(code,lines[pair.start - 1] ?? "")) return [];
    return [{id:pair.link.id, regionId:pair.region.id, key:codeKey(pair.link.code), line:pair.start,
      name:code.snippet, tone:pair.tone}];
  }));
});
const connectorLinks = computed<ConnectorLink[]>(() =>
  framePairs.value
    .filter((pair) => pair.status !== "stale")
    .map((pair) => ({
      id: pair.link.id,
      regionId: pair.region.id,
      tone: pair.tone,
      codePath: pair.link.code.path,
      start: pair.start,
      end: pair.end,
      active: false,
    })),
);
const otherFileLinks = computed(() => {
  const file = linksView.value?.file;
  if (!file) {
    return [];
  }
  const shownPath = workspace.state.file?.path;
  const regions = new Map(file.regions.map((region) => [region.id, region]));
  return file.links.flatMap((link) => {
    if (link.muted || !link.regionId || link.code.path === shownPath) {
      return [];
    }
    const region = regions.get(link.regionId);
    if (!region || region.muted || region.theory.path !== workspace.state.theoryPath) {
      return [];
    }
    return [{
      id: link.id,
      regionId: region.id,
      path: link.code.path,
      start: link.code.start,
      tone: regionTone(region.id, region.color),
    }];
  });
});
const linkSummary = computed(() => {
  if (!linksView.value) {
    return "";
  }
  const current = connectorLinks.value.length;
  const other = otherFileLinks.value.length;
  if (current && other) {
    return `${current} 条关联 · ${other} 条在其他文件`;
  }
  if (current) {
    return `${current} 条关联`;
  }
  if (other) {
    return `${other} 条关联在其他文件`;
  }
  return "此文档暂无关联代码";
});

const connectorPaths = ref<PlannedPath[]>([]);
const railOrigin = ref(0);
const sourceOrigin = ref(0);
const inspectedWire = ref<string>();
function inspectCurve(event:PointerEvent,id:string) {
  if(!event.buttons && event.pointerType!=="touch")inspectedWire.value=wireAtPointer(event,id);
}
const inspectedRegion=computed(()=>inspectedWire.value ? linksById.value.get(inspectedWire.value)?.regionId : undefined);
const wireTrace = ref<InstanceType<typeof WireTrace>>();
function traceWire(id:string, side:"theory" | "code") {
  const code=linksById.value.get(id)?.code;
  if (code?.startColumn && code.endColumn && code.start===code.end) parameterCue.show(id,"both");
  if (parameters.value.byLink.has(id)) return;
  wireTrace.value?.show(id,side);
}
const connectorTheoryHints = ref<EdgeHint[]>([]);
const connectorCodeHints = ref<EdgeHint[]>([]);
let hoveredMark: HTMLElement | null = null;
const hoveredRegionIds = ref<Set<string>>(new Set());
const hoveredCodeRegionIds = ref<Set<string>>(new Set());
const hoveredLinkIds = ref<Set<string>>(new Set());
function updateHover(target:{value:Set<string>},ids:string[]) {
  const current=target.value;
  if(current.size!==ids.length || ids.some(id=>!current.has(id)))target.value=new Set(ids);
}
const selectedRegionId = ref<string | null>(null);
const FRAMES_ENABLED_KEY = "heron.region-frames-enabled";
const framesEnabled = ref(true);
const framePads = reactive<Record<string, FramePadding>>({});
const cropKey="heron.code-crops:"+root;
let crops=new Map<string,SourceCrop>();
function saveCrop(key:string,crop:SourceCrop) {
  crops.delete(key);
  crops.set(key,crop);
  // Keep previous anchors for undo. Only path, line range, digest and width are stored.
  while (crops.size>4096) crops.delete(crops.keys().next().value!);
  try {window.localStorage.setItem(cropKey,JSON.stringify(Object.fromEntries(crops)));} catch { /* session only */ }
}
let frameSaveTimer = 0;

interface TheoryFrameView {
  key: string;
  portY?: number;
  tone: number;
  regionId: string;
  label: string;
  rect: FrameRect;
  dashed: boolean;
  active: boolean;
}

interface CodeFrameView {
  key: string;
  portY?: number;
  tone: number;
  loose?: boolean;
  precise?: boolean;
  cropped?: boolean;
  linkId: string;
  regionId: string;
  label: string;
  range: string;
  rect: FrameRect;
  dashed: boolean;
  active: boolean;
}

const theoryFrames = ref<TheoryFrameView[]>([]);
const codeFrames = ref<CodeFrameView[]>([]);
// In the compact single-pane layout only the visible pane's frames are drawn;
// the hidden pane's Monaco is not measurable and its frames would float over
// the wrong document.
const shownTheoryFrames = computed(() =>
  constrained.value
    ? visiblePane.value === "theory" ? theoryFrames.value : []
    : hiddenSide.value === null ? theoryFrames.value : [],
);
const shownCodeFrames = computed(() =>
  reference.value ? [] : constrained.value
    ? visiblePane.value === "code" ? codeFrames.value : []
    : hiddenSide.value === null ? codeFrames.value : [],
);
const focusedPort = ref<string>();
watch([() => workspace.state.project?.root, () => workspace.state.theoryPath,
  () => workspace.state.selectedPath, framesEnabled], () => { focusedPort.value=undefined; });

function previewPort(event: PointerEvent, regionId: string, linkId?: string) {
  showTerms(event, regionId);
  if (event.pointerType === "touch" || event.buttons) return;
  // Entering the overlay from the gutter skips both panes' pointermove.
  hoveredMark = null;
  hoveredRegionIds.value = new Set(linkId ? [] : [regionId]);
  hoveredCodeRegionIds.value = new Set(linkId && regionId ? [regionId] : []);
  hoveredLinkIds.value = new Set(linkId ? [linkId] : []);
}
function focusPort(event: FocusEvent, id: string) {
  if (event.target instanceof Element && event.target.matches(":focus-visible")) focusedPort.value = id;
  showTerms(event, id);
}
function blurPort() {
  focusedPort.value = undefined;
  hideTerms();
}

const activeRegionIds = computed(() => {
  const ids = new Set(hoveredRegionIds.value);
  if (focusedPort.value) ids.add(focusedPort.value);
  for (const id of hoveredCodeRegionIds.value) ids.add(id);
  if (selectedRegionId.value) ids.add(selectedRegionId.value);
  return ids;
});

function frameKey(kind: "region" | "link", id: string): string {
  return `${kind}:${id}`;
}

function theoryPadding(regionId: string): FramePadding {
  const padding = regionsById.value.get(regionId)?.theory.area
    ? { top: 0, left: 0, bottom: 0, right: 0 } : DEFAULT_THEORY_PADDING;
  return normalizeFramePadding(framePads[frameKey("region", regionId)], padding);
}

function codePadding(linkId: string): FramePadding {
  return normalizeFramePadding(framePads[frameKey("link", linkId)], DEFAULT_CODE_PADDING);
}

function saveFramePads() {
  try {
    window.localStorage.setItem(frameStorageKey(root), JSON.stringify(framePads));
  } catch {
    // Frames stay adjustable for this session when storage is unavailable.
  }
}

function scheduleFrameSave() {
  window.clearTimeout(frameSaveTimer);
  frameSaveTimer = window.setTimeout(saveFramePads, 250);
}

function loadFramePads() {
  for (const key of Object.keys(framePads)) {
    delete framePads[key];
  }
  let raw: string | null = null;
  try {
    raw = window.localStorage.getItem(frameStorageKey(root));
    crops=parseCrops(window.localStorage.getItem(cropKey));
  } catch {
    raw = null;
  }
  Object.assign(framePads, parseFrameStore(raw));
}

function loadFramesEnabled() {
  try {
    framesEnabled.value = window.localStorage.getItem(FRAMES_ENABLED_KEY) !== "0";
  } catch {
    framesEnabled.value = true;
  }
}

function toggleFrames() {
  framesEnabled.value = !framesEnabled.value;
  try {
    window.localStorage.setItem(FRAMES_ENABLED_KEY, framesEnabled.value ? "1" : "0");
  } catch {
    // The toggle still applies for this session.
  }
  scheduleConnectors();
}


// Capture-phase quick actions and the bubbling pane handler see one event.
const localPoints=new WeakMap<PointerEvent,{x:number;y:number}>();
function pointInPane(event: PointerEvent): { x: number; y: number } | null {
  const previous=localPoints.get(event);
  if(previous)return previous;
  const pane = panes.value;
  if (!pane) return null;
  const rect = pane.getBoundingClientRect();
  const point={ x: event.clientX - rect.left, y: event.clientY - rect.top };
  localPoints.set(event,point);
  return point;
}

interface HintTarget {
  id: string;
  kind: "theory" | "code";
  label: string;
  meta: string;
  path?: string;
  start?: number;
  regionId?: string;
}

interface EdgeHintView {
  id: string;
  side: EdgeSide;
  kind: "theory" | "code";
  tones: number[];
  count: number;
  targets: HintTarget[];
  regionIds: string[];
  linkIds: string[];
  title: string;
}

interface HintPickerState {
  id: string;
  title: string;
  items: HintTarget[];
  left: number;
  top: number;
  width: number;
  placement: "above" | "below";
}

function regionLabel(id: string): string {
  return regionsById.value.get(id)?.label?.trim() || "未命名区域";
}

function lineLabel(start: number, end: number) {
  return start === end ? "L"+start : "L"+start+"–L"+end;
}

function linkLabel(id: string): string {
  const link = linksById.value.get(id);
  return link ? `${basename(link.code.path)}:${link.code.start}` : "关联代码";
}

function theoryHintTarget(id: string): HintTarget {
  const region = regionsById.value.get(id);
  return {
    id,
    kind: "theory",
    label: regionLabel(id),
    meta: region?.theory.path ?? "理论文档",
    path: region?.theory.path,
    regionId: id,
  };
}

function codeHintTarget(id: string): HintTarget | null {
  const link = connectorLinks.value.find((candidate) => candidate.id === id);
  if (!link) {
    return null;
  }
  return {
    id,
    kind: "code",
    label: linkLabel(id),
    meta: regionLabel(link.regionId),
    path: link.codePath,
    start: link.start,
    regionId: link.regionId,
  };
}

const edgeHints = computed<EdgeHintView[]>(() => {
  const views: EdgeHintView[] = [];
  for (const hint of connectorTheoryHints.value) {
    const where = hint.side === "above" ? "视口上方" : "视口下方";
    const labels = hint.regionIds.slice(0, 3).map(regionLabel);
    const targets = hint.regionIds.map(theoryHintTarget);
    views.push({
      id: `theory-${hint.side}`,
      side: hint.side,
      kind: "theory",
      tones: hint.tones,
      count: targets.length,
      targets,
      regionIds: hint.regionIds,
      linkIds: [],
      title: `${where}还有 ${hint.regionIds.length} 个原理区域：${labels.join("、")}${hint.regionIds.length > 3 ? " 等" : ""}。${targets.length > 1 ? "点击选择目标。" : "点击定位。"}`,
    });
  }
  for (const hint of connectorCodeHints.value) {
    const where = hint.side === "above" ? "视口上方" : "视口下方";
    const labels = hint.linkIds.slice(0, 3).map(linkLabel);
    const targets = hint.linkIds.flatMap((id) => {
      const target = codeHintTarget(id);
      return target ? [target] : [];
    });
    views.push({
      id: `code-${hint.side}`,
      side: hint.side,
      kind: "code",
      tones: hint.tones,
      count: targets.length,
      targets,
      regionIds: [],
      linkIds: hint.linkIds,
      title: `${where}还有 ${hint.linkIds.length} 条代码关联：${labels.join("、")}${hint.linkIds.length > 3 ? " 等" : ""}。${targets.length > 1 ? "点击选择目标。" : "点击定位。"}`,
    });
  }
  return views;
});
const aboveHints = computed(() => edgeHints.value.filter((hint) => hint.side === "above"));
const belowHints = computed(() => edgeHints.value.filter((hint) => hint.side === "below"));
const otherFileHint = computed<EdgeHintView | null>(() => {
  const links = otherFileLinks.value;
  if (links.length === 0) {
    return null;
  }
  const paths = [...new Set(links.map((link) => basename(link.path)))];
  const tones = [...new Set(links.map((link) => link.tone))].sort((a, b) => a - b);
  const targets: HintTarget[] = links.map((link) => ({
    id: link.id,
    kind: "code",
    label: `${basename(link.path)}:L${link.start}`,
    meta: regionLabel(link.regionId),
    path: link.path,
    start: link.start,
    regionId: link.regionId,
  }));
  return {
    id: "other-file",
    side: "above",
    kind: "code",
    tones,
    count: targets.length,
    targets,
    regionIds: [],
    linkIds: links.map((link) => link.id),
    title: `${links.length} 条关联在其他文件：${paths.slice(0, 3).join("、")}${paths.length > 3 ? " 等" : ""}。${targets.length > 1 ? "点击选择文件。" : "点击打开关联。"}`,
  };
});

const railBands=shallowRef<[number,number][]>([]);
const railSpacing=computed(()=>{
  const height=toolSpace.value.height;
  const spans=preferences.lines==="hidden" && blocks.tool!=="wire" && !blocks.wire ? [] : railBands.value;
  return {
    top:railHintGaps(aboveHints.value.length+Number(!!otherFileHint.value),height,spans),
    bottom:railHintGaps(belowHints.value.length,height,spans.map(([a,b])=>[height-b,height-a])).reverse(),
  };
});
const hintPicker = ref<HintPickerState | null>(null);
const hintPickerEl = ref<HTMLElement | null>(null);
let hintPickerTrigger: HTMLElement | null = null;

const hintPickerStyle = computed(() => {
  const picker = hintPicker.value;
  if (!picker) {
    return {};
  }
  return {
    left: `${picker.left}px`,
    width: `${picker.width}px`,
    ...(picker.placement === "below"
      ? { top: `${picker.top}px` }
      : { bottom: `${window.innerHeight - picker.top}px` }),
  };
});

function openHintPicker(event: MouseEvent, hint: EdgeHintView) {
  if (hint.targets.length === 0) {
    return;
  }
  if (hint.targets.length === 1) {
    focusHintTarget(hint.targets[0]);
    return;
  }
  const trigger = event.currentTarget;
  if (!(trigger instanceof HTMLElement)) {
    return;
  }
  const rect = trigger.getBoundingClientRect();
  const width = Math.min(248, window.innerWidth - 16);
  hintPicker.value = {
    id: hint.id,
    title: hint.title,
    items: hint.targets,
    left: Math.min(Math.max(rect.left + rect.width / 2 - width / 2, 8), window.innerWidth - width - 8),
    top: hint.side === "above" ? rect.bottom + 6 : rect.top - 6,
    width,
    placement: hint.side === "above" ? "below" : "above",
  };
  hintPickerTrigger = trigger;
  window.addEventListener("pointerdown", onHintPickerPointerDown, true);
  window.addEventListener("resize", onHintPickerDismiss);
  void nextTick(() => hintPickerEl.value?.querySelector<HTMLButtonElement>("button")?.focus());
}

function onHintPickerDismiss() {
  closeHintPicker();
}

function onHintPickerPointerDown(event: PointerEvent) {
  if (event.target instanceof Node && hintPickerEl.value?.contains(event.target)) {
    return;
  }
  closeHintPicker();
}

function closeHintPicker(restoreFocus = false) {
  if (!hintPicker.value) {
    return;
  }
  hintPicker.value = null;
  window.removeEventListener("pointerdown", onHintPickerPointerDown, true);
  window.removeEventListener("resize", onHintPickerDismiss);
  const trigger = hintPickerTrigger;
  hintPickerTrigger = null;
  if (restoreFocus) {
    void nextTick(() => trigger?.focus());
  }
}

function focusHintTarget(target: HintTarget) {
  closeHintPicker();
  if (target.kind === "theory") {
    window.dispatchEvent(
      new CustomEvent("heron-focus-region", {
        detail: { path: target.path ?? workspace.state.theoryPath, regionId: target.regionId },
      }),
    );
    scheduleConnectors();
    return;
  }
  const pair = pairsByLink.value.get(target.id);
  if (pair) void locatePair(pair, "code", true);
}

// A scroll, file switch, or registry edit changes the aggregated targets; do not
// leave a picker listing entries that no longer resolve.
watch([edgeHints, otherFileHint, () => workspace.state.file?.path], () => {
  const open = hintPicker.value;
  if (!open) {
    return;
  }
  const current = [...edgeHints.value, ...(otherFileHint.value ? [otherFileHint.value] : [])]
    .find((hint) => hint.id === open.id);
  const ids = current?.targets.map((target) => target.id).join("|") ?? "";
  if (!current || current.targets.length < 2 || ids !== open.items.map((target) => target.id).join("|")) {
    closeHintPicker();
  }
});

function revealCodeTarget(path: string, start: number, regionId: string, startColumn?:number|null) {
  workspace.selectCode(path);
  activeCardId.value = regionId;
  followTarget.value = { regionId, path, start, startColumn };
  void nextTick(scheduleConnectors);
}

function focusEdgeHint(event: MouseEvent, hint: EdgeHintView) {
  openHintPicker(event, hint);
}

function onTheoryPointerMove(event: PointerEvent) {
  const target = event.target;
  // A captured note can travel across several formulas. Keep their controls
  // and parameter cues quiet until the user releases the note.
  if (target instanceof Element && target.closest(".margin-note,.note-foot")) {
    if (hoveredMark || hoveredRegionIds.value.size) onTheoryPointerLeave();
    return;
  }
  // A corner handle straddles the frame edge. Keep the frame active while the
  // pointer is on it, otherwise the handle would disappear mid-drag.
  if (target instanceof Element && target.closest(".region-frame-handle")) {
    return;
  }
  const mark =
    target instanceof Element
      ? target.closest<HTMLElement>(".theory-region-mark[data-region-id]")
      : null;
  const p = pointInPane(event);
  const child = framesEnabled.value && p && innermost(theoryFrames.value, p);
  if (event.type==="pointermove") {
    parameterCue.hover(event,child && child.rect.height<40 && blocks.tool==="read" ? markFor(child)?.id : undefined,"code");
  }
  if (child && regionsById.value.get(child.regionId)?.theory.area) {
    hoveredMark = null;
    updateHover(hoveredRegionIds,[child.regionId]);
    return;
  }
  // A shared formula belongs to several regions. Hovering the mark itself must
  // light up every owner pair, not only the frame under the pointer.
  if (mark) {
    hoveredMark = mark;
    refreshTheoryHover();
    return;
  }
  if (child) {
    hoveredMark = null;
    updateHover(hoveredRegionIds,[child.regionId]);
    return;
  }
  hoveredMark = null;
  refreshTheoryHover();
}

function refreshTheoryHover() {
  if (hoveredMark && theoryPane.value?.contains(hoveredMark)) {
    updateHover(hoveredRegionIds,markOwnerIds(hoveredMark));
  } else {
    onTheoryPointerLeave();
  }
}

function onTheoryPointerLeave(event?: PointerEvent) {
  parameterCue.leave();
  // Frame handles and tabs are overlay siblings of the pane, not descendants. Moving
  // onto one leaves the pane even though the pair should stay hovered; clearing here
  // would hide the handle under the pointer, which then re-activates the frame.
  if (event?.relatedTarget instanceof Element && event.relatedTarget.closest(".unified-frames")) {
    return;
  }
  hoveredMark = null;
  updateHover(hoveredRegionIds,[]);
}

// Leaving an overlay control for the rail or the other pane must still clear the
// hover, because the pane's own pointerleave already fired when the pointer moved
// onto the control.
function onFrameOverlayLeave(event: PointerEvent) {
  if (event.relatedTarget instanceof Element && event.relatedTarget.closest(".unified-frames")) {
    return;
  }
  hoveredMark = null;
  hoveredRegionIds.value = new Set();
  onCodePointerLeave();
}

function onCodePointerMove(event: PointerEvent) {
  if(reference.value)return;
  const point = pointInPane(event);
  if (!framesEnabled.value || !point) {
    onCodePointerLeave();
    return;
  }
  const frame = innermost(codeFrames.value, point);
  parameterCue.hover(event,frame && blocks.tool==="read" ? markFor(frame)?.id : undefined,"theory");
  updateHover(hoveredCodeRegionIds,frame?.regionId ? [frame.regionId] : []);
  updateHover(hoveredLinkIds,frame ? [frame.linkId] : []);
}

function onCodePointerLeave(event?: PointerEvent) {
  parameterCue.leave();
  if (event?.relatedTarget instanceof Element && event.relatedTarget.closest(".unified-frames")) {
    return;
  }
  updateHover(hoveredCodeRegionIds,[]);
  updateHover(hoveredLinkIds,[]);
}

function markOwnerIds(mark: HTMLElement): string[] {
  if (mark.classList.contains("theory-formula-mark")) {
    const owners = formulaOwnerIds(mark);
    const visible = mark.dataset.regionId;
    return visible && owners.includes(visible)
      ? [visible, ...owners.filter((id) => id !== visible)]
      : owners;
  }
  const id = mark.dataset.regionId;
  return id ? [id] : [];
}

function isLineActive(line: PlannedPath): boolean {
  if (blocks.wire) return blocks.wire === line.id || hoveredLinkIds.value.has(line.id);
  const active = workspace.state.activeLine;
  return (
    line.active ||
    (active >= line.start && active <= line.end) ||
    hoveredLinkIds.value.has(line.id) ||
    activeRegionIds.value.has(line.regionId)
  );
}

const FRAME_CORNERS: FrameCorner[] = ["nw", "ne", "sw", "se"];
const resizingKey = ref<string | null>(null);
let frameDrag: {
  kind: "region" | "link";
  id: string;
  key: string;
  corner: FrameCorner;
  startX: number;
  startY: number;
  base: FramePadding;
} | null = null;

function framePaddingOf(kind: "region" | "link", id: string): FramePadding {
  return kind === "region" ? theoryPadding(id) : codePadding(id);
}

function startFrameResize(
  event: PointerEvent,
  kind: "region" | "link",
  id: string,
  corner: FrameCorner,
) {
  if (event.button !== 0) return;
  event.preventDefault();
  event.stopPropagation();
  const key = frameKey(kind, id);
  frameDrag = {
    kind,
    id,
    key,
    corner,
    startX: event.clientX,
    startY: event.clientY,
    base: { ...framePaddingOf(kind, id) },
  };
  resizingKey.value = key;
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
}

function moveFrameResize(event: PointerEvent) {
  if (!frameDrag) return;
  const dx = event.clientX - frameDrag.startX;
  const dy = event.clientY - frameDrag.startY;
  framePads[frameDrag.key] = resizePadding(frameDrag.base, frameDrag.corner, dx, dy);
  scheduleConnectors();
}

function endFrameResize() {
  if (!frameDrag) return;
  frameDrag = null;
  resizingKey.value = null;
  scheduleFrameSave();
  scheduleConnectors();
}

function adjustFrame(event: KeyboardEvent, kind: "region" | "link", id: string) {
  if (event.ctrlKey || event.metaKey || event.altKey) return;
  if (event.key === "Home") {
    event.preventDefault();
    resetFramePadding(kind, id);
    return;
  }
  const sides: Record<string, keyof FramePadding> = {
    ArrowLeft: "left", ArrowRight: "right", ArrowUp: "top", ArrowDown: "bottom",
  };
  const side = sides[event.key];
  if (!side) return;
  event.preventDefault();
  const key = frameKey(kind, id);
  const current = framePaddingOf(kind, id);
  framePads[key] = normalizeFramePadding(
    { ...current, [side]: current[side] + (event.shiftKey ? -4 : 4) }, current,
  );
  scheduleFrameSave();
  scheduleConnectors();
}

function resetFramePadding(kind: "region" | "link", id: string) {
  const key = frameKey(kind, id);
  delete framePads[key];
  scheduleFrameSave();
  scheduleConnectors();
}

function isTheoryFrameActive(frame: TheoryFrameView): boolean {
  return frame.key === resizingKey.value || activeRegionIds.value.has(frame.regionId);
}

function isCodeFrameActive(frame: CodeFrameView): boolean {
  if (blocks.wire && frame.key !== resizingKey.value) {
    return blocks.wire === frame.linkId || hoveredLinkIds.value.has(frame.linkId);
  }
  if (frame.key === resizingKey.value || activeRegionIds.value.has(frame.regionId)) {
    return true;
  }
  if (hoveredLinkIds.value.has(frame.linkId) || frame.linkId === looseTarget.value?.id) return true;
  const active = workspace.state.activeLine;
  const pair = framePairs.value.find((item) => item.link.id === frame.linkId);
  return Boolean(pair && active >= pair.start && active <= pair.end);
}

function frameStyle(frame: TheoryFrameView | CodeFrameView | Pick<TheoryFrameView,"rect" | "tone" | "portY">) {
  const tone = "regionId" in frame ? markFor(frame)?.tone ?? frame.tone : frame.tone;
  return {
    "--port-y": frame.portY == null ? "50%" : `${frame.portY - frame.rect.top}px`,
    "--block-tone": `var(--region-${tone})`,
    translate: "regionId" in frame && !("linkId" in frame) ? childOffset(frame.regionId) : undefined,
    left: `${frame.rect.left}px`,
    top: `${frame.rect.top}px`,
    width: `${frame.rect.width}px`,
    height: `${frame.rect.height}px`,
  };
}

// Index stored metadata only. Never read an entire project's sources to populate a menu.
const readingPairs = computed<ReadingPair[]>(() => {
  const order = new Map(readingOrder.value.map((id, index) => [id, index]));
  const resolved = new Map(framePairs.value.map(pair => [pair.link.id, pair]));
  const pairs: ReadingPair[] = [];
  for (const link of linksView.value?.file.links ?? []) {
    const region = link.regionId && regionsById.value.get(link.regionId);
    if (!region || region.muted || link.muted) continue;
    const range = resolved.get(link.id);
    pairs.push({
      link, region, tone: regionTone(region.id, region.color), stale: range?.status === "stale",
      range: range && range.status !== "stale" ? lineLabel(range.start,range.end) : undefined,
    });
  }
  const rank = ({ region }: ReadingPair) => region.theory.path === workspace.state.theoryPath
    ? order.get(region.id) ?? order.size : order.size + 1;
  return pairs.sort((a, b) => rank(a) - rank(b));
});
const pairsByLink = computed(() => new Map(readingPairs.value.map(pair => [pair.link.id, pair])));
const activePairId = computed(() => {
  const pairs = readingPairs.value;
  // Undo can remove a wire while its paper block stays selected.
  if (chosenLink.value && pairsByLink.value.has(chosenLink.value)) return chosenLink.value;
  const target = followTarget.value;
  const regionId = selectedRegionId.value ?? target?.regionId;
  return pairs.find(p => p.region.id === regionId && p.link.code.path === workspace.state.selectedPath)?.link.id
    ?? pairs.find(p => p.region.id === regionId)?.link.id
    ?? pairs.find(p => p.range && p.region.theory.path === workspace.state.theoryPath &&
      shownTheoryFrames.value.some(f=>f.regionId===p.region.id))?.link.id
    ?? pairs.find(p => p.range && p.region.theory.path === workspace.state.theoryPath)?.link.id ?? null;
});

const documentPairs = computed(() => readingPairs.value.filter(pair =>
  pair.region.theory.path === workspace.state.theoryPath,
));
const documentSources = computed(() => [...new Set(documentPairs.value.map(pair => pair.link.code.path))]);
const looseTarget = ref<{ id: string; path: string; start: number } | null>(null);
const looseBlocks = computed(() => {
  const file = linksView.value?.file;
  const paired = new Set(file?.links.map(link => codeKey(link.code)));
  return file?.codeBlocks?.filter(block => !paired.has(codeKey(block.code))) ?? [];
});
watch([() => workspace.state.selectedPath, () => workspace.state.project?.root, followTarget, looseBlocks], () => {
  const id = looseTarget.value?.id;
  if (id && (followTarget.value || workspace.state.selectedPath !== looseTarget.value?.path ||
      !looseBlocks.value.some(b => b.id === id))) looseTarget.value = null;
});
async function openBlock(block: CodeBlock) {
  trail.remember();
  const version = ++followGeneration;
  const view = linksView.value;
  const result = await resolveCodeFile(block.code, readLinkedSource, workspace.state.tree);
  if (version !== followGeneration || view !== linksView.value) return;
  if (result.status !== "exact" && result.status !== "moved") {
    blocks.notify("代码块已变化或文件不可用，请核对 " + block.code.path, true);
    return;
  }
  if (collapsedSide.value === "right") restorePane();
  revealPane("code");
  followTarget.value = null;
  chosenLink.value = null;
  workspace.selectCode(block.code.path);
  looseTarget.value = { id:block.id, path:block.code.path, start:result.start };
  await nextTick();
  scheduleConnectors();
}
const documentCards = computed(() => {
  const order = new Map(readingOrder.value.map((id, i) => [id, i]));
  const pairs = new Map<string, ReadingPair[]>();
  for (const pair of documentPairs.value) {
    const list = pairs.get(pair.region.id) ?? [];
    list.push(pair);
    pairs.set(pair.region.id, list);
  }
  const regions = currentRegions.value
    .filter(r => !r.muted && (r.summary.trim() || r.source === "user" || pairs.has(r.id)))
    .sort((a, b) => (order.get(a.id) ?? order.size) - (order.get(b.id) ?? order.size));
  return regionEntries(regions).map(({ region, depth }) => ({
    region, depth, page: cardPages.value.get(region.id),
    pairs: pairs.get(region.id) ?? [],
  }));
});
// A personal card may have no source. Its selection must not be inferred from
// the last code jump, which may belong to another passage on the same page.
const activeCardId = ref<string | null>(null);
const PaperAdaptation=defineAsyncComponent(()=>import("./PaperAdaptation.vue"));
const reference=shallowRef<PriorImplementation>();
let priorGeneration=0;
function hidePrior(){
  priorGeneration++;
  if(!reference.value)return;
  reference.value=undefined;
  void nextTick(()=>{sourcePane.value?.relayout?.();scheduleConnectors();});
}
function openAdaptedFile(path:string,line:number,id?:string){
  hidePrior();
  if(id)chosenLink.value=id;
  revealPane("code");
  if(navigation)navigation.openCode(path,line);
  else workspace.selectCode(path);
}
async function showPrior(id:string){
  hidePrior();
  const current=unlinkedCard.value;
  const {project}=workspace.state;
  const view=linksView.value;
  if(!project || !view || !current || current.id!==id || !props.readingDesk || bridge.mode!=="tauri" ||
    blocks.tool!=="read" || !current.theory.path.startsWith("papers/paper-"))return;
  const digest=theoryPane.value?.querySelector<HTMLElement>(".pdf-reader")?.dataset.digest;
  if(!digest)return;
  const generation=priorGeneration;
  try{
    const prior=await findPrior(project.root,view,current,digest);
    if(!prior || generation!==priorGeneration || linksView.value!==view || activeCardId.value!==id ||
      workspace.state.project?.root!==project.root || documentPairs.value.some(p=>p.region.id===id))return;
    reference.value=prior;
    if(collapsedSide.value==="right")restorePane();
    if(constrained.value)revealPane("code");
  }catch{
    if(generation===priorGeneration)pairNotice.value="无法读取本机版本记录。";
  }
}
const unlinkedCard = computed(() => {
  const id = activeCardId.value;
  if (!id || documentPairs.value.some(pair => pair.region.id === id)) return;
  return documentCards.value.find(card => card.region.id === id)?.region;
});

const currentPassage = computed(() => {
  if (unlinkedCard.value) return null;
  return documentPairs.value.find(pair=>pair.link.id===activePairId.value)?.region.id ?? null;
});

const currentCardLink = computed(() => documentPairs.value.find(pair =>
  pair.link.id === activePairId.value && pair.region.id === activeCardId.value,
)?.link.id);

watch([activeCardId, currentCardLink, () => workspace.state.file?.path, () => workspace.state.fileLoading],
  ([card, link, source, loading]) => {
    const { project, theoryPath, selectedPath } = workspace.state;
    if (!props.readingDesk || needsInitialAlignment || loading || !project || !theoryPath ||
        !source || source !== selectedPath || !linksView.value) return;
    rememberReadingChoice(project.root, theoryPath, source, card ? { card, link } : null);
  }, { flush: "post" });

function openCard(id: string, savedLink?: string, resumeOnly = false) {
  if (!resumeOnly) trail.remember();
  const region = documentCards.value.find(card => card.region.id === id)?.region;
  if (!region) return;
  const matches = documentPairs.value.filter(pair => pair.region.id === id);
  const pair = savedLink ? matches.find(item => item.link.id === savedLink)
    : matches.find(item => item.link.code.path === workspace.state.selectedPath) ?? matches[0];
  // The original passage must remain reachable even if its source has disappeared.
  if (collapsedSide.value === "left") restorePane();
  revealPane("theory");
  followGeneration++;
  chosenLink.value = null;
  followTarget.value = null;
  pairNotice.value = "";
  scrollingToChoice = true;
  focusRegion(region);
  if (resumeOnly) { chosenLink.value = pair?.link.id ?? null; return; }
  if (savedLink && !pair) {
    pairNotice.value = "固定的源码关联已移除，请重新选择";
    return;
  }
  if (pair && !constrained.value) void locatePair(pair, "code", true, false);
  if (!pair)void showPrior(id);
}

function openSource(path: string) {
  hidePrior();
  const matches = documentPairs.value.filter(pair => pair.link.code.path === path);
  const pair = matches.find(item => item.link.id === activePairId.value)
    ?? matches.find(item => item.region.id === activeCardId.value) ?? matches[0];
  // Choosing a source is part of the search for the other endpoint. The
  // file's first unrelated link must not pull the paper off the chosen page.
  if (pair) void locatePair(pair, "code", !!blocks.pending || !!blocks.staged.length);
}

const readerPanel=ref<InstanceType<typeof TheoryPanel>>();
const outline=computed(()=>readerPanel.value?.outline);
function visitPaper(target:{page:number}|{section:number}|{occurrence:PaperOccurrence}) {
  trail.remember();
  if (collapsedSide.value==="left") restorePane();
  revealPane("theory");
  activatePane("theory");
  void nextTick(()=>{
    if ("occurrence" in target) readerPanel.value?.visitOccurrence(target.occurrence);
    else if ("page" in target) readerPanel.value?.visitPage(target.page);
    else readerPanel.value?.visitSection(target.section);
  });
}
defineExpose({ outline, traceWire, visitPaper, documentSources, documentCards, activeCardId, currentCardLink, openCard, openSource, looseBlocks, looseTarget, openBlock,
  hasDraft: (path: string) => sourcePane.value?.draftText?.(path) !== undefined });

function focusRegion(region: TheoryRegion) {
  activeCardId.value = region.id;
  window.dispatchEvent(new CustomEvent("heron-focus-region", {
    detail: { path: region.theory.path, regionId: region.id },
  }));
  selectedRegionId.value = region.id;
}

async function readLinkedSource(path: string) {
  const disk = await readResearchSource(bridge, workspace.state.project?.root, path);
  const draft = sourcePane.value?.draftText?.(path);
  return draft === undefined ? disk : { path, content: draft };
}

async function locatePair(pair: ReadingPair, side: WorkMode, keepScroll = false, record = true) {
  if (record) trail.remember();
  const { link, region } = pair;
  const generation = ++followGeneration;
  const view = linksView.value;
  pairNotice.value = "";
  if (side === "theory") {
    if (collapsedSide.value === "left") restorePane();
    scrollingToChoice = true;
    focusRegion(region);
    chosenLink.value = link.id;
    return;
  }
  resolvingChoice = generation;
  const result = await resolveCodeFile(link.code, readLinkedSource, workspace.state.tree);
  if (resolvingChoice === generation) resolvingChoice = null;
  if (generation !== followGeneration || view !== linksView.value) return;
  if (result.status !== "exact" && result.status !== "moved") {
    chosenLink.value = link.id;
    if (folderFrom(link.code.path) && !hasReference(link.code.path,workspace.state.sourceFolders)) {
      pairNotice.value = "请在「全部文件」重新引用原目录";
    } else if (result.status === "stale") {
      pairNotice.value = "代码已变化";
      if (workspace.state.selectedPath !== link.code.path) unresolvedChoice.value = link.id;
    } else {
      pairNotice.value = result.status === "missing" ? "文件不存在，请在复核中重新绑定" : "暂时无法读取代码，请重试";
    }
    return;
  }
  if (collapsedSide.value === "right") restorePane();
  if (!keepScroll) {
    scrollingToChoice = !constrained.value || region.theory.path !== workspace.state.theoryPath;
    if (scrollingToChoice) focusRegion(region);
  }
  revealPane("code");
  revealCodeTarget(link.code.path, result.start, region.id, result.startColumn ?? link.code.startColumn);
  chosenLink.value = link.id;
  selectedRegionId.value = region.id;
}

// A changed excerpt cannot be used as a location. Only an explicit command
// opens its file without selecting the previous line range or changing the link.
function inspectUnlocated(pair: ReadingPair) {
  if (pair.link.id !== unresolvedChoice.value || activePairId.value !== pair.link.id) return;
  const path = pair.link.code.path;
  if (folderFrom(path) && !hasReference(path,workspace.state.sourceFolders)) return;
  trail.remember();
  hidePrior();
  if (collapsedSide.value === "right") restorePane();
  revealPane("code");
  followTarget.value = null;
  if (navigation) navigation.openCode(path);
  else workspace.selectCode(path);
  chosenLink.value = pair.link.id;
  activeCardId.value = pair.region.id;
  pairNotice.value = "代码已变化，待复核";
}

function chooseRegion(ids: string[], keepScroll = false) {
  const matches = readingPairs.value.filter(p => ids.includes(p.region.id));
  if (matches.length === 1) void locatePair(matches[0], "code", keepScroll);
  else if (matches.length > 1) {
    followGeneration++;
    navigator.value?.show(ids);
  }
}

function onTheoryClick(event: MouseEvent) {
  if (event.defaultPrevented || event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey ||
      !(event.target instanceof Element) || event.target.closest("button, a, input, textarea, [contenteditable]") ||
      window.getSelection()?.isCollapsed === false && window.getSelection()?.toString()) return;
  const mark = event.target.closest<HTMLElement>(".theory-region-mark[data-region-id]");
  const bounds = panes.value?.getBoundingClientRect();
  const face = bounds && innermost(shownTheoryFrames.value, {
    x: event.clientX - bounds.left, y: event.clientY - bounds.top,
  });
  if (face && (regionsById.value.get(face.regionId)?.theory.area || event.target.closest(".pdf-page"))) {
    if (blocks.tool === "read") blocks.pick({side:"theory", id:face.regionId});
    selectedRegionId.value = activeCardId.value = face.regionId;
    chooseRegion([face.regionId], true);
  } else if (mark) chooseRegion(markOwnerIds(mark), true);
}

function focusCodeFrame(frame: CodeFrameView) {
  const pair = pairsByLink.value.get(frame.linkId);
  if (pair && !pair.stale) void locatePair(pair, "theory");
}

const faces = computed<BlockFace[]>(() => [
  ...shownTheoryFrames.value.map(f => ({
    id: f.regionId, side: "theory" as const, rect: f.rect, portY: f.portY, tone: f.tone, label: f.label,
  })),
  ...shownCodeFrames.value.map(f => ({
    id: f.linkId, side: "code" as const, precise: f.precise, rect: f.rect, portY: f.portY, tone: f.tone, label: f.label + " " + f.range,
  })),
]);
async function savedSource(path: string) {
  const root = workspace.state.project?.root;
  const saved = await readResearchSource(bridge, root, path);
  if (!root || workspace.state.project?.root !== root) throw new Error("项目已切换，请重新选择");
  const draft = sourcePane.value?.draftText?.(path);
  if (draft !== undefined && draft !== saved.content) throw new Error("源码有未保存的编辑，请先保存再建立对应");
  if (workspace.state.file?.path === path && saved.content !== workspace.state.file.content) {
    throw new Error("磁盘源码已变化，请重新打开文件再核对");
  }
  return saved.content;
}

function quotePage(id:string) {
  const pages = new Set<HTMLElement>();
  for (const mark of theoryPane.value?.querySelectorAll<HTMLElement>(".theory-region-mark[data-region-id]") ?? []) {
    if (!markOwnerIds(mark).includes(id)) continue;
    const page = mark.closest<HTMLElement>(".pdf-page");
    if (page) pages.add(page);
  }
  return pages.size === 1 ? [...pages][0] : null;
}

const blocks = reactive(useBlockEditor({
  panes, registry: linksView, faces,
  context: () => {
    const file = workspace.state.file;
    return { root: workspace.state.project?.root, paper: workspace.state.theoryPath,
      path: file?.path, saved: file?.content, draft: file ? sourcePane.value?.draftText?.(file.path) : undefined };
  },
  sourceSelection: (box, precise) => {
    const pane=sourcePane.value;
    const selection=pane?.selectionForBox?.(box, precise);
    if (!selection) return null;
    const range=pane?.getRangeAnchor?.(selection.startLine,selection.endLine,selection);
    const crop=precise && range && !range.span ? measureCrop(range,box) : undefined;
    return {selection:crop ? {...selection,crop} : selection,
      frame:range ? codeFrameRect(range,DEFAULT_CODE_PADDING,crop) : null};
  },
  saveCrop,
  pageFor: quotePage,
  sourceWord: point => sourcePane.value?.wordAtPoint?.(point.x, point.y) ?? null,
  existingLink:(paper,source)=>connectionIds.value.get(source)?.find(id=>{
    const link=linksById.value.get(id);
    return link?.regionId===paper && link.role==="implements" && !link.muted && link.review==="confirmed";
  }),
  sourceRect: selection => {
    const range = sourcePane.value?.getRangeAnchor?.(selection.startLine, selection.endLine, selection);
    return range ? codeFrameRect(range, DEFAULT_CODE_PADDING,selection.crop) : null;
  },
  readSource: savedSource,
  trace: traceWire,
  revealFrames: () => { if (!framesEnabled.value) toggleFrames(); },
  onChanged: async (target, id, pairedSource) => {
    const sourceInView = pairedSource && shownCodeFrames.value.some(frame => frame.linkId === pairedSource);
    const resized = target?.side === "code" ? linksById.value.get(target.id) : undefined;
    const regionId = target?.side === "theory" ? target.id : resized?.regionId ?? activeCardId.value ?? currentPassage.value;
    followGeneration++;
    selectedRegionId.value = activeCardId.value = regionId;
    const prior = chosenLink.value && linksById.value.get(chosenLink.value);
    chosenLink.value = id ?? resized?.id ?? (prior && prior.regionId === regionId ? prior.id : null);
    followTarget.value = null;
    await loadLinks();
    if (pairedSource && id && chosenLink.value === id) {
      const pair = pairsByLink.value.get(id);
      if (pair && !faces.value.some(f => f.side==="theory" && f.id===pair.region.id)) {
        focusRegion(pair.region);
      }
      if (pair && !sourceInView && !constrained.value) await locatePair(pair,"code",true,false);
    }
    scheduleConnectors();
  },
  jump: face => {
    if (face.side === "theory") {
      selectedRegionId.value = activeCardId.value = face.id;
      chooseRegion([face.id]);
    } else {
      const frame = shownCodeFrames.value.find(f => f.linkId === face.id);
      if (frame) focusCodeFrame(frame);
    }
  },
}));
const trail = useReadingHistory({
  root: () => workspace.state.project?.root,
  navigation,
  capture: () => {
    const state = workspace.state;
    if (!props.readingDesk || !state.project || state.theoryLoading || state.fileLoading) return null;
    const reader = readerPanel.value?.readingPosition?.();
    const source = sourcePane.value?.readingPosition?.();
    if (!reader && !source) return null;
    return {
      root: state.project.root, document: state.theoryPath,
      reader, source, passage: activeCardId.value, link: activePairId.value,
    };
  },
  restore: async (target, current) => {
    followGeneration++;
    clearTimeout(followTimer);
    const state = workspace.state;
    looseTarget.value = null;
    followTarget.value = null;
    if (target.document && state.theoryPath !== target.document) workspace.selectTheory(target.document);
    if (target.source && state.selectedPath !== target.source.path) workspace.selectCode(target.source.path);
    needsInitialAlignment = false;
    await nextTick();
    const started = performance.now();
    const frame = () => new Promise<void>(resolve => requestAnimationFrame(() => resolve()));
    while (current() && performance.now() - started < 10000) {
      await frame();
      if (!current()) return false;
      if (state.theoryLoading || state.fileLoading) continue;
      if (target.document && (state.theoryPath !== target.document || state.theoryError)) return false;
      if (target.source && (state.selectedPath !== target.source.path || state.fileError)) return false;
      if (target.reader && !readerPanel.value?.restoreReadingPosition(target.reader)) {
        const otherDigest = theoryPane.value?.querySelector<HTMLElement>(".pdf-reader")?.dataset.digest;
        if (target.reader.pdf && otherDigest && otherDigest !== target.reader.pdf.digest) return false;
        continue;
      }
      if (target.source && !sourcePane.value?.restoreReadingPosition?.(target.source)) continue;
      scrollingToChoice = true;
      chosenLink.value = target.link && linksById.value.has(target.link) ? target.link : null;
      selectedRegionId.value = activeCardId.value = target.passage && regionsById.value.has(target.passage) ? target.passage : null;
      pairNotice.value = "";
      scheduleConnectors();
      await frame();
      return current();
    }
    return false;
  },
  unavailable: () => blocks.notify("原来的文档或代码位置已不可用", true),
});

function keyboardFace(event: MouseEvent, side: BlockFace["side"], id: string) {
  if (event.detail !== 0) return;
  const face = faces.value.find(f => f.side === side && f.id === id);
  if (face) blocks.clickFace(face, event.ctrlKey || event.metaKey);
}
async function blockHistory(direction: "undo" | "redo") {
  const previous=activeCardId.value ?? currentPassage.value;
  const parent=previous && regionsById.value.get(previous)?.parentId;
  blocks.reset();
  if (direction === "undo") await readerPanel.value?.undoLastChange();
  else await readerPanel.value?.redoLastChange();
  await loadLinks();
  if (previous && !regionsById.value.has(previous)) {
    const id=parent && regionsById.value.has(parent) ? parent : null;
    activeCardId.value=selectedRegionId.value=id;
    chosenLink.value=null;
  }
}
const quickActions=ref<InstanceType<typeof BlockActions>>();
const toolSpace=ref({width:0,height:0,top:0});
const connectionIds=computed(()=>connectionsByBlock(linksView.value?.file));
function writeRemark(id:string, choices?:string[]) {
  readerPanel.value?.editLinkNote(id,choices);
}
const detach=ref<{id:string; hash:string; caption:string; note:string}>();
const detachDialog=ref<HTMLDialogElement>();
function requestDisconnect(id:string) {
  const view=linksView.value;
  const link=view?.file.links.find(l=>l.id===id);
  if (!link || !view || blocks.busy) return;
  if (blocks.wire!==id) blocks.selectWire(id);
  if (!link.note.trim() && !view.file.evidence?.some(e=>e.linkId===id)) {
    void blocks.disconnect();
    return;
  }
  detach.value={id,hash:view.hash,note:link.note,
    caption:regionLabel(link.regionId??"")+" ↔ "+(link.code.symbol || basename(link.code.path))+" · "+lineLabel(link.code.start,link.code.end)};
  void nextTick(()=>detachDialog.value?.showModal());
}
function keepAndDetach() {
  const pending=detach.value;
  detach.value=undefined;
  if (!pending || pending.id!==blocks.wire || pending.hash!==linksView.value?.hash) {
    blocks.notify("关联已变化，请重新选择",true);
    return;
  }
  void blocks.disconnect(true);
}
watch([()=>workspace.state.project?.root,()=>workspace.state.theoryPath,()=>workspace.state.selectedPath],()=>{
  detach.value=undefined;
  quickActions.value?.close();
});
function blockCommand(action:"connect"|"refine"|"parameter"|"note"|"select", face:BlockFace) {
  if (blocks.busy) return;
  if (action==="note") {
    if (face.side==="theory") readerPanel.value?.writeBlockCard(face.id);
    return;
  }
  blocks.mode("draw");
  blocks.pick(face);
  if (action==="connect") blocks.startPair();
  else if (action==="refine") beginRefinement();
  else if (action==="parameter") {
    if (pickedGlyph.value || !pickedRegion.value?.theory.path.toLowerCase().endsWith(".pdf")) startParameter();
    else beginRefinement(true);
  }
}
function locateFromControl(pair:ReadingPair, side:WorkMode, pointer=false, keepScroll=false) {
  const code=pair.link.code;
  if (pointer && !pair.stale && code.startColumn && code.endColumn && code.start===code.end) {
    parameterCue.show(pair.link.id,side);
  }
  void locatePair(pair,side,keepScroll);
}
function jumpFromBlock(id:string,from:BlockFace["side"],pointer:boolean) {
  const pair=pairsByLink.value.get(id);
  if (!pair) return blocks.notify("关联已变化，请重新选择",true);
  blocks.mode("read");
  locateFromControl(pair,from==="theory"?"code":"theory",pointer,true);
}
function framePointerDown(event:PointerEvent) {
  // Annotations own their pointer gestures in every tool mode. Letting a note
  // drag fall through to the page would draw a new region underneath it.
  if (event.target instanceof Element && event.target.closest("[data-candidate-preview],.block-quick-actions,.card-pins,.note-foot")) return;
  blocks.down(event);
}
function framePointerMove(event:PointerEvent) {
  blocks.move(event);
  if (!blocks.interacting) quickActions.value?.over(event,pointInPane);
}

const pickedRegion = computed(() => {
  const face = blocks.selected;
  if (face?.side === "theory" && blocks.tool === "draw" && !blocks.staged.length && !blocks.parameter) {
    return regionsById.value.get(face.id);
  }
});
const pickedGlyph = computed(() => !!pickedRegion.value && !!blocks.selected && isGlyphBox(blocks.selected.rect));
const refining = shallowRef<{original:TheoryRegion; regions:TheoryRegion[]; parameter:boolean} | null>(null);
function beginRefinement(parameter=false) {
  const region = pickedRegion.value;
  const file = linksView.value?.file;
  const pane = panes.value?.getBoundingClientRect();
  if (!region || !file || !pane) return;

  // Project quote-only ancestors into the current page for the magnifier.
  // The parent's text anchor remains authoritative and is never rewritten.
  const projected = new Map<string,TheoryRegion>();
  const seen = new Set<string>();
  let current: TheoryRegion | undefined = region;
  while (current && !seen.has(current.id)) {
    const id = current.id;
    seen.add(id);
    if (!current.theory.area && current.theory.path === region.theory.path) {
      const frame = shownTheoryFrames.value.find(f => f.regionId === id);
      const page = quotePage(id);
      const digest = page?.closest<HTMLElement>(".pdf-reader")?.dataset.digest;
      if (frame && !frame.rect.clipped && page && digest) {
        const paper = localRect(page.getBoundingClientRect(),pane.left,pane.top);
        const area = pageArea(frame.rect,paper,Number(page.dataset.page)+1,digest);
        if (area.right > area.left && area.bottom > area.top) {
          projected.set(id,{...current,theory:{...current.theory,area}});
        }
      }
    }
    current = current.parentId ? regionsById.value.get(current.parentId) : undefined;
  }
  const original = projected.get(region.id) ?? region;
  if (!original.theory.area) return blocks.notify("请将同一页内的原文框完整滚动到视野中再细分",true);
  refining.value = {original, parameter, regions:file.regions.map(r => projected.get(r.id) ?? r)};
}
function saveDetail(id:string, theory:TheoryRange, label:string, hash:string, parameter:boolean) {
  const area = refining.value?.regions.find(r => r.id === id)?.theory.area;
  refining.value = null;
  if (parameter) {
    blocks.startParameter({owner:id,theory,title:label,hash,quoteArea:area});
    revealParameterSource();
  } else void blocks.addDetail(id,theory,label,hash,area);
}
watch(() => pickedRegion.value?.id, id => {
  if (refining.value?.original.id !== id) refining.value = null;
});
function pickRelative(id: string) {
  refining.value = null;
  const relative = faces.value.find(f => f.side === "theory" && f.id === id);
  if (relative) blocks.clickFace(relative);
  else blocks.notify("请将目标框滚动到视野内", true);
}
function writeBlockCard() {
  const region = pickedRegion.value;
  if (!region || blocks.busy) return;
  blocks.mode("read");
  selectedRegionId.value = activeCardId.value = region.id;
  if (chosenLink.value && linksById.value.get(chosenLink.value)?.regionId !== region.id) chosenLink.value = null;
  readerPanel.value?.writeBlockCard(region.id);
}
function hasGrips(frame: TheoryFrameView | CodeFrameView) {
  const face = blocks.selected;
  if (!face || blocks.parameter || blocks.tool === "wire" || blocks.staged.length || blocks.wire || blocks.busy || frame.rect.clipped) return false;
  return "linkId" in frame ? face.side === "code" && face.id === frame.linkId
    : face.side === "theory" && face.id === frame.regionId;
}
function edgeHandles(frame: TheoryFrameView | CodeFrameView) {
  if (!hasGrips(frame)) return [];
  if ("linkId" in frame) return frame.precise ? ["e"] : frame.rect.height>=36 ? ["n","s","e"] : ["n","s"];
  if (frame.rect.width < 38) return [];
  if (!regionsById.value.get(frame.regionId)?.theory.area && !workspace.state.theoryPath?.toLowerCase().endsWith(".pdf")) {
    return blocks.tool === "draw" ? ["n","s"] : [];
  }
  const edges = ["n","s"];
  // The left edge only shares space with the corners. On the right the
  // connector has priority, and can move when several targets are stacked.
  if (frame.rect.height >= 36) edges.push("w");
  const port = frame.portY == null ? frame.rect.height / 2 : frame.portY - frame.rect.top;
  if (port >= 38 && port - 12 < frame.rect.height) edges.push("e");
  return edges;
}
const removable = computed(() => {
  const face = blocks.selected;
  if (!face || blocks.wire || blocks.parameter || blocks.tool !== "draw") return false;
  if (face.side === "code") return linksView.value?.file.codeBlocks?.some(b => b.id === face.id);
  const region = regionsById.value.get(face.id);
  return region?.source === "user" && !region.summary.trim() &&
    !linksView.value?.file.links.some(l => l.regionId === face.id);
});
const ImplementationCompare=defineAsyncComponent(()=>import("./ImplementationCompare.vue"));
const BlockPairPreview=defineAsyncComponent(()=>import("./BlockPairPreview.vue"));
const comparing = ref(false);
function chooseImplementation(id:string, line?:number,path?:string) {
  const pair = pairsByLink.value.get(id);
  if (!pair) return;
  blocks.mode("read");
  if (line) {
    trail.remember();
    followGeneration++;
    if (collapsedSide.value==="right") restorePane();
    revealPane("code");
    revealCodeTarget(path??pair.link.code.path,line,pair.region.id);
    chosenLink.value=pair.link.id;
    selectedRegionId.value=pair.region.id;
    return;
  }
  void locatePair(pair,"code");
}
const implementation = ref<InstanceType<typeof WireReview>>();
const reviewTarget = computed(() => {
  if (!props.readingDesk || bridge.mode !== "tauri" || (!blocks.wire && unlinkedCard.value)) return;
  const id = blocks.wire ?? activePairId.value;
  return readingPairs.value.find(pair => pair.link.id === id && pair.link.review === "confirmed" &&
    pair.link.role === "implements" && pair.region.theory.path === workspace.state.theoryPath);
});
const canCompare=computed(()=>!!reviewTarget.value &&
  optionsFor(reviewTarget.value.region.id,linksView.value?.file.links ?? []).links.length>1);
function hasSourceDraft(path:string) {
  return sourcePane.value?.draftText?.(path)!==undefined;
}
watch(()=>reviewTarget.value?.region.id,()=>{comparing.value=false;});
watch([()=>workspace.state.theoryPath,()=>workspace.state.selectedPath,()=>blocks.tool],hidePrior);
watch(activeCardId,id=>{if(id)void showPrior(id);else hidePrior();},{flush:"post"});
function replaceReviewedLink(id: string) {
  blocks.selectWire(id);
  blocks.beginMove();
}
const focusedLink = computed(() => blocks.wire ?? (currentPassage.value ? activePairId.value : null));
const focusedRegion = computed(() => blocks.wire ? linksById.value.get(blocks.wire)?.regionId : currentPassage.value);
// Keep the drag preview consistent with the saved parent/child move.
const family=computed(()=>{
  const focus=blocks.resizing;
  return blocks.movingPaper && focus?.side==="theory" ? movingChildren(focus.id,currentRegions.value) : new Set<string>();
});
const familyOffset=computed(()=>{
  if(!family.value.size)return;
  const from=shownTheoryFrames.value.find(f=>f.regionId===blocks.resizing?.id)?.rect;
  const to=blocks.draftBox?.rect;
  if(from && to)return {dx:to.left-from.left,dy:to.top-from.top};
});
function childOffset(id:string){
  if(!family.value.has(id))return;
  const offset=familyOffset.value;
  return offset && offset.dx+"px "+offset.dy+"px";
}
const routePreview=computed(()=>blocks.resizing && dragRoutes(blocks.resizing,family.value,
  connectorPaths.value,shownTheoryFrames.value,shownCodeFrames.value,connectionIds.value));
const shownPaths = computed(() => {
  const draw=routePreview.value;
  const box=blocks.draftBox?.rect;
  if(!draw || !box)return connectorPaths.value;
  const delta=familyOffset.value;
  return draw(box,delta?.dx??0,delta?.dy??0,railOrigin.value,sourceOrigin.value);
});
const railWires = computed(() => {
  if (!props.readingDesk || blocks.tool !== "read" || blocks.busy || checkpointFrame.value ||
      preferences.lines === "hidden" || dragRatio.value !== null) return [];
  return connectorPaths.value.filter(line => !dense.value || isLineActive(line) || line.id === focusedLink.value);
});
function selectRailWire(id: string) {
  inspectedWire.value = undefined;
  if (!railWires.value.some(line => line.id === id)) return;
  if (blocks.wire === id) blocks.reset();
  else blocks.selectWire(id);
}
function describeWire(id: string) {
  const pair = pairsByLink.value.get(id);
  if (!pair) return linkLabel(id);
  const code = pair.link.code;
  const target = [code.symbol, pair.range || "L" + code.start, basename(code.path)].filter(Boolean).join(" ");
  return regionLabel(pair.region.id) + " ↔ " + target;
}
const selectedParameter = computed(() => parameters.value.byLink.get(blocks.wire ?? ""));
// Search near the glyph first. The outside lane remains the safe fallback on dense pages.
const paperBadgeInset = 35;
const paperWireBands = shallowRef<[number,number][]>([]);
const badgeBounds = ref({ paperTop:0, paperBottom:0, codeTop:0, codeBottom:0 });
interface PairBadge { mark:ParameterMark;side:WorkMode;x:number;y:number;near:boolean }
const pairBadges=shallowRef<PairBadge[]>([]);
const parameterCue=useParameterCue((id,side)=>{
  const mark=parameters.value.byLink.get(id);
  if (!mark || blocks.parameter || !framesEnabled.value) return;
  const matches=pairBadges.value.filter(b=>b.mark.key===mark.key);
  const paper=matches.some(b=>b.side==="theory" && b.mark.regionId===mark.regionId);
  const code=matches.some(b=>b.side==="code");
  if (side==="both" ? (paper && code) || (constrained.value && (paper || code)) : side==="theory" ? paper : code) return mark;
});
watch([()=>workspace.state.project?.root,framesEnabled],parameterCue.cancel);
function placeBadges(pane:HTMLElement,origin:RectLike,wires:Bounds[]) {
  const badges:PairBadge[] = [];
  const index = parameters.value;
  if (!index.byLink.size) return badges;
  const {paperTop,paperBottom,codeTop,codeBottom} = badgeBounds.value;
  const paperX = railOrigin.value - paperBadgeInset;
  const codeX = sourceOrigin.value + 11;
  const mid = (f: TheoryFrameView | CodeFrameView) => (f.rect.top + f.rect.bottom) / 2;
  const obstacles=preferences.lines==="hidden" ? [] : wires;
  for (const f of [...shownTheoryFrames.value,...shownCodeFrames.value]) {
    if (markFor(f)) {
      if (f.rect.height<40) obstacles.push(f.rect);
      continue;
    }
    const x="linkId" in f ? f.rect.left : f.rect.right;
    const y=f.portY ?? mid(f);
    obstacles.push({left:x-10,right:x+10,top:y-10,bottom:y+10});
  }
  const layout=badgeLayout(pane,origin,obstacles);
  const paperView={left:24,top:paperTop+2,right:railOrigin.value-21,bottom:paperBottom-2};
  const codeView={left:sourceOrigin.value+24,top:codeTop+2,right:origin.width-16,bottom:codeBottom-2};
  const paperLane = markerLane(paperTop,paperBottom,shownTheoryFrames.value
    .filter(f => Math.abs(f.rect.right - paperX) < 22 && !index.byPaper.has(f.regionId))
    .map(f => f.portY ?? mid(f)), preferences.lines === "hidden" ? [] : paperWireBands.value);
  const codeLane = markerLane(codeTop,codeBottom,shownCodeFrames.value
    .filter(f => Math.abs(f.rect.left - codeX) < 22 && !index.byLink.has(f.linkId))
    .map(f => f.portY ?? mid(f)));
  for (const frame of shownTheoryFrames.value) {
    for (const mark of index.byPaper.get(frame.regionId) ?? []) {
      const width=Math.max(16,5+8*String(mark.number).length);
      const near=layout.place(frame.rect,paperView,width,true);
      const y=near?.y ?? paperLane(mid(frame));
      if (y!=null) badges.push({mark,side:"theory",near:!!near,...(near ?? layout.reserve({x:paperX,y},width))});
    }
  }
  for (const frame of shownCodeFrames.value) {
    const mark = index.byLink.get(frame.linkId);
    if (!mark) continue;
    const width=Math.max(16,5+8*String(mark.number).length);
    const near=layout.place(frame.rect,codeView,width,false);
    const y=near?.y ?? codeLane(mid(frame));
    if (y!=null) badges.push({mark,side:"code",near:!!near,...(near ?? layout.reserve({x:codeX,y},width))});
  }
  return badges;
}
const hotParameter = ref<string>();
const activeParameter = computed(() => {
  const index = parameters.value;
  if (!index.byLink.size) return;
  if (hotParameter.value) return index.byLink.get(hotParameter.value);
  for (const id of hoveredLinkIds.value) if (index.byLink.has(id)) return index.byLink.get(id);
  for (const id of hoveredRegionIds.value) if (index.byPaper.has(id)) return index.byPaper.get(id)?.[0];
  return selectedParameter.value ?? index.byLink.get(focusedLink.value ?? "");
});
function pairCaption(mark: ParameterMark) {
  return mark.number + "   " + regionLabel(mark.regionId) + "  ↔  " + mark.name + "   ·   L" + mark.line;
}
function markFor(frame: TheoryFrameView | CodeFrameView) {
  if ("linkId" in frame) return parameters.value.byLink.get(frame.linkId);
  const group = parameters.value.byPaper.get(frame.regionId);
  return group?.find(m => m.number === activeParameter.value?.number) ?? group?.[0];
}
function activateParameter(mark: ParameterMark, side: WorkMode, event:MouseEvent) {
  const pair = framePairs.value.find(p => p.link.id === mark.id);
  if (!pair || pair.status === "stale") return;
  const other=side==="theory"?"code":"theory";
  const inView=side==="theory"
    ? shownCodeFrames.value.some(f=>!f.rect.clipped && markFor(f)?.key===mark.key)
    : shownTheoryFrames.value.some(f=>f.regionId===mark.regionId && !f.rect.clipped);
  if (event.detail) parameterCue.show(mark.id,other);
  if (blocks.wire!==mark.id) blocks.selectWire(mark.id);
  // A number is also a return target. Leave the reading position alone
  // when both occurrences are visible. Only reveal the missing side.
  if (inView) return;
  if (side === "theory") {
    trail.remember();
    if (collapsedSide.value === "right") restorePane();
    revealPane("code");
    activeCardId.value = selectedRegionId.value = mark.regionId;
    chosenLink.value = mark.id;
    followTarget.value = {regionId:mark.regionId, path:pair.displayCode.path,
      start:pair.start, startColumn:pair.displayCode.startColumn};
  } else {
    const target = readingPairs.value.find(p => p.link.id === mark.id);
    if (target) void locatePair(target,"theory");
  }
}
function startParameter() {
  blocks.startParameter();
  revealParameterSource();
}
function revealParameterSource() {
  if (collapsedSide.value === "right") restorePane();
  revealPane("code");
}
const dropHint=computed(()=>{
  const wire=blocks.preview;
  if(!wire?.target)return;
  if(blocks.refusedDrop)return blocks.refusedDrop.hint;
  if(blocks.multipleDrop)return "松开加入多选";
  if(blocks.guided)return "松开预览";
  if(blocks.redirecting)return "松开改接";
  if(wire.existing)return "已关联 · 松开选中";
  return wire.inline ? "松开配对" : "松开连线";
});
const instruction = computed(() => {
  const preview = blocks.preview;
  if (preview) {
    if (blocks.refusedDrop) return blocks.refusedDrop.reason;
    if (blocks.multipleDrop) return preview.target ? "松开将两端加入多选，预览配对后再保存" : "拖到另一端，松开加入多选";
    if (blocks.guided) return "拖到另一端，松开预览";
    const target = preview.target;
    if(preview.existing && target)return "已有关联，松开选中 · "+target.label;
    if (blocks.redirecting) return target ? "松开改接 · " + target.label : "拖到新的原文或代码块 · 松开空白处取消";
    if (preview.inline) return target ? "松开配对变量 · " + target.label : "对准原文块，松开配对变量";
    if (target) return "松开连线 · " + target.label;
    return preview.start.side === "theory" ? "拖到对应的代码块或圆点" : "拖到对应的原文块或圆点";
  }
  if (blocks.busy) return "正在保存…";
  if (blocks.message) return blocks.message;
  if (blocks.parameter) return (blocks.pendingDetail ? "第 2 步 · "+blocks.pendingDetail.title+" → " : "")+"点一下代码中的变量，或拖选同一行表达式 · Esc 取消";
  if (selectedParameter.value) return pairCaption(selectedParameter.value);
  if (blocks.guided) return blocks.staged[0]?.side === "theory"
    ? "原文已选，点选或框选代码 · 可切换文件"
    : "代码已选，点选或框选原文";
  if (blocks.staged.length) return `已选 ${blocks.group.paper.length} 个原文块、${blocks.group.source.length} 个代码块，点击增减选择`;
  if (blocks.moving) return "点新原文块或新代码块替换同侧端点，另一端保持不动。Esc 取消";
  if (blocks.wire) return describeWire(blocks.wire);
  if (blocks.pending) {
    const prefix = blocks.pinned ? "已固定" : "已选";
    return prefix + (blocks.pending.side === "theory" ? "原文，可滚动或切换文件后点选代码块" : "代码，请点选原文块");
  }
  if (blocks.tool === "read" && activeParameter.value && (hotParameter.value ||
    hoveredLinkIds.value.has(activeParameter.value.id) || hoveredRegionIds.value.has(activeParameter.value.regionId))) return pairCaption(activeParameter.value);
  if (pickedGlyph.value) return blocks.selected?.label + " · 选「配对变量」，再点代码里的变量";
  if (blocks.tool === "draw" && blocks.selected) return blocks.selected.label + " · 拖方柄调整，拖圆点连线";
  if (blocks.tool === "draw") return "拖动框选，框内可继续细分 · Shift 按整行框选代码 · Ctrl 多选";
  if (blocks.tool === "wire") return "拖动或点选两块 · 拖已有线改接，点击断开 · Ctrl 多选";
  if (workspace.state.theoryPaths?.length === 0 && !workspace.state.treeLoading) return "添加论文后，就能将原文块连到代码";
  if (!readingPairs.value.length) return "先框选论文和代码，再从圆点拖线连接两块";
  return "";
});
watch(framesEnabled, enabled => { if (!enabled) blocks.mode("read"); });

function rectOf(element: Element): RectLike {
  const rect = element.getBoundingClientRect();
  return {
    left: rect.left,
    top: rect.top,
    right: rect.right,
    bottom: rect.bottom,
    width: rect.width,
    height: rect.height,
  };
}

function localRect(rect: RectLike, originX: number, originY: number): RectLike {
  return {
    left: rect.left - originX,
    top: rect.top - originY,
    right: rect.right - originX,
    bottom: rect.bottom - originY,
    width: rect.width,
    height: rect.height,
  };
}

// A checkpoint with a modified implementation may no longer match the
// original paper wire. Draw the verified excerpt separately, never include
// it in block hit testing, selection, dependency review or the registry.
const checkpointFrame=ref<{rect:FrameRect;d:string;link:string;start:number;end:number}>();
const visibleCheckpoint=computed(()=>{
  const mark=props.outline;
  const current=workspace.state.file;
  if (!mark || !current || mark.path!==current.path || mark.paper!==workspace.state.theoryPath ||
      mark.link!==activePairId.value || mark.card!==activeCardId.value ||
      blocks.tool!=="read" || blocks.wire || hasSourceDraft(mark.path)) return;
  const pair=framePairs.value.find(p=>p.link.id===mark.link && p.region.id===mark.card);
  if(pair?.status!=="stale"||current.content.split(/\r?\n/).slice(mark.start-1,mark.end).join("\n")!==mark.snippet)return;
  return mark;
});
const pendingSymbol=shallowRef<FrameRect | null>(null);
function clearConnectors() {
  pendingSymbol.value=null;
  checkpointFrame.value=undefined;
  paperWireBands.value=[];
  railBands.value=[];
  pairBadges.value=[];
  connectorPaths.value = [];
  connectorTheoryHints.value = [];
  connectorCodeHints.value = [];
  theoryFrames.value = [];
  codeFrames.value = [];
}

function localFrame(rect: FrameRect, originX: number, originY: number): FrameRect {
  return {
    left: rect.left - originX,
    top: rect.top - originY,
    right: rect.right - originX,
    bottom: rect.bottom - originY,
    width: rect.width,
    height: rect.height,
    clipped: rect.clipped,
  };
}

function updateConnectors() {
  const pane = panes.value;
  const theory = theoryPane.value;
  const code = codePane.value;
  const source = sourcePane.value;
  if (
    !pane || !theory || !code || !source ||
    !linksView.value?.file
  ) {
    clearConnectors();
    return;
  }
  const panesRect = rectOf(pane);
  if (panesRect.width <= 0 || panesRect.height <= 0) {
    clearConnectors();
    return;
  }
  const theoryRect = localRect(rectOf(theory), panesRect.left, panesRect.top);
  const codeRect = localRect(rectOf(code), panesRect.left, panesRect.top);
  const scrollElement = theory.querySelector<HTMLElement>(".pdf-reader") ?? theory.querySelector<HTMLElement>(".theory-scroll");
  const viewport = localRect(
    rectOf(scrollElement ?? theory),
    panesRect.left,
    panesRect.top,
  );
  toolSpace.value={width:panesRect.width,height:panesRect.height,top:Math.max(viewport.top,32)};
  if (parameters.value.byLink.size) {
    const editor = code.querySelector(".monaco-editor")?.getBoundingClientRect();
    badgeBounds.value = {
      paperTop: viewport.top, paperBottom: viewport.bottom,
      codeTop: editor ? editor.top - panesRect.top : codeRect.top,
      codeBottom: editor ? editor.bottom - panesRect.top : codeRect.bottom,
    };
  }
  const railLeft = theoryRect.right;
  railOrigin.value = railLeft;
  const railRight = codeRect.left;
  sourceOrigin.value = railRight;
  const wireBounds:Bounds[]=[];
  const splitVisible = !hiddenSide.value && railRight > railLeft;
  const theoryVisible = constrained.value
    ? visiblePane.value === "theory"
    : hiddenSide.value !== "left";
  const codeVisible = constrained.value
    ? visiblePane.value === "code"
    : hiddenSide.value !== "right";
  if (!theoryVisible && !codeVisible) {
    clearConnectors();
    return;
  }
  if (theoryVisible && viewport.height <= 0) {
    clearConnectors();
    return;
  }

  // The first click of a parameter pair is still a preview. Keep it anchored
  // to the paper as the user switches source files or scrolls the document.
  const detail=blocks.pendingDetail?.theory;
  const area=theoryVisible && detail?.path===workspace.state.theoryPath && detail?.area;
  const symbol=area && measureArea(theory,area);
  pendingSymbol.value=symbol
    ? frameRectFor([localRect(symbol,panesRect.left,panesRect.top)],{top:2,bottom:2,left:2,right:2},viewport)
    : null;
  const pairedIds = new Set(framePairs.value.map(pair => pair.region.id));
  // A confirmed passage remains a usable endpoint when opening a different
  // repository. Only the code frames and wires depend on the selected file.
  const visibleRegions = currentRegions.value.filter(r => !r.muted &&
    ((props.readingDesk && r.review === "confirmed") || pairedIds.has(r.id) || r.source === "user" || r.theory.area));
  const framedIds = new Set(visibleRegions.map(r => r.id));
  const fragmentMap = new Map<string, RectLike[]>();
  const quoteOnlyIds = new Set(visibleRegions.filter(r => !r.theory.area).map(r => r.id));
  if (quoteOnlyIds.size) {
    const measureMark = paperMarkBounds();
    for (const mark of theory.querySelectorAll<HTMLElement>(
      ".theory-region-mark[data-region-id]",
    )) {
      const owners = markOwnerIds(mark);
      const framed = owners.some(id => framedIds.has(id));
      if (mark.hasAttribute("data-framed") !== framed) mark.toggleAttribute("data-framed", framed);
      if (!framed || !owners.some(id => quoteOnlyIds.has(id))) continue;
      const rect = localRect(measureMark(mark), panesRect.left, panesRect.top);
      if (rect.width <= 0 || rect.height <= 0) {
        continue;
      }
      for (const id of owners) {
        if (!quoteOnlyIds.has(id) || !regionsById.value.has(id)) {
          continue;
        }
        const fragments = fragmentMap.get(id);
        if (fragments) {
          fragments.push(rect);
        } else {
          fragmentMap.set(id, [rect]);
        }
      }
    }
  }
  for (const region of visibleRegions) {
    if (!region.theory.area) continue;
    const rect = measureArea(theory, region.theory.area);
    if (rect) fragmentMap.set(region.id, [localRect(rect, panesRect.left, panesRect.top)]);
  }
  const columnEl = theory.querySelector<HTMLElement>(".doc-markdown");
  const column = columnEl && !props.readingDesk
    ? localRect(rectOf(columnEl), panesRect.left, panesRect.top)
    : null;

  const showFrames = framesEnabled.value;
  const nextTheoryFrames: TheoryFrameView[] = [];
  const nextCodeFrames: CodeFrameView[] = [];
  const theoryFrameRects = new Map<string, FrameRect>();
  const pairsByRegion = new Map<string, FramePair[]>();
  for (const pair of framePairs.value) {
    const list = pairsByRegion.get(pair.region.id);
    if (list) {
      list.push(pair);
    } else {
      pairsByRegion.set(pair.region.id, [pair]);
    }
  }

  if (showFrames && theoryVisible) {
    for (const region of visibleRegions) {
      const regionId = region.id;
      const pairs = pairsByRegion.get(regionId) ?? [];
      const block = unionRects(fragmentMap.get(regionId) ?? []);
      if (!block) {
        continue;
      }
      // In the reading desk, use the selected fragments, never the whole Markdown column.
      const columnBlock: RectLike = {
        left: column ? column.left : block.left,
        top: block.top,
        right: column ? column.right : block.right,
        bottom: block.bottom,
        width: column ? column.width : block.width,
        height: block.height,
      };
      const rect = frameRectFor([columnBlock], theoryPadding(regionId), viewport);
      if (!rect) {
        continue;
      }
      theoryFrameRects.set(regionId, rect);
      nextTheoryFrames.push({
        tone: regionTone(region.id, region.color),
        key: frameKey("region", regionId),
        regionId,
        label: region.label?.trim() || "未命名区域",
        rect,
        dashed: region.review === "draft" || pairs.some((pair) => pair.status === "stale"),
        active: false,
      });
    }
  }

  const codeAnchors = new Map<string, AnchorPoint | null>();
  for (const pair of framePairs.value) {
    if (pair.status === "stale") {
      continue;
    }
    const range = showFrames && codeVisible
      ? source.getRangeAnchor?.(pair.start, pair.end, pair.displayCode)
      : null;
    if (showFrames && codeVisible) {
      const crop=crops.get(codeKey(pair.link.code));
      const frame = range ? codeFrameRect(range, codePadding(pair.link.id),crop) : null;
      if (frame) {
        const local = localFrame(frame, panesRect.left, panesRect.top);
        nextCodeFrames.push({
          key: frameKey("link", pair.link.id),
          precise: !!range?.span, cropped: !!crop,
          tone: pair.tone,
          linkId: pair.link.id,
          regionId: pair.region.id,
          label: basename(pair.link.code.path),
          range: lineLabel(pair.start,pair.end),
          rect: local,
          dashed: pair.link.review === "draft" || pair.region.review === "draft",
          active: false,
          });
        if (splitVisible) {
          codeAnchors.set(pair.link.id, {
            x: local.left,
            y: (local.top + local.bottom) / 2,
            visible: true,
            side: null,
          });
        }
        continue;
      }
    }
    if (!splitVisible) {
      continue;
    }
    // The range already measured its first line. A second Monaco read on
    // every scroll only helps when there is no measurable range at all.
    const line = range?.start ?? source.getLineAnchor?.(pair.start);
    if (!line) {
      codeAnchors.set(pair.link.id, null);
      continue;
    }
    const codeX = Math.max(
      codeRect.left + 6,
      Math.min(codeRect.left + line.left, codeRect.right - 2),
    );
    const anchor = codeAnchor(line, codeX);
    codeAnchors.set(pair.link.id, { ...anchor, y: anchor.y - panesRect.top });
  }

  if (showFrames && codeVisible) {
    const current = workspace.state.file;
    const linked = new Set(framePairs.value.map(pair => codeKey(pair.link.code)));
    for (const block of linksView.value.file.codeBlocks ?? []) {
      if (linked.has(codeKey(block.code))) continue;
      if (!current || current.path !== block.code.path || current.content === undefined) continue;
      const { start, end, status, startColumn, endColumn } = resolveCodeRange(current.content, block.code);
      if (status === "stale") continue;
      const range = source.getRangeAnchor?.(start, end, startColumn ? { ...block.code, startColumn, endColumn: endColumn! } : block.code);
      const crop=crops.get(codeKey(block.code));
      const frame = range && codeFrameRect(range, codePadding(block.id),crop);
      if (!frame) continue;
      nextCodeFrames.push({
        key: frameKey("link", block.id), tone: block.color, linkId: block.id, precise: !!range?.span, cropped: !!crop,
        regionId: "", loose: true, label: basename(block.code.path),
        range: lineLabel(start,end), rect: localFrame(frame, panesRect.left, panesRect.top),
        dashed: false, active: false,
      });
    }
    // Render one face per shared endpoint. Every link keeps an independent curve.
    const endpoints = new Map<string, CodeFrameView>();
    for (const frame of nextCodeFrames) {
      const link = linksById.value.get(frame.linkId);
      const key = link ? codeKey(link.code) : frame.key;
      if (!endpoints.has(key) || (blocks.wire ?? activePairId.value) === frame.linkId) endpoints.set(key, frame);
    }
    nextCodeFrames.splice(0, nextCodeFrames.length, ...endpoints.values());
    for (const frame of nextCodeFrames) {
      const depth = nextCodeFrames.filter(other => other !== frame &&
        other.rect.top <= frame.rect.top && other.rect.bottom >= frame.rect.bottom &&
        other.rect.height > frame.rect.height && other.rect.width >= frame.rect.width).length;
      const inset = Math.min(depth, 3) * 5;
      if (!inset || frame.cropped || frame.precise || frame.rect.width < 160) continue;
      frame.rect = { ...frame.rect, left: frame.rect.left + inset, right: frame.rect.right - inset,
        width: frame.rect.width - 2 * inset };
      const anchor = codeAnchors.get(frame.linkId);
      if (anchor) anchor.x = frame.rect.left;
    }
  }
  spreadPorts(nextTheoryFrames, "right");
  spreadPorts(nextCodeFrames, "left");
  const mark=visibleCheckpoint.value;
  checkpointFrame.value=undefined;
  if(mark && !parameters.value.byLink.has(mark.link) && showFrames && splitVisible && theoryVisible && codeVisible) {
    const paper=theoryFrameRects.get(mark.card);
    const range=source.getRangeAnchor?.(mark.start,mark.end);
    const rect=range && codeFrameRect(range,DEFAULT_CODE_PADDING);
    if(rect && paper){
      const local=localFrame(rect,panesRect.left,panesRect.top);
      const from:AnchorPoint={x:paper.right,y:(paper.top+paper.bottom)/2,visible:true,side:null,inline:paper};
      const to:AnchorPoint={x:local.left,y:(local.top+local.bottom)/2,visible:true,side:null};
      checkpointFrame.value={rect:local,d:connectorPath(from,to,railLeft,railRight),link:mark.link,start:mark.start,end:mark.end};
    }
  }
  if (splitVisible) {
    const positions = new Map(nextCodeFrames.map(f => [f.linkId, f]));
    const shared = new Map(framePairs.value.flatMap(p => {
      const face = positions.get(p.link.id);
      return face ? [[codeKey(p.link.code), face] as const] : [];
    }));
    for (const pair of framePairs.value) {
      const face = shared.get(codeKey(pair.link.code));
      const anchor = codeAnchors.get(pair.link.id);
      if (face && anchor) {
        anchor.x = face.rect.left;
        anchor.y = face.portY ?? anchor.y;
        if (face.precise && !face.rect.clipped) anchor.inline = face.rect;
      }
    }
    const regionAnchors = new Map<string, AnchorPoint | null>();
    for (const region of currentRegions.value) {
      regionAnchors.set(
        region.id,
        pickRegionAnchor(fragmentMap.get(region.id) ?? [], viewport, railLeft - 2),
      );
    }

    // A frame has one physical jack. Shared links fan out from that jack,
    // including after a nested block displaces the parent's target.
    const theoryAnchors = new Map<string, AnchorPoint | null>();
    if (showFrames) {
      for (const { regionId, rect, portY } of nextTheoryFrames) {
        for (const pair of pairsByRegion.get(regionId) ?? []) {
          if (pair.status === "stale" || !codeAnchors.has(pair.link.id)) continue;
          theoryAnchors.set(pair.link.id, {
            x: rect.right, y: portY ?? (rect.top + rect.bottom) / 2,
            inline: !rect.clipped && !column ? rect : undefined,
            visible: true, side: null,
          });
        }
      }
    }

    const plan = planConnectors(
      connectorLinks.value.filter(link => !parameters.value.byLink.has(link.id)),
      regionAnchors,
      codeAnchors,
      railLeft,
      railRight,
      theoryAnchors,
    );
    const bands:[number,number][] = [];
    const crossings:[number,number][]=[];
    endpoints.value = plan.paths.map(link => {
      const from = theoryAnchors.get(link.id) ?? regionAnchors.get(link.regionId);
      const to = codeAnchors.get(link.id);
      if (from && to) {
        const span=wireAtMargin(from,to,railLeft,railRight,(railLeft+railRight)/2,(railRight-railLeft)/2+2);
        if (span) crossings.push(span);
      }
      if (from && to && parameters.value.byLink.size) {
        wireBounds.push({left:from.x-4,right:to.x+4,top:Math.min(from.y,to.y)-4,bottom:Math.max(from.y,to.y)+4});
        const band = wireAtMargin(from,to,railLeft,railRight,railLeft-paperBadgeInset,12);
        if (band) bands.push(band);
      }
      return [from?.y ?? 0,to?.y ?? 0];
    });
    paperWireBands.value = bands;
    railBands.value = crossings;
    connectorPaths.value = plan.paths;
    connectorTheoryHints.value = plan.theoryHints;
    connectorCodeHints.value = plan.codeHints;
  } else {
    connectorPaths.value = [];
    paperWireBands.value = [];
    railBands.value = [];
    connectorTheoryHints.value = [];
    connectorCodeHints.value = [];
  }
  const largestFirst = (a: { rect: FrameRect }, b: { rect: FrameRect }) =>
    b.rect.width * b.rect.height - a.rect.width * a.rect.height;
  theoryFrames.value = nextTheoryFrames.sort(largestFirst);
  codeFrames.value = nextCodeFrames.sort(largestFirst);
  pairBadges.value=placeBadges(pane,panesRect,wireBounds);
}

let connectorFrame = 0;
let readingOrderDirty = false;
function scheduleConnectors() {
  if (connectorFrame) {
    return;
  }
  connectorFrame = window.requestAnimationFrame(() => {
    connectorFrame = 0;
    if (readingOrderDirty) {
      readingOrderDirty = false;
      syncReadingOrder();
      alignFirstVisiblePair();
    }
    updateConnectors();
  });
}

const showFirstUseHint = ref(false);
const explicitHelp = ref(false);
function openFirstUseHint() {
  showFirstUseHint.value = true;
}
function dismissFirstUseHint() {
  showFirstUseHint.value = false;
  try {
    window.localStorage.setItem(HINT_STORAGE_KEY, "1");
  } catch {
    // localStorage can be unavailable in a locked-down webview.
  }
}
function toggleFirstUseHint() {
  const currentlyVisible=showFirstUseHint.value && (!props.readingDesk || explicitHelp.value);
  explicitHelp.value=true;
  if (currentlyVisible) {
    showFirstUseHint.value = false;
  } else {
    openFirstUseHint();
  }
}

const workspaceTools = computed<ContextMenuAction[]>(() => {
  const items: ContextMenuAction[] = [
    {
      id: "workspace:frames",
      label: framesEnabled.value ? "隐藏区域框" : "显示区域框",
      select: toggleFrames,
    },
  ];
  if (props.readingDesk) items.push({
    id: "workspace:strokes", label: "连线 · " + strokes[preferences.lines],
    children: (Object.keys(strokes) as (keyof typeof strokes)[]).map(key => ({
      id: "lines:" + key, label: strokes[key], select: () => { preferences.lines = key; },
    })),
  }, {
    id: "workspace:follow", label: preferences.locked ? "滚动 · 已锁定" : "滚动 · " + scrollModes[preferences.scroll],
    children: (Object.keys(scrollModes) as (keyof typeof scrollModes)[]).map(key => ({
      id: "scroll:" + key, label: scrollModes[key], select: () => { preferences.scroll = key; preferences.locked = false; },
    })),
  }, {
    id:"workspace:lock",label:preferences.locked?"解锁滚动跟随":"锁定两侧阅读位置",
    select:()=>{ followGeneration++; preferences.locked=!preferences.locked; },
  });
  if (collapsedSide.value) {
    items.push({
      id: "workspace:restore",
      label: `展开${collapsedSide.value === "left" ? "理论" : "代码"}`,
      select: restorePane,
    });
  } else {
    items.push(
      {
        id: "workspace:collapse-left",
        label: "收起理论",
        select: () => togglePane("left"),
      },
      {
        id: "workspace:collapse-right",
        label: "收起代码",
        select: () => togglePane("right"),
      },
    );
  }
  items.push({
    id: "workspace:hint",
    label: showFirstUseHint.value && (!props.readingDesk || explicitHelp.value) ? "隐藏分栏提示" : "分栏使用提示",
    select: toggleFirstUseHint,
  });
  return items;
});

watch(connectorLinks, scheduleConnectors, { flush: "post" });
watch([activePairId, () => blocks.wire, () => blocks.pendingDetail], scheduleConnectors, { flush: "post" });
watch(()=>blocks.tool,()=>{ inspectedWire.value=undefined; });
watch(railWires, lines => {
  if (inspectedWire.value && !lines.some(l => l.id === inspectedWire.value)) inspectedWire.value = undefined;
});
watch(visibleCheckpoint,scheduleConnectors,{flush:"post"});
watch(
  [
    currentRegions,
    () => workspace.state.theoryPath,
    () => workspace.state.selectedPath,
    () => workspace.state.file?.path,
    workMode.mode,
    collapsedSide,
    hiddenSide,
    ratio,
  ],
  scheduleConnectors,
  { flush: "post" },
);
watch(settledRatio, scheduleConnectors);
watch(hiddenSide, (side, previous) => {
  if (previous === "right" && side !== "right") sourcePane.value?.relayout?.();
}, { flush: "post" });

let resizeObserver: ResizeObserver | null = null;
let theoryObserver: MutationObserver | null = null;

function onRegionSelected(event: Event) {
  const detail = (event as CustomEvent<{ path?: string; regionId?: string | null }>).detail;
  if (!detail || (detail.path && detail.path !== workspace.state.theoryPath)) {
    return;
  }
  if (detail.regionId && chosenLink.value && linksById.value.get(chosenLink.value)?.regionId !== detail.regionId) {
    chosenLink.value = null;
    pairNotice.value = "";
  }
  selectedRegionId.value = detail.regionId ?? null;
  activeCardId.value = selectedRegionId.value ?? followTarget.value?.regionId ?? null;
}

onMounted(() => {
  loadFramesEnabled();
  loadFramePads();
  const saved = window.localStorage.getItem(storage.mode);
  if (saved === "theory" || saved === "code") {
    workMode.set(saved);
  }
  void loadLinks();
  window.addEventListener("heron-links-changed", loadLinks);
  window.addEventListener("heron-focus-region", revealTheoryPane);
  window.addEventListener("heron-region-selected", onRegionSelected);
  window.addEventListener("heron-reading-reset", resetReadingPreferences);
  theoryPane.value?.addEventListener("scroll", onTheoryViewportScroll, {
    capture: true,
    passive: true,
  });
  window.addEventListener("resize", scheduleConnectors);
  if (typeof ResizeObserver !== "undefined") {
    resizeObserver = new ResizeObserver((entries) => {
      const pane = entries.find((entry) => entry.target === panes.value);
      if (pane) {
        availableWidth.value = pane.contentRect.width;
      }
      scheduleConnectors();
    });
    if (panes.value) {
      resizeObserver.observe(panes.value);
      availableWidth.value = panes.value.clientWidth;
    }
    if (theoryPane.value) {
      resizeObserver.observe(theoryPane.value);
    }
    if (codePane.value) {
      resizeObserver.observe(codePane.value);
    }
  }
  if (theoryPane.value && typeof MutationObserver !== "undefined") {
    syncReadingOrder();
    theoryObserver = new MutationObserver(records => {
      // A new bitmap occupies the very same CSS box. Only a scale change
      // moves endpoints, and neither operation reorders the text.
      let geometryChanged = false;
      for (const change of records) {
        // Dragging a note inserts the landing preview in a separate overlay.
        // It cannot move the text or change the order of the paper.
        if (change.target instanceof Element && change.target.closest(".card-pins")) continue;
        if (change.attributeName === "data-scale") {
          geometryChanged = true;
        } else if (change.type !== "childList" || change.addedNodes.length !== 1 ||
                   change.removedNodes.length !== 1 ||
                   !(change.addedNodes[0] instanceof HTMLCanvasElement) ||
                   !(change.removedNodes[0] instanceof HTMLCanvasElement)) {
          readingOrderDirty = true;
          geometryChanged = true;
          break;
        }
      }
      if (!geometryChanged) return;
      if (hoveredMark) refreshTheoryHover();
      scheduleConnectors();
    });
    theoryObserver.observe(theoryPane.value, {
      childList: true,
      subtree: true,
      attributeFilter: ["data-region-id", "data-region-ids", "data-region-tones", "data-text-ready", "data-digest", "data-scale"],
    });
  }
  try {
    if (window.localStorage.getItem(HINT_STORAGE_KEY) !== "1") {
      openFirstUseHint();
    }
  } catch {
    // Keep the hint out of the way when storage is unavailable.
  }
  void nextTick(scheduleConnectors);
});

onBeforeUnmount(() => {
  cancelDrag();
  followGeneration++;
  linksGeneration++;
  window.removeEventListener("heron-links-changed", loadLinks);
  window.removeEventListener("heron-focus-region", revealTheoryPane);
  window.removeEventListener("heron-region-selected", onRegionSelected);
  window.removeEventListener("heron-reading-reset", resetReadingPreferences);
  theoryPane.value?.removeEventListener("scroll", onTheoryViewportScroll, true);
  window.removeEventListener("resize", scheduleConnectors);
  window.clearTimeout(frameSaveTimer);
  resizeObserver?.disconnect();
  resizeObserver = null;
  theoryObserver?.disconnect();
  theoryObserver = null;
  clearTimeout(followTimer);
  window.cancelAnimationFrame(followFrame);
  if (connectorFrame) {
    window.cancelAnimationFrame(connectorFrame);
    connectorFrame = 0;
  }
});
</script>

<template>
  <div
    class="unified-workspace"
    :class="{ 'is-compact-heads': compactHeads, 'has-pair-theory': !!navigator?.inDocument, 'has-constrained-toolbar': constrained, 'has-region-frames': framesEnabled && !!(theoryFrames.length || codeFrames.length) }"
  >
    <header
      class="unified-toolbar"
      :class="{ 'is-constrained': constrained }"
      role="toolbar"
      aria-label="理论/代码分栏"
    >
      <span class="unified-toolbar-label">理论 / 代码</span>
      <span
        v-if="linkSummary"
        class="unified-toolbar-meta"
        :title="linkSummary"
      >{{ linkSummary }}</span>
      <span class="unified-toolbar-spacer" />
      <div
        v-if="constrained"
        ref="paneSwitch"
        class="unified-view-switch"
        role="group"
        aria-label="单栏阅读窗格"
      >
        <button
          type="button"
          :aria-pressed="visiblePane === 'theory'"
          aria-controls="unified-theory-pane"
          aria-label="显示理论文档"
          title="显示理论文档"
          @click="showPane('theory')"
        >理论</button>
        <button
          type="button"
          :aria-pressed="visiblePane === 'code'"
          aria-controls="unified-code-pane"
          aria-label="显示源代码"
          title="显示源代码"
          @click="showPane('code')"
        >代码</button>
      </div>
      <button
        type="button"
        class="unified-tool-button"
        :aria-pressed="framesEnabled"
        :title="framesEnabled ? '隐藏区域框与拖动手柄' : '显示区域框与拖动手柄'"
        @click="toggleFrames"
      >区域框</button>
      <button
        type="button"
        class="unified-tool-button unified-tool-help"
        :aria-pressed="showFirstUseHint"
        aria-label="分栏使用提示"
        title="分栏使用提示"
        @click="toggleFirstUseHint"
      >?</button>
    </header>
    <div class="block-strip">
      <BlockToolbar :tool="blocks.tool" :busy="blocks.busy" :can-undo="!!readerPanel?.canUndo"
        :can-redo="!!readerPanel?.canRedo" @mode="blocks.mode" @history="blockHistory" />
      <div v-if="!instruction" class="desk-actions">
        <button v-if="activePairId" type="button" class="pair-remark" aria-label="给当前关联写备注"
          :disabled="blocks.busy" @click="writeRemark(activePairId ?? '')">备注</button>
        <button type="button" class="sticky-add" title="在论文或代码任意位置贴便利贴"
          @click="readerPanel?.startStickyNote()">便利贴</button>
        <button v-if="canCompare" type="button" class="pair-compare" :disabled="blocks.busy"
          title="并排查看同一原理下的两处实现" aria-label="对照实现" aria-haspopup="dialog"
          @click="comparing=true">对照实现</button>
        <button v-if="reviewTarget" type="button" class="pair-review" :class="{'needs-check': implementation?.label === '待复核'}"
          aria-label="实现状态" :title="[implementation?.label, '查看实现意图、完成程度和复核状态'].filter(Boolean).join(' · ')"
          aria-haspopup="dialog" @click="implementation?.show()">
          <span v-if="implementation?.label">{{ implementation.label }}</span>
          <svg viewBox="0 0 30 16" aria-hidden="true"><path d="M5 11C18 11 12 5 25 5"/><circle cx="3.5" cy="11" r="2"/><circle cx="26.5" cy="5" r="2"/></svg>
        </button>
        <button v-if="followPaused && workMode.mode.value === 'theory'" type="button" class="pair-resume"
          aria-label="已暂停 · 恢复跟随" title="恢复原理滚动带动代码定位" @click="resumeFollowing()">恢复跟随</button>
      </div>
      <div v-if="instruction" class="block-context" :class="{ 'has-error': blocks.error, 'is-snapped': !!blocks.preview?.target }">
        <span role="status" :title="instruction">{{ instruction }}</span>
        <button v-if="blocks.selected && blocks.tool === 'draw' && !blocks.parameter && !blocks.wire && !blocks.staged.length"
          type="button" class="begin-pair" :class="{ 'is-primary': !pickedGlyph }" :disabled="blocks.busy" title="先选起点，预览两块后再连线" @click="blocks.startPair">开始关联</button>
        <button v-if="pickedRegion && !blocks.wire" type="button" :disabled="blocks.busy" class="pair-parameter" :class="{ 'is-primary': pickedGlyph }"
          title="点选一个代码变量，同号标记两端，无需拖线" @click="startParameter">配对变量</button>
        <BlockInspector v-if="blocks.selected && blocks.tool === 'draw' && !blocks.parameter && !blocks.wire && !blocks.staged.length" :face="blocks.selected"
          :busy="blocks.busy" @rename="blocks.changeTitle" @color="blocks.color" />
        <button v-if="pickedRegion?.theory.path.toLowerCase().endsWith('.pdf') && !blocks.wire" type="button" :disabled="blocks.busy"
          title="放大原文，框选子表达式或单个符号，切换父子块" @click="beginRefinement()">细分</button>
        <button v-if="pickedRegion && !blocks.wire && readingDesk" type="button" :disabled="blocks.busy"
          title="为此处的符号添加释义和对应变量" @click="emit('defineSymbol',pickedRegion.id)">释义</button>
        <button v-if="pickedRegion && !blocks.wire" type="button" :disabled="blocks.busy" @click="writeBlockCard">
          {{ pickedRegion.summary.trim() ? '编辑卡片' : '贴卡片' }}
        </button>
        <button v-if="blocks.pending" type="button" :aria-pressed="blocks.pinned"
          :title="blocks.pinned ? '解除固定，下次连线后清空起点' : '保持第一块，连续选多个对应块'"
          @click="blocks.pinned=!blocks.pinned">{{ blocks.pinned ? '取消固定' : '固定起点' }}</button>
        <template v-if="blocks.staged.length && !blocks.guided">
          <button type="button" :disabled="blocks.busy" @click="blocks.cancelSelection">清空选择</button>
          <button type="button" :disabled="blocks.busy || !blocks.group.paper.length || !blocks.group.source.length"
            @click="blocks.review=true">预览配对</button>
        </template>
        <template v-if="blocks.wire && !blocks.moving">
          <button type="button" :disabled="blocks.busy" class="wire-remark" @click="writeRemark(blocks.wire)">写备注</button>
          <button v-if="canCompare" type="button" :disabled="blocks.busy" @click="comparing=true">对照实现</button>
          <button v-if="reviewTarget" type="button" :disabled="blocks.busy" aria-label="实现状态"
            @click="implementation?.show()">{{ implementation?.label || '实现状态' }}</button>
          <button v-if="linksById.get(blocks.wire)?.role === 'implements' && linksById.get(blocks.wire)?.review === 'confirmed'"
            type="button" :disabled="blocks.busy" @click="blocks.beginMove">改接</button>
          <button type="button" :disabled="blocks.busy" @click="requestDisconnect(blocks.wire)">{{ selectedParameter ? '解除配对' : '断开连线' }}</button>
        </template>
        <button v-if="removable" type="button" :disabled="blocks.busy" @click="blocks.remove">移除块</button>
        <button v-if="blocks.tool !== 'read' || blocks.wire" type="button" title="返回阅读 · Esc" @click="blocks.mode('read')">{{ blocks.parameter ? '取消配对' : blocks.moving ? '取消改接' : blocks.guided ? '取消关联' : '完成' }}</button>
      </div>
      <dialog v-if="detach" ref="detachDialog" class="detach-dialog" aria-labelledby="detach-title" role="dialog"
        @cancel.prevent="detach=undefined" @keydown.stop>
        <h2 id="detach-title">断开这条关联？</h2>
        <p>{{detach.caption}}</p>
        <blockquote v-if="detach.note">{{detach.note}}</blockquote>
        <p>两端的块都会保留。关联备注和证据将保留到原文块上，断开后可以撤销。</p>
        <div>
          <button type="button" autofocus @click="detach=undefined">取消</button>
          <button type="button" class="confirm" @click="keepAndDetach">断开并保留</button>
        </div>
      </dialog>
      <BlockDetail v-if="refining && pickedRegion?.id===refining.original.id && linksView && theoryPane"
        :parameter="refining.parameter" :pane="theoryPane" :render="readerPanel?.renderDetail" :original="refining.original" :regions="refining.regions"
        :hash="linksView.hash" @close="refining=null" @select="pickRelative" @add="saveDetail" />
      <BlockPairPreview v-if="blocks.review && blocks.guided" :group="blocks.group" :busy="blocks.busy"
        :source-folders="workspace.state.sourceFolders" :render="readerPanel?.renderDetail"
        :parent-label="regionsById.get(blocks.group.paper[0]?.parentId ?? '')?.label"
        :error="blocks.error ? blocks.message : ''" @close="blocks.mode('read')" @reselect="blocks.reselect" @confirm="blocks.confirmGroup"/>
      <BlockPairing v-else-if="blocks.review" :group="blocks.group" :busy="blocks.busy"
        :source-folders="workspace.state.sourceFolders"
        :error="blocks.error ? blocks.message : ''" @close="blocks.reselect" @confirm="blocks.confirmGroup"/>
      <WireReview v-if="reviewTarget && workspace.state.project"
        ref="implementation" :key="JSON.stringify([workspace.state.project.root,reviewTarget.link.id])"
        :target="reviewTarget" :root="workspace.state.project.root"
        :dirty="sourcePane?.draftText?.(reviewTarget.link.code.path) !== undefined"
        :content="workspace.state.file?.path === reviewTarget.link.code.path ? workspace.state.file.content : undefined"
        :read="savedSource" @rewire="replaceReviewedLink"/>
      <ImplementationCompare v-if="comparing && reviewTarget && linksView" :region="reviewTarget.region"
        :links="linksView.file.links" :current="reviewTarget.link.id" :dirty="hasSourceDraft"
        @close="comparing=false" @jump="chooseImplementation" />
      <PairNavigator
        v-show="!instruction"
        v-if="readingPairs.length"
        :document-path="workspace.state.theoryPath"
        ref="navigator"
        :key="workspace.state.project?.root"
        :pairs="readingPairs"
        :source-folders="workspace.state.sourceFolders"
        :unresolved-id="unresolvedChoice" @inspect-file="inspectUnlocated"
        :active-id="activePairId"
        :unlinked-card="unlinkedCard"
        :notice="pairNotice"
        @locate="locateFromControl"
      />
    </div>
    <div v-if="showFirstUseHint && (!readingDesk || explicitHelp)" class="unified-hint" role="status">
      <span>拖动中间分隔条调栏宽，拖方柄改大小，拖圆点连两块。停在原文块上，点「绑定参数」配对变量，点「原文笔记」或「关联备注」直接写。</span>
      <button
        type="button"
        aria-label="关闭分栏使用提示"
        title="关闭分栏使用提示"
        @click="dismissFirstUseHint"
      >×</button>
    </div>
    <div
      ref="panes"
      class="unified-panes"
      :class="{ 'is-dragging': dragRatio !== null, 'is-drawing': blocks.tool === 'draw', 'is-wiring': blocks.tool === 'wire', 'is-pairing': !!blocks.parameter }"
      :style="style"
      @pointerdown.capture="framePointerDown"
      @pointermove.capture="framePointerMove"
      @pointerup.capture="blocks.up"
      @pointerleave="blocks.clearWord();quickActions?.leave()"
      @wheel.capture.passive="quickActions?.scroll($event)"
      @pointercancel="blocks.cancel"
      @lostpointercapture="blocks.cancel"
    >
      <div id="heron-sticky-layer" class="sticky-layer-root"></div>
      <div v-if="splitGuide" class="split-guide" :style="splitGuide" aria-hidden="true">
        <span>{{ splitCollapse || ('原文 ' + splitPercent + '% · 代码 ' + (100 - splitPercent) + '%') }}</span>
      </div>
      <section
        id="unified-theory-pane"
        v-show="hiddenSide !== 'left'"
        ref="theoryPane"
        class="unified-pane"
        :class="{ 'is-active-pane': activePane === 'theory' }"
        aria-label="理论文档"
        @pointerdown.capture="releaseChoiceScroll(); activatePane('theory')"
        @wheel.capture.passive="releaseChoiceScroll(); activatePane('theory')"
        @keydown.capture="releaseChoiceScroll"
        @scrollend.capture="releaseChoiceScroll"
        @focusin.capture="activatePane('theory')"
        @pointerover="onTheoryPointerMove"
        @pointermove="onTheoryPointerMove"
        @pointerleave="onTheoryPointerLeave"
        @click="onTheoryClick"
      >
        <TheoryPanel ref="readerPanel"
          :compact-feedback="readingDesk" :frames-enabled="framesEnabled"
          :frames-available="!constrained"
          :workspace-tools="workspaceTools"
          @toggle-frames="toggleFrames"
        />
      </section>
      <div v-if="!constrained && collapsedSide" class="unified-collapsed">
        <button
          ref="restoreButton"
          type="button"
          :aria-label="`展开${collapsedSide === 'left' ? '理论' : '代码'}窗格`"
          :title="`展开${collapsedSide === 'left' ? '理论' : '代码'}窗格`"
          :aria-controls="collapsedSide === 'left' ? 'unified-theory-pane' : 'unified-code-pane'"
          @click="restorePane"
        >
          <svg aria-hidden="true" width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.5">
            <path :d="collapsedSide === 'left' ? 'M4 2L8 6L4 10' : 'M8 2L4 6L8 10'" />
          </svg>
          <span class="unified-collapsed-label">{{
            collapsedSide === "left" ? "理论" : "代码"
          }}</span>
        </button>
      </div>
      <div v-else-if="!constrained" class="unified-rail">
        <div
          ref="divider"
          class="unified-divider"
          role="separator"
          aria-orientation="vertical"
          aria-label="理论文档窗格宽度"
          aria-controls="unified-theory-pane unified-code-pane"
          aria-valuemin="10"
          aria-valuemax="90"
          :aria-valuenow="splitPercent"
          :aria-valuetext="splitValueText"
          tabindex="0"
          @pointerdown="onDividerPointerDown"
          @pointermove="onDrag"
          @pointerup="endDrag"
          @lostpointercapture="cancelSplitPointer"
          @pointercancel="cancelSplitPointer"
          @keydown.left.prevent="nudge(-1)"
          @keydown.right.prevent="nudge(1)"
          @keydown.home.prevent="collapsePane('left')"
          @keydown.end.prevent="collapsePane('right')"
          @keydown.enter.prevent="collapsePane('left')"
          @dblclick.prevent="resetRatio"
        />
        <!-- The SVG viewport clips the hit area to the 24px gap between text surfaces. -->
          <svg v-if="!reference && railWires.length" class="rail-wires" width="100%" height="100%" aria-label="分栏连线" role="group">
            <g :transform="'translate(' + -railOrigin + ' 0)'">
              <path v-for="line in railWires" :key="line.id" class="rail-wire" :d="line.d"
                role="button" tabindex="0" :data-link-id="line.id" :aria-pressed="blocks.wire === line.id"
                :aria-label="'选择连线 · ' + describeWire(line.id)"
                @pointerenter="inspectCurve($event,line.id)" @pointermove="inspectCurve($event,line.id)" @pointerleave="inspectedWire=undefined"
                @focus="inspectedWire=line.id" @blur="inspectedWire=undefined"
                @pointerdown.stop="startDrag($event, line.id)"
                @keydown.enter.prevent="selectRailWire(line.id)" @keydown.space.prevent="selectRailWire(line.id)"
                @click.stop="!$event.detail && selectRailWire(line.id)">
                <title>{{ describeWire(inspectedWire ?? line.id) }} · 单击选择，横拖调整栏宽</title>
              </path>
            </g>
          </svg>
          <div v-if="aboveHints.length || otherFileHint" class="unified-edge-stack is-top">
          <button
            v-for="(hint,index) in aboveHints"
            :style="{marginTop:railSpacing.top[index]+'px'}"
            :key="hint.id"
            type="button"
            class="unified-edge-hint"
            :class="{ 'has-count': hint.count > 1 }"
            :aria-label="hint.title"
            :title="hint.title"
            @click="focusEdgeHint($event, hint)"
          >
            <svg aria-hidden="true" width="10" height="10" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.5">
              <path d="M2 8L6 4L10 8" />
            </svg>
            <span
              class="unified-edge-dot"
              :class="{ 'is-mixed': hint.tones.length > 1 }"
              :style="hint.tones.length === 1 ? { background: `var(--region-${hint.tones[0]})` } : undefined"
            />
            <span v-if="hint.count > 1" class="unified-edge-count">{{ hint.count > 99 ? '99+' : hint.count }}</span>
          </button>
          <button
            v-if="otherFileHint"
            :style="{marginTop:railSpacing.top[aboveHints.length]+'px'}"
            type="button"
            class="unified-edge-hint is-file"
            :class="{ 'has-count': otherFileHint.count > 1 }"
            :aria-label="otherFileHint.title"
            :title="otherFileHint.title"
            @click="focusEdgeHint($event, otherFileHint)"
          >
            <svg aria-hidden="true" width="10" height="10" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.4">
              <path d="M3 1.5h4l2 2v7H3z" />
              <path d="M7 1.5v2h2" />
            </svg>
            <span
              class="unified-edge-dot"
              :class="{ 'is-mixed': otherFileHint.tones.length > 1 }"
              :style="otherFileHint.tones.length === 1 ? { background: `var(--region-${otherFileHint.tones[0]})` } : undefined"
            />
            <span v-if="otherFileHint.count > 1" class="unified-edge-count">{{ otherFileHint.count > 99 ? '99+' : otherFileHint.count }}</span>
          </button>
        </div>
        <div v-if="belowHints.length" class="unified-edge-stack is-bottom">
          <button
            v-for="(hint,index) in belowHints"
            :style="{marginBottom:railSpacing.bottom[index]+'px'}"
            :key="hint.id"
            type="button"
            class="unified-edge-hint"
            :class="{ 'has-count': hint.count > 1 }"
            :aria-label="hint.title"
            :title="hint.title"
            @click="focusEdgeHint($event, hint)"
          >
            <svg aria-hidden="true" width="10" height="10" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.5">
              <path d="M2 4L6 8L10 4" />
            </svg>
            <span
              class="unified-edge-dot"
              :class="{ 'is-mixed': hint.tones.length > 1 }"
              :style="hint.tones.length === 1 ? { background: `var(--region-${hint.tones[0]})` } : undefined"
            />
            <span v-if="hint.count > 1" class="unified-edge-count">{{ hint.count > 99 ? '99+' : hint.count }}</span>
          </button>
        </div>
      </div>
      <section
        id="unified-code-pane"
        v-show="hiddenSide !== 'right'"
        ref="codePane"
        class="unified-pane"
        :class="{ 'is-active-pane': activePane === 'code' }"
        aria-label="源代码"
        @pointerdown.capture="activatePane('code')"
        @focusin.capture="activatePane('code')"
        @wheel.passive="activatePane('code'); pauseFollowing()"
        @pointerdown="pauseFollowing"
        @pointermove="onCodePointerMove"
        @pointerleave="onCodePointerLeave"
      >
        <PaperAdaptation v-if="reference" :key="reference.current.id" :prior="reference"
          :has-draft="hasSourceDraft" @close="hidePrior" @open="openAdaptedFile" @notice="pairNotice=$event" />
        <SourcePanel
          v-show="!reference"
          ref="sourcePane"
          embedded
          :reveal-target="looseTarget ?? followTarget"
          @editor-ready="scheduleConnectors"
          @scroll="codeScrolled"
        />
      </section>
      <CandidatePeek v-if="readingDesk" :region="activeCardId" :paper="workspace.state.theoryPath"
        :source="workspace.state.selectedPath" :view="linksView" :pane="codePane" :dirty="hasSourceDraft"
        :frame="shownTheoryFrames.find(f=>f.regionId===activeCardId)?.rect"
        :paused="!!props.previewPaused||!!reference||constrained||hiddenSide!==null||blocks.tool!=='read'"
        @review="emit('agentReview')" />
      <div
        v-if="framesEnabled && (shownTheoryFrames.length || shownCodeFrames.length)"
        class="unified-frames"
        :class="{ 'is-dense': dense, 'has-return': !!checkpointFrame, 'has-current-code': shownCodeFrames.some(frame => focusedLink === frame.linkId) }"
        @pointerleave="onFrameOverlayLeave"
      >
        <div
          v-if="checkpointFrame" class="return-outline" :data-checkpoint="checkpointFrame.link"
          :data-lines="checkpointFrame.start+'-'+checkpointFrame.end"
          :style="frameStyle({rect:checkpointFrame.rect,tone:0})" aria-hidden="true"
        />
        <div
          v-for="frame in shownTheoryFrames"
          :key="frame.key"
          class="region-frame is-theory"
          :class="{
            'is-active': isTheoryFrameActive(frame),
            'is-wire-end': inspectedRegion === frame.regionId,
            'is-cued': parameterCue.highlights(markFor(frame),'theory'),
            'is-glyph': isGlyphBox(frame.rect),
            'is-matched': !!activeParameter && markFor(frame)?.number === activeParameter.number,
            'has-grips': hasGrips(frame),
            'is-resizing': blocks.resizing?.side === 'theory' && blocks.resizing.id === frame.regionId,
            'is-picked': blocks.highlight({ side: 'theory', id: frame.regionId }),
            'is-current': focusedRegion === frame.regionId,
            'is-target': !blocks.refusedDrop && blocks.preview?.target?.side === 'theory' && blocks.preview.target.id === frame.regionId,
            'is-adjusting': hoveredRegionIds.has(frame.regionId) || resizingKey === frame.key,
            'is-dashed': frame.dashed,
            'is-clipped': frame.rect.clipped,
          }"
          :style="frameStyle(frame)"
          :data-parameter="markFor(frame)?.number"
          :data-frame-kind="'theory'"
          :data-connection-count="connectionIds.get(frame.regionId)?.length ?? 0"
          :data-region-id="frame.regionId"
        >
          <span v-for="edge in edgeHandles(frame)" :key="edge" class="selection-edge"
            :data-resize-edge="edge" aria-hidden="true" title="拖动这条边，调整原文范围" />
          <button
            type="button"
            v-if="!markFor(frame) || blocks.tool === 'wire' || connectorPaths.some(line => line.regionId === frame.regionId)"
            class="region-frame-tab"
            :aria-label="`查看对应代码：${frame.label}`"
            :data-links="connectionIds.get(frame.regionId)?.length ?? 0"
            :title="isGlyphBox(frame.rect) ? '选中后可配对变量，或拖到代码块' : termDescriptions.has(frame.regionId) ? undefined : `从圆点拖到代码块连线 · ${frame.label}。点击定位，方向键调整，Home 恢复`"
            :aria-description="termDescriptions.get(frame.regionId)?.join('\n')"
            @pointerenter="previewPort($event, frame.regionId)" @pointerleave="hideTerms"
            @focus="focusPort($event, frame.regionId)" @blur="blurPort"
            aria-keyshortcuts="Shift+F10" @keydown.shift.f10.prevent.stop="quickActions?.focus(frame.regionId,$event)"
            @contextmenu.prevent.stop="quickActions?.focus(frame.regionId)"
            @click="keyboardFace($event, 'theory', frame.regionId)"
            @keydown="adjustFrame($event, 'region', frame.regionId)"
          />
          <button
            v-for="corner in FRAME_CORNERS"
            :key="corner"
            type="button"
            class="region-frame-handle"
            tabindex="-1"
            :class="`is-${corner}`"
            :aria-label="`调整区域框大小：${frame.label}`"
            :title="workspace.state.theoryPath?.toLowerCase().endsWith('.pdf') ? '拖动调整原文范围 · 可撤销' : '拖边调整原文，拖角调整留白'"
            @pointerdown="startFrameResize($event, 'region', frame.regionId, corner)"
            @pointermove="moveFrameResize"
            @pointerup="endFrameResize"
            @pointercancel="endFrameResize"
            @lostpointercapture="endFrameResize"
            @dblclick.prevent="resetFramePadding('region', frame.regionId)"
            @keydown="adjustFrame($event, 'region', frame.regionId)"
          />
        </div>
        <div
          v-for="frame in shownCodeFrames"
          :key="frame.key"
          class="region-frame is-code"
          :class="{
            'is-active': isCodeFrameActive(frame),
            'is-wire-end': !!inspectedWire && connectionIds.get(frame.linkId)?.includes(inspectedWire),
            'is-cued': parameterCue.highlights(markFor(frame),'code'),
            'is-glyph': isGlyphBox(frame.rect),
            'is-matched': !!activeParameter && markFor(frame)?.number === activeParameter.number,
            'has-grips': hasGrips(frame),
            'is-resizing': blocks.resizing?.side === 'code' && blocks.resizing.id === frame.linkId,
            'is-picked': blocks.highlight({ side: 'code', id: frame.linkId }),
            'is-loose': frame.loose,
            'is-current': focusedLink === frame.linkId,
            'is-target': !blocks.refusedDrop && blocks.preview?.target?.side === 'code' && blocks.preview.target.id === frame.linkId,
            'is-adjusting': hoveredLinkIds.has(frame.linkId) || resizingKey === frame.key,
            'is-dashed': frame.dashed,
            'is-clipped': frame.rect.clipped,
          }"
          :style="frameStyle(frame)"
          :data-parameter="markFor(frame)?.number"
          :data-precise="frame.precise || undefined" :data-cropped="frame.cropped || undefined"
          :data-frame-kind="'code'"
          :data-connection-count="connectionIds.get(frame.linkId)?.length ?? 0"
          :data-region-id="frame.regionId"
          :data-link-id="frame.linkId"
        >
          <span v-for="edge in edgeHandles(frame)" :key="edge" class="selection-edge"
            :data-resize-edge="edge" aria-hidden="true" title="拖动这条边，调整代码范围" />
          <button
            type="button"
            v-if="!markFor(frame) || blocks.tool === 'wire'"
            class="region-frame-tab is-code"
            :aria-label="`返回原理：${regionLabel(frame.regionId)} · ${frame.label} ${frame.range}`"
            :data-links="connectionIds.get(frame.linkId)?.length ?? 0"
            :title="isGlyphBox(frame.rect) ? '拖到原文符号即可配对' : termDescriptions.has(frame.regionId) ? undefined : `从圆点拖到论文块连线 · ${frame.range}。点击定位，方向键调整，Home 恢复`"
            :aria-description="termDescriptions.get(frame.regionId)?.join('\n')"
            @pointerenter="previewPort($event, frame.regionId, frame.linkId)" @pointerleave="hideTerms"
            @focus="focusPort($event, frame.regionId)" @blur="blurPort"
            aria-keyshortcuts="Shift+F10" @keydown.shift.f10.prevent.stop="quickActions?.focus(frame.linkId,$event)"
            @contextmenu.prevent.stop="quickActions?.focus(frame.linkId)"
            @click="keyboardFace($event, 'code', frame.linkId)"
            @keydown="adjustFrame($event, 'link', frame.linkId)"
          />
          <button
            v-for="corner in FRAME_CORNERS"
            :key="corner"
            type="button"
            class="region-frame-handle"
            tabindex="-1"
            :class="`is-${corner}`"
            :aria-label="`调整代码框大小：${frame.label}`"
            :title="frame.precise ? '左右拖动调整列范围' : '拖动角点调整行列范围 · 可撤销'"
            @pointerdown="startFrameResize($event, 'link', frame.linkId, corner)"
            @pointermove="moveFrameResize"
            @pointerup="endFrameResize"
            @pointercancel="endFrameResize"
            @lostpointercapture="endFrameResize"
            @dblclick.prevent="resetFramePadding('link', frame.linkId)"
            @keydown="adjustFrame($event, 'link', frame.linkId)"
          />
        </div>
        <BlockActions v-if="readingDesk" ref="quickActions" v-bind="toolSpace" :faces="faces" :selected="blocks.selected"
          :disabled="!!(readerPanel?.editingNote || blocks.interacting || blocks.busy || blocks.parameter || blocks.pending || blocks.moving ||
            blocks.review || blocks.staged.length || refining || detach || reference || dragRatio!==null || resizingKey)"
          :ids="connectionIds" :pairs="pairsByLink" :pdf="!!workspace.state.theoryPath?.toLowerCase().endsWith('.pdf')"
          @move="blocks.startMove" @command="blockCommand" @locate="jumpFromBlock"
          :active-link="focusedLink" @disconnect="requestDisconnect" @remark="writeRemark" />
        <div v-if="blocks.pendingDetail && pendingSymbol" class="pending-symbol"
          :style="frameStyle({rect:pendingSymbol,tone:blocks.selected?.tone ?? 0})" aria-hidden="true" />
        <button v-for="{mark,side,x,y,near} in pairBadges" :data-near="near" :key="side+mark.id" class="parameter-badge" type="button"
          :class="{ 'is-matched': activeParameter?.number === mark.number, 'is-cued':parameterCue.highlights(mark,side) }" :data-side="side"
          :style="{left:x+'px',top:y+'px',translate:side==='theory'?childOffset(mark.regionId):undefined,'--block-tone':'var(--region-'+mark.tone+')'}"
          :data-link-id="mark.id" :aria-label="'变量配对 ' + pairCaption(mark)" :title="pairCaption(mark)"
          :aria-pressed="blocks.wire === mark.id"
          @pointerenter="hotParameter=mark.id;parameterCue.hover($event,mark.id,side==='theory'?'code':'theory')"
          @pointerleave="hotParameter=undefined;parameterCue.leave()"
          @focus="hotParameter=mark.id" @blur="hotParameter=undefined"
          @click.stop="activateParameter(mark,side,$event)"
        ><span class="parameter-chip">{{ mark.number }}</span></button>
      </div>
      <svg
        v-if="!reference && !hiddenSide && (preferences.lines !== 'hidden' || blocks.tool === 'wire' || blocks.wire)"
        class="unified-connectors"
        :class="{ 'is-dense': dense && blocks.tool !== 'wire', 'has-selection': !!blocks.wire, 'has-return': !!checkpointFrame, 'has-current-path': !!checkpointFrame || shownPaths.some(line => focusedLink === line.id), 'has-inspected-path': shownPaths.some(line => inspectedWire === line.id) }"
        aria-hidden="true"
        focusable="false"
        width="100%"
        height="100%"
      >
        <path
          v-if="checkpointFrame" :d="checkpointFrame.d" class="return-path is-current"
          :data-checkpoint="checkpointFrame.link"
        />
        <path
          v-for="line in shownPaths"
          :key="line.id"
          :d="line.d"
          :stroke="`var(--region-${line.tone})`"
          :data-link-id="line.id"
          :class="{ 'is-redirecting': blocks.redirecting === line.id, 'is-active': isLineActive(line), 'is-current': focusedLink === line.id, 'is-inspected': inspectedWire === line.id, 'is-draft': linksById.get(line.id)?.review === 'draft' }"
        />
      </svg>
      <WireTrace v-if="!reference && !hiddenSide && preferences.lines !== 'hidden' && !checkpointFrame" ref="wireTrace" :lines="connectorPaths" :active="focusedLink" />
      <svg v-if="blocks.tool === 'wire' && !blocks.moving && !hiddenSide" class="wire-targets" width="100%" height="100%" aria-label="选择连线">
        <path v-for="line in connectorPaths" :key="line.id" :d="line.d"
          :data-link-id="line.id" class="wire-hit" tabindex="0" role="button"
          @pointerenter="inspectCurve($event,line.id)" @pointermove="inspectCurve($event,line.id)" @pointerleave="inspectedWire=undefined"
          @focus="inspectedWire=line.id" @blur="inspectedWire=undefined"
          :aria-label="'选择连线 · ' + linkLabel(line.id)"
          @click.stop="!$event.detail && blocks.selectWire(line.id)" @keydown.enter.prevent="blocks.selectWire(line.id)"
          @keydown.space.prevent="blocks.selectWire(line.id)" />
      </svg>
      <BlockGesture v-if="blocks.draftBox || blocks.preview" :box="blocks.draftBox" :wire="blocks.preview" :hint="dropHint" :refused="!!blocks.refusedDrop" :source-origin="sourceOrigin" />
    </div>
    <Teleport to="body">
      <div
        v-if="hintPicker"
        ref="hintPickerEl"
        class="unified-hint-picker"
        :style="hintPickerStyle"
        role="group"
        :aria-label="hintPicker.title"
        @keydown.esc.stop.prevent="closeHintPicker(true)"
      >
        <p class="unified-hint-picker-title">{{ hintPicker.title }}</p>
        <button
          v-for="item in hintPicker.items"
          :key="item.id"
          type="button"
          class="unified-hint-target"
          @click="focusHintTarget(item)"
        >
          <span class="unified-hint-target-label">{{ item.label }}</span>
          <span class="unified-hint-target-meta">{{ item.meta }}</span>
        </button>
      </div>
    </Teleport>
  </div>
  <Teleport to="body">
    <aside v-if="termPreview && termDescriptions.has(termPreview.id)" role="tooltip" class="block-definitions" :class="{ 'is-above': termPreview.above }"
      :style="{left:termPreview.left+'px',top:termPreview.top+'px',width:termPreview.width+'px',maxHeight:termPreview.maxHeight+'px'}">
      <div v-for="(entry, index) in termDescriptions.get(termPreview.id)" :key="index">{{ entry }}</div>
    </aside>
  </Teleport>
</template>

<style scoped>
.block-definitions {
  position: fixed;
  pointer-events: none;
  z-index: 80;
  padding: var(--space-3) var(--space-4);
  box-sizing: border-box;
  overflow: hidden;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  background: var(--surface);
  color: var(--ink);
  box-shadow: var(--shadow-popover);
  border-radius: var(--radius-control);
  border: 1px solid var(--line);
  font-size: var(--type-ui);
  line-height: 1.6;
}
.block-definitions.is-above { transform: translateY(-100%); }
.block-definitions div + div { margin-top: var(--space-2); }
.block-definitions div::first-line { color: var(--accent-strong); font-weight: 600; }
.unified-workspace {
  height: 100%;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.unified-toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
  padding: 5px 12px;
  min-height: 36px;
  border-bottom: 1px solid var(--line);
  background: var(--app-bg);
  flex: 0 0 auto;
}

.unified-toolbar-label {
  margin-right: 2px;
  color: var(--ink);
  font-size: var(--type-meta);
  font-weight: 600;
  letter-spacing: 0.02em;
}

.unified-toolbar-meta {
  min-width: 0;
  max-width: 260px;
  overflow: hidden;
  color: var(--muted);
  font-size: var(--type-meta);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.unified-toolbar-spacer {
  flex: 1;
}

.unified-tool-button {
  height: 24px;
  padding: 0 9px;
  border: 1px solid transparent;
  border-radius: var(--radius-control);
  background: transparent;
  color: var(--muted);
  font-size: var(--type-meta);
  cursor: pointer;
  transition: background-color var(--motion-hover, 160ms) var(--ease-out, ease), color var(--motion-hover, 160ms) var(--ease-out, ease);
}

.unified-tool-button:hover,
.unified-tool-button:focus-visible {
  background: var(--shell-strong);
  color: var(--ink);
}

.detach-dialog {
  padding:20px; border:1px solid var(--line); border-radius:var(--radius-sheet); color:var(--ink);
  background:var(--surface); width:min(370px,80vw); font-size:var(--type-ui);
  line-height:1.55; box-shadow:0 10px 50px #132a4f29;overflow-wrap:anywhere;
}
.detach-dialog::backdrop {background:rgb(24 39 62 / 16%);}
.detach-dialog h2 {margin:0;font-size:var(--type-section);}
.detach-dialog blockquote {margin:10px 0;max-height:26vh;overflow:auto;background:var(--accent-soft);padding:8px;border-radius:var(--radius-control);white-space:pre-wrap;}
.detach-dialog div {display:flex;gap:8px;justify-content:flex-end;}
.detach-dialog button {background:transparent;color:var(--ink);border:1px solid var(--line);padding:6px 12px;font:inherit;border-radius:var(--radius-control);cursor:pointer;}
.detach-dialog .confirm {background:var(--accent-strong);color:white;}
.block-strip {
  display: flex;
  align-items: center;
  flex: 0 0 var(--bar-pair);
  min-width: 0;
  background: var(--pair-panel);
  box-shadow: inset 0 -1px var(--pair-rule);
}

.desk-actions {
  display: flex;
  align-items: center;
  gap: 2px;
  flex: none;
  padding-inline: 4px;
}
.desk-actions button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 4px;
  height: var(--control-dense);
  min-width: var(--control-dense);
  padding: 0 7px;
  border: 0;
  border-radius: var(--radius-control);
  background: transparent;
  color: var(--pair-muted);
  font: inherit;
  font-size: var(--type-meta);
  white-space: nowrap;
  cursor: pointer;
}
.desk-actions button:hover:enabled { background: var(--accent-soft); color: var(--accent); }
.desk-actions button:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
.desk-actions button:disabled { opacity: .4; cursor: default; }
.desk-actions .pair-review { color: var(--pair-action); padding-inline: 0; }
.desk-actions .pair-review span { padding-inline: 4px; border-bottom: 1px dotted currentColor; }
.desk-actions .pair-review.needs-check { color: var(--danger); }
.desk-actions .pair-review svg { width: 22px; height: 12px; fill: none; stroke: currentColor; stroke-width: 1.5; }
.desk-actions .pair-review span + svg { display: none; }
.desk-actions .pair-resume { color: var(--pair-action); }

.block-context {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  min-width: 0;
  flex: 1;
  padding-inline: var(--space-2) var(--space-3);
  color: var(--pair-muted);
  font-size: var(--type-ui);
}
.block-context span { flex: 1; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
.block-context.has-error { color: var(--danger); }
.block-context button {
  border: 1px solid var(--pair-rule);
  border-radius: 6px;
  background: var(--surface);
  color: var(--pair-ink);
  padding-inline: var(--space-2);
  min-height: var(--control-dense);
  font-size: var(--type-ui);
  cursor: pointer;
}
.block-context button.is-primary { color:var(--pair-action); border-color:var(--line-strong); background:var(--accent-soft); }
.block-context button:disabled { cursor: default; opacity: .48; }
.block-context button:not(:disabled):hover { color: var(--pair-action); background: var(--accent-soft); }
.unified-panes:is(.is-drawing,.is-wiring) :deep(:is(.doc-markdown, .pdf-page, .monaco-editor, .monaco-editor *)) {
  cursor: crosshair !important;
  user-select: none;
  touch-action: none;
}
.wire-targets {
  position: absolute;
  pointer-events: none;
  inset: 0;
  z-index: 5;
}
.block-context.is-snapped {color:var(--accent-strong); font-weight:500;}
.wire-hit { fill: none; stroke: transparent; stroke-width: 12; pointer-events: stroke; cursor: grab; touch-action:none; }
.wire-hit:focus-visible { stroke: var(--pair-highlight); opacity: .16; outline: none; }

.unified-tool-button[aria-pressed="true"] {
  background: var(--accent-soft);
  color: var(--accent);
}

.unified-tool-help {
  width: 24px;
  padding: 0;
  color: var(--faint);
  font-weight: 600;
}

.unified-view-switch {
  display: inline-flex;
  height: 24px;
  overflow: hidden;
  padding: 2px;
  border: 1px solid transparent;
  border-radius: 7px;
  background: var(--shell-strong);
}

.unified-view-switch button {
  min-width: 44px;
  padding: 0 9px;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--muted);
  font-size: var(--type-meta);
  cursor: pointer;
}

.unified-view-switch button + button {
  border-left: 0;
}

.unified-view-switch button:hover,
.unified-view-switch button:focus-visible {
  color: var(--ink);
}

.unified-view-switch button[aria-pressed="true"] {
  background: var(--canvas);
  color: var(--accent);
  font-weight: 600;
  box-shadow: 0 1px 2px rgb(24 28 32 / 8%);
}

.unified-hint {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 5px 8px 5px 10px;
  border-bottom: 1px solid var(--line);
  background: var(--accent-soft);
  color: var(--body);
  font-size: var(--type-meta);
  line-height: 1.45;
  flex: 0 0 auto;
}

.unified-hint span {
  flex: 1;
  min-width: 0;
}

.unified-hint button {
  flex: 0 0 auto;
  width: 20px;
  height: 20px;
  padding: 0;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--muted);
  font-size: var(--type-prose);
  line-height: 1;
  cursor: pointer;
}

.unified-hint button:hover,
.unified-hint button:focus-visible {
  background: var(--canvas);
  color: var(--accent);
}

.unified-panes {
  position: relative;
  flex: 1;
  min-height: 0;
  display: grid;
  overflow: hidden;
}

.sticky-layer-root {
  position: absolute;
  inset: 0;
  z-index: 30;
  pointer-events: none;
}
.unified-panes.is-placing-sticky { cursor: crosshair; }
.unified-panes.is-placing-sticky :deep(*) { cursor: crosshair !important; }
.unified-panes.is-placing-sticky::after {
  content: "点击论文或代码任意位置贴便利贴 · Esc 取消";
  position: absolute;
  left: 50%;
  bottom: 18px;
  transform: translateX(-50%);
  z-index: 60;
  pointer-events: none;
  padding: 6px 12px;
  border-radius: 999px;
  background: var(--ink);
  color: var(--surface);
  font-size: var(--type-meta);
  line-height: 1.4;
  box-shadow: var(--shadow-popover);
}

.unified-pane {
  position: relative;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  z-index: 1;
}

/* At narrow split widths only the pane in use keeps its head actions; the
   other pane keeps its path and the ⋯ menu that still owns every action. */
.unified-workspace.is-compact-heads
  .unified-pane:not(.is-active-pane)
  :deep(.panel-head .panel-action:not(.panel-more)) {
  display: none;
}

.unified-pane > :deep(.panel) {
  flex: 1;
  min-height: 0;
  border: 0;
  border-radius: 0;
}

.unified-rail {
  position: relative;
  min-width: 24px;
  background: transparent;
  border: 0;
  /* The hairline belongs behind the curves. Only the hit paths and edge
     controls need to sit above them, without masking any of the stroke. */
  z-index: auto;
}

/* One 1px hairline between the panes; the 6px hot zone is invisible until use. */
.unified-rail::before {
  content: "";
  position: absolute;
  top: 0;
  bottom: 0;
  left: 50%;
  width: 1px;
  margin-left: -0.5px;
  background: var(--line);
}

.unified-divider {
  position: absolute;
  top: 0;
  bottom: 0;
  left: 50%;
  width: 6px;
  margin-left: -3px;
  cursor: col-resize;
  user-select: none;
  touch-action: none;
  background: transparent;
  z-index: 1;
}

.unified-divider::after {
  content: "";
  position: absolute;
  left: 50%;
  top: 50%;
  width: 3px;
  height: 26px;
  margin: -13px 0 0 -1.5px;
  border-radius: 2px;
  background: transparent;
  opacity: 0;
  transition: opacity var(--motion-hover, 160ms) var(--ease-out, ease),
    background-color var(--motion-hover, 160ms) var(--ease-out, ease);
}

.unified-divider:focus-visible,
.unified-collapsed button:focus-visible,
.unified-edge-hint:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: -2px;
}

.split-guide {
  position: absolute;
  inset: 0 auto 0 0;
  z-index: 8;
  width: 2px;
  margin-left: -1px;
  pointer-events: none;
  background: var(--accent);
  box-shadow: 0 0 0 1px rgb(255 255 255 / 72%);
}
.split-guide span {
  position: absolute;
  left: var(--hint-offset);
  top: var(--hint-y);
  transform: translateX(-50%);
  font-weight: 500;
  font-size: var(--type-meta);
  line-height: var(--line-meta);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
  padding: 4px 8px;
  color: var(--surface);
  background: var(--ink);
  border-radius: var(--radius-control);
  box-shadow: 0 2px 6px rgb(21 38 71 / 14%);
}
/* Keep the resize cursor on the captured divider. Setting inherited
   properties on both panes invalidates every text run of a long PDF. */
.unified-panes:not(.is-dragging) .unified-divider:hover::after,
.unified-panes:not(.is-dragging) .unified-divider:focus-visible::after {
  background: var(--line-strong);
  opacity: 1;
}

.unified-collapsed {
  display: flex;
  min-width: 32px;
  background: var(--canvas);
  border-left: 1px solid var(--line);
  border-right: 1px solid var(--line);
}

.unified-collapsed button {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 8px;
  align-items: center;
  justify-content: center;
  width: 100%;
  border: 0;
  background: transparent;
  color: var(--muted);
  cursor: pointer;
}

.unified-collapsed button:hover,
.unified-collapsed button:focus-visible {
  color: var(--accent);
}

.unified-collapsed-label {
  font-size: var(--type-meta);
  letter-spacing: 3px;
  writing-mode: vertical-rl;
}

/* Endpoints, counts and actions sit above the wires, even when paths overlap. */
.unified-connectors {
  position: absolute;
  inset: 0;
  z-index: 2;
  pointer-events: none;
  overflow: visible;
}

.unified-frames {
  position: absolute;
  inset: 0;
  z-index: 3;
  pointer-events: none;
}

/* One wash per block. Keep native selection and unframed marks. */
.has-region-frames :deep(.theory-region-mark[data-framed]) {
  background: transparent;
  box-shadow: none;
}
.has-region-frames :deep(.monaco-editor .heron-code-region),
.has-region-frames :deep(.monaco-editor .heron-code-bar) {
  background: transparent !important;
  box-shadow: none !important;
}
.unified-connectors path.is-draft { stroke-dasharray:4 4; }
/* The outer rect is always the stored geometry. Paint the outline inside it
   so the four grips, border, glyph hit area and connector never diverge. */
.region-frame {
  position:absolute;
  pointer-events:none;
  --fill: 6%;
  --rim: 37%;
  border-radius:var(--radius-control);
  background-color:color-mix(in srgb, var(--block-tone) var(--fill), transparent);
  box-shadow:inset 0 0 0 1px color-mix(in srgb, var(--block-tone) var(--rim), transparent);
}
.region-frame.is-active { --fill:8%; --rim:46%; }
.region-frame:is(.is-current, .is-picked, .is-adjusting, :focus-within) {
  --fill:12%;
  --rim:86%;
}
.region-frame.is-code.is-current { --fill:9%; }
.region-frame.is-theory:is(.is-current,.is-picked) { --fill:13%; }
.region-frame.is-code[data-precise] { border-radius:3px; --fill:14%; }
.region-frame.is-code[data-precise]:is(.is-current,.is-picked) { --fill:22%; }
.unified-frames.has-current-code:not(.is-dense) .is-code:not(.is-current,.is-picked,.is-adjusting,.is-wire-end,:focus-within) {
  --fill:4.5%; --rim:32%;
}
.region-frame::after {
  content:""; position:absolute; top:0; bottom:0; width:8px; max-width:50%;
  border:solid var(--block-tone); opacity:.6; border-width:0;
}
.region-frame.is-theory::after { right:0; border-right-width:2px; border-radius:0 var(--radius-control) var(--radius-control) 0; }
.region-frame.is-code::after { left:0; border-left-width:2px; border-radius:var(--radius-control) 0 0 var(--radius-control); }
.region-frame.is-code[data-precise]::after {border-radius:3px 0 0 3px;}
.region-frame.is-dashed::after { border-style:dashed; }
.region-frame:is(.is-current, .is-picked, .is-adjusting, :focus-within)::after {opacity:1;}
.region-frame.is-picked {
  --fill:15%; --rim:100%; outline:1px solid var(--block-tone);
  outline-offset:0;
}
.region-frame.is-target {
  outline:0; box-shadow:none;
  --fill:6%;
  background-color:color-mix(in srgb,var(--block-tone) 6%, transparent);
}
.region-frame.is-target::after { opacity:0; }
.region-frame.is-target .region-frame-tab::before { opacity:0; }
.region-frame[data-parameter]:not(.has-grips):not(.is-target) {
  outline:0; border-radius:2px;
  background:color-mix(in srgb,var(--block-tone) 14%,transparent);
  box-shadow:inset 0 -2px 0 color-mix(in srgb,var(--block-tone) 78%,transparent);
}
.region-frame[data-parameter]:not(.has-grips)::after { display:none; }
.region-frame[data-parameter].is-matched:not(.has-grips) {
  background:color-mix(in srgb,var(--block-tone) 23%,transparent);
  box-shadow:inset 0 -2px var(--block-tone), 0 0 0 1px color-mix(in srgb,var(--block-tone) 48%,transparent);
}
.pending-symbol {
  position:absolute;
  pointer-events:none;
  border-radius:3px;
  background:color-mix(in srgb,var(--block-tone) 14%, transparent);
  box-shadow:inset 0 0 0 1.5px var(--block-tone),0 0 0 1px var(--surface);
}
.parameter-badge {
  position:absolute; transform:translate(-50%,-50%); z-index:3; pointer-events:auto;
  box-sizing:border-box; min-width:16px; height:16px; padding:0; border-radius:50%;
  font-family:inherit; font-weight:600; font-size:var(--type-meta); line-height:1; font-variant-numeric:tabular-nums;
  cursor:pointer; border:0; background:none;
}
.parameter-chip {
  position:relative; display:grid; place-items:center; pointer-events:none;
  box-sizing:border-box; min-width:16px; height:16px; padding:0 1px; border-radius:10px;
  background:color-mix(in srgb,var(--block-tone) 9%,var(--surface));
  color:color-mix(in srgb,var(--block-tone) 68%,var(--ink));
  border:1px solid color-mix(in srgb,var(--block-tone) 58%,var(--surface));
  box-shadow:0 0 0 1px var(--surface);
}
.parameter-badge:is(.is-matched,.is-cued) .parameter-chip {
  background:color-mix(in srgb,var(--block-tone) 78%,var(--ink)); color:var(--surface);
}
/* The button and the actual occurrence never move. The outline also points
   to the precise glyph when the number had to fit in the gutter. */
@media (prefers-reduced-motion:no-preference) {
  .parameter-badge.is-cued .parameter-chip {
    animation: parameter-lift calc(var(--duration-tap) + var(--duration-confirm)) var(--ease-settle);
  }
  .parameter-badge.is-cued::before {
    content:""; position:absolute; inset:-2px; border-radius:12px; pointer-events:none;
    border:2px solid var(--block-tone); opacity:0;
    animation: parameter-ring calc(var(--duration-tap) + var(--duration-confirm)) var(--ease-out);
  }
  .region-frame[data-parameter].is-cued::before {
    content:""; position:absolute; inset:-3px; border-radius:4px; pointer-events:none;
    border:2px solid var(--block-tone);
    box-shadow:0 0 0 3px color-mix(in srgb,var(--block-tone) 14%,transparent);
    animation: parameter-focus calc(var(--duration-confirm) * 2) var(--ease-out) both;
  }
}
@keyframes parameter-lift {
  0%,100% {transform:translateY(0) scale(1);}
  36% {transform:translateY(-3px) scale(1.22);}
}
@keyframes parameter-ring {
  from {opacity:.8; transform:scale(.95);}
  to {opacity:0; transform:scale(1.95);}
}
@keyframes parameter-focus {
  0%,45% {opacity:1;}
  100% {opacity:0;}
}
.unified-panes.is-pairing :is(.region-frame-tab,.region-frame-handle,.selection-edge,.parameter-badge) {
  pointer-events:none; opacity:0;
}
.unified-connectors path.is-current { opacity:1; stroke-width:2; }
.unified-connectors.has-current-path:not(.is-dense) path:not(.is-active,.is-current) {opacity:.2;}
.return-outline {
  position:absolute; pointer-events:none; border:1.5px dashed var(--accent); border-radius:4px;
  background:color-mix(in srgb,var(--accent) 6%,transparent);
}
.unified-connectors.has-return path.return-path { stroke:var(--accent); stroke-dasharray:4 3; }
.unified-connectors.has-return path:not(.return-path) { opacity:.17; }
.unified-frames.has-return .region-frame.is-code:not(:hover, :focus-within, .is-picked, .is-adjusting) {
  opacity:.4;
}
.unified-frames.has-return .region-frame.is-theory.is-current {
  --block-tone:var(--accent) !important;
  box-shadow:inset 0 0 0 1px color-mix(in srgb,var(--accent) 64%,transparent);
  background:color-mix(in srgb,var(--accent) 9%,transparent);
}
.unified-connectors.has-selection path:not(.is-current, .is-active) { opacity: .14; }
.unified-connectors.has-current-path path.is-active:not(.is-current) { opacity: .39; stroke-width: 1.25; }

/* Text lives in PairNavigator. Only the small edge marker and grips overlay the margins. */
.region-frame-tab, .region-frame-handle {
  position: absolute;
  display: grid;
  place-items: center;
  width: 24px;
  height: 24px;
  padding: 0;
  border: 0;
  border-radius: 4px;
  background: transparent;
  z-index: 1;
}
.region-frame-tab {
  left: -12px;
  /* On a single line both 24px corner grips reach the midpoint. Reserve
     the middle for navigation, leaving the grip centers free for dragging. */
  top: var(--port-y, 50%);
  transform: translateY(-50%);
  height: clamp(12px, 50%, 24px);
  z-index: 2;
  cursor: crosshair;
  touch-action: none;
  pointer-events: auto;
}
.region-frame.is-theory .region-frame-tab { left: auto; right: -12px; }
.selection-edge {
  position: absolute;
  z-index: 1;
  display: grid;
  place-items: center;
  touch-action: none;
  pointer-events: auto;
  width: min(38px, 66%);
  height: 12px;
  left: 50%;
  transform: translate(-50%, -50%);
  cursor: ns-resize;
}
.selection-edge::before {
  content: "";
  display: block;
  width: 19px;
  height: 3px;
  border-radius: 2px;
  background: var(--block-tone);
  box-shadow: 0 0 0 1px var(--surface);
}
.selection-edge:hover::before { filter: brightness(.8); }
[data-resize-edge=n] { top: 0; }
[data-resize-edge=s] { top: 100%; }
.selection-edge:is([data-resize-edge=w], [data-resize-edge=e]) {
  width: 12px;
  height: clamp(12px, calc(100% - 24px), 32px);
  top: 50%;
  cursor: ew-resize;
}
.selection-edge:is([data-resize-edge=w],[data-resize-edge=e])::before { width: 3px; height: min(18px, 82%); }
[data-resize-edge=w] { left: 0; }
[data-resize-edge=e] { left: 100%; }
.region-frame.is-theory [data-resize-edge=e] {
  top: calc(var(--port-y, 50%) / 2);
  height: clamp(12px, calc(var(--port-y, 50%) - 24px), 24px);
}
.region-frame-tab::before, .region-frame-handle::before {
  content: "";
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: var(--block-tone);
  box-shadow: 0 0 0 2px var(--surface);
}
.region-frame-tab::before {
  width:7px; height:7px; max-height:100%; background:var(--surface);
  border:1.5px solid var(--block-tone);
  box-shadow:0 0 0 1.5px var(--surface);
}
.region-frame:is(.is-current,.is-picked,.is-adjusting) .region-frame-tab::before {
  width:9px; height:9px; background:var(--block-tone); border:2px solid var(--surface);
  box-shadow:0 0 0 1.5px var(--block-tone), 0 0 0 3px var(--surface);
}
.region-frame .region-frame-tab:is(:hover,:focus-visible)::before {
  background:var(--block-tone); transform:scale(1.2);
}
.region-frame[data-connection-count="0"] .region-frame-tab::before {
  background:var(--surface);border:1.5px dashed var(--block-tone);box-shadow:0 0 0 1.5px var(--surface);
}
.region-frame[data-connection-count]:not([data-connection-count="0"]) .region-frame-tab::before {background:var(--block-tone);}
.region-frame:not(.is-glyph,.is-target) .region-frame-tab[data-links]:not([data-links="0"],[data-links="1"])::after {
  content:"×" attr(data-links);position:absolute;z-index:1;box-sizing:border-box;
  height:18px; min-width:22px; padding:0 3px; line-height:16px;
  color:color-mix(in srgb,var(--block-tone) 70%,var(--ink));
  background:var(--surface); border:1px solid var(--block-tone);border-radius:9px;
  font-size:var(--type-meta);font-variant-numeric:tabular-nums;font-weight:600;
  box-shadow:0 0 0 1px var(--surface);
}
.region-frame:not(.is-glyph,.is-target) .region-frame-tab[data-links="0"]::after {
  content:"+";position:absolute;line-height:1; font-size:var(--type-meta);color:var(--block-tone);font-weight:600;
}
.region-frame:not(.is-glyph,.is-target) .region-frame-tab[data-links="0"]::before {width:13px;height:13px;}
.region-frame-tab:focus-visible {outline:2px solid var(--accent); outline-offset:-2px;}
@media (prefers-reduced-motion:no-preference) and (hover:hover) {
  .region-frame-tab::before {transition:transform var(--duration-tap) var(--ease-settle);}
}
.region-frame-handle {
  opacity: 0;
  pointer-events: none;
  touch-action: none;
  transition: opacity var(--motion-hover, 160ms) var(--ease-out, ease);
}
.region-frame-handle::before {
  width: 7px;
  height: 7px;
  border-radius: 2px;
  background: var(--surface);
  border: 1px solid var(--block-tone);
  box-shadow: 0 1px 2px rgb(42 55 80 / 14%);
}
.region-frame.is-adjusting .region-frame-handle,
.region-frame:focus-within .region-frame-handle,
.region-frame:hover .region-frame-handle {
  opacity: 1;
  pointer-events: auto;
}
.region-frame.has-grips { z-index:1; }
.region-frame.is-resizing { opacity:.13; outline:none; }
.region-frame.is-resizing > * { visibility:hidden; }
.unified-connectors.unified-connectors path.is-redirecting { opacity:.12; stroke-dasharray:4 3; }
.unified-panes:not(.is-drawing) .region-frame[data-parameter]:not(.has-grips) .region-frame-handle {
  opacity:0; pointer-events:none;
}
.region-frame.has-grips .region-frame-handle {
  opacity:1;
  pointer-events:auto;
}
.region-frame.has-grips .region-frame-handle::before { width:8px; height:8px; border-width:1.5px; }
.region-frame .region-frame-handle:hover::before, .selection-edge:hover::before {
  background:var(--block-tone);
  box-shadow:0 0 0 2px var(--surface),0 0 0 4px color-mix(in srgb,var(--block-tone) 18%,transparent);
}
.unified-panes.is-wiring .region-frame-handle,
.unified-panes.is-drawing .region-frame:not(.has-grips) .region-frame-handle,
.unified-panes .region-frame.is-clipped .region-frame-handle {
  pointer-events: none;
  opacity: 0;
}
.region-frame-handle.is-nw { left: -12px; top: -12px; cursor: nwse-resize; }
.region-frame-handle.is-ne { right: -12px; top: -12px; cursor: nesw-resize; }
.region-frame-handle.is-sw { left: -12px; bottom: -12px; cursor: nesw-resize; }
.region-frame-handle.is-se { right: -12px; bottom: -12px; cursor: nwse-resize; }
.region-frame.is-code .region-frame-handle { cursor:ns-resize; }
.region-frame.is-code[data-precise] .region-frame-handle { cursor:ew-resize; }

/* At subscript size the visible glyph is the handle. Keep its center
   transparent and move the grip centers just beyond the ink. */
.region-frame.is-glyph {
  border-radius:1px;
  box-shadow:none; outline:none; --fill:16%;
}
.region-frame.is-glyph:not(:hover):not(:focus-within) .region-frame-handle {
  opacity:0; pointer-events:none;
}
.region-frame.is-glyph::after, .region-frame.is-glyph .region-frame-tab::before {
  display:none;
}
.region-frame.is-glyph .region-frame-tab {
  inset:0;
  width:100%; height:100%;
  border-radius:1px;
  transform:none;
  cursor:crosshair;
  box-shadow:inset 0 -2px var(--block-tone);
}
.region-frame.is-glyph .region-frame-tab:is(:hover,:focus-visible) {
  outline:1px solid var(--block-tone);
  outline-offset:1px;
}
.region-frame.is-glyph .region-frame-handle::before {
  width:5px; height:5px; border-radius:1px; border-width:1px; box-shadow:none;
}
.region-frame.is-glyph .region-frame-handle.is-nw { left:-15px; top:-15px; }
.region-frame.is-glyph .region-frame-handle.is-ne { right:-15px; top:-15px; }
.region-frame.is-glyph .region-frame-handle.is-sw { left:-15px; bottom:-15px; }
.region-frame.is-glyph .region-frame-handle.is-se { right:-15px; bottom:-15px; }

@media (prefers-reduced-motion:reduce) {
  .unified-frames .region-frame-handle { transition:none; }
}

.unified-connectors path {
  fill:none;
  stroke-linecap:round;
  stroke-width:1.4;
  opacity:.4;
  vector-effect:non-scaling-stroke;
}

/* In a crowded split, keep every target interactive without drawing a
   curtain of lines over the editor gutter. Hover and keyboard focus win. */
.is-dense.unified-connectors path:not(.is-active, .is-current) { opacity: 0; }
.is-dense .region-frame:not(.is-active, .is-current, .is-picked, :hover, :focus-within, .is-adjusting) {
  --rim: 15%;
  --fill: 4.5%;
}
.is-dense .region-frame:not(.is-active, .is-current, .is-picked, :hover, :focus-within, .is-adjusting) .region-frame-tab::before {
  width: 5px; height: 5px; border-width: 1px; opacity: .72;
}

.unified-connectors path.is-active {
  stroke-width: 1.5;
  opacity: 1;
}

.rail-wires {
  position: absolute;
  inset: 0;
  z-index: 3;
  overflow: hidden;
  pointer-events: none;
}
.rail-wire {
  pointer-events: stroke;
  fill: none;
  stroke: transparent;
  stroke-width: 14;
  cursor: pointer;
  touch-action: none;
}
.rail-wire:focus-visible { outline: none; stroke: var(--pair-highlight); opacity: .2; }
.unified-connectors.has-inspected-path path.is-inspected {
  opacity: 1;
  stroke-width: 2.5;
  transition:none;
}
.unified-connectors.has-inspected-path:not(.is-dense) path[data-link-id]:not(.is-inspected) {opacity:.17;}
.unified-frames .region-frame.is-wire-end {
  --fill:12%; --rim:93%;
}
.region-frame.is-wire-end .region-frame-tab::before {
  box-shadow:0 0 0 2px var(--surface),0 0 0 3px var(--block-tone);
  transform:scale(1.14);
}
.region-frame.is-wire-end::after {opacity:1;}
@media (prefers-reduced-motion:no-preference) {
  .region-frame.is-target:not(.is-glyph) .region-frame-tab::after {
    content:""; position:absolute; border-radius:50%; width:18px; height:18px;
    border:2px solid var(--block-tone); pointer-events:none;
    animation:port-lock var(--duration-confirm) var(--ease-settle) both;
  }
}
@keyframes port-lock {
  from {transform:scale(1.65);opacity:0;}
  25% {opacity:.85;}
  to {transform:scale(.74);opacity:0;}
}

.unified-edge-stack {
  position: absolute;
  pointer-events:none;
  left: 50%;
  z-index: 6;
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  transform: translateX(-50%);
}

.unified-edge-stack.is-top {
  top: 4px;
}

.unified-edge-stack.is-bottom {
  bottom: 4px;
}

.unified-edge-hint {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: center;
  width: var(--target-min);
  height: var(--target-min);
  padding: 0;
  border: 1px solid var(--line-strong);
  border-radius: 999px;
  background: var(--canvas);
  color: var(--muted);
  cursor: pointer;
  pointer-events: auto;
  box-shadow: 0 1px 3px rgb(20 32 38 / 10%);
}

.unified-edge-hint:hover {
  border-color: var(--accent-line);
  color: var(--accent);
}

.unified-edge-hint.has-count {
  flex-direction: column;
  color: var(--accent-strong);
  background: var(--accent-soft);
  border-color: var(--accent-line);
  border-radius: var(--radius-control);
}

.unified-edge-hint.has-count svg { height: 8px; }
.unified-edge-hint.has-count .unified-edge-dot { display: none; }
.is-bottom .unified-edge-hint.has-count { flex-direction: column-reverse; }

.unified-edge-dot {
  position: absolute;
  right: 2px;
  bottom: 2px;
  width: 5px;
  height: 5px;
  border-radius: 50%;
}

.unified-edge-dot.is-mixed {
  background: var(--line-strong);
}

.unified-edge-count {
  color: inherit;
  font: var(--type-meta)/1 var(--sans);
  font-variant-numeric: tabular-nums;
}

.unified-hint-picker {
  position: fixed;
  z-index: 80;
  display: grid;
  gap: 2px;
  max-height: min(340px, 60vh);
  overflow: auto;
  padding: 8px;
  border: 1px solid var(--line-strong);
  border-radius: var(--radius-sheet);
  background: var(--canvas);
  box-shadow: var(--shadow-popover, 0 16px 40px rgb(20 32 38 / 16%));
}

.unified-hint-picker-title {
  margin: 0 0 4px;
  padding: 0 4px;
  color: var(--muted);
  font-size: var(--type-meta);
  line-height: 1.5;
}

.unified-hint-target {
  display: grid;
  gap: 1px;
  padding: 6px 8px;
  border: 0;
  border-radius: var(--radius-control);
  background: transparent;
  text-align: left;
  cursor: pointer;
}

.unified-hint-target:hover,
.unified-hint-target:focus-visible {
  background: var(--accent-soft);
}

.unified-hint-target-label {
  color: var(--body);
  font-size: var(--type-meta);
  font-weight: 600;
}

.unified-hint-target-meta {
  color: var(--muted);
  font-size: var(--type-meta);
}

@media (prefers-reduced-motion: no-preference) {
  .unified-connectors path {
    transition:opacity var(--duration-tap) var(--ease-out);
  }
}
</style>
