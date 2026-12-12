<script setup lang="ts">
import {
  computed,
  inject,
  nextTick,
  onBeforeUnmount,
  onMounted,
  reactive,
  ref,
  watch,
} from "vue";
import { WorkModeKey, type WorkMode } from "../composables/useWorkMode";
import type { ContextMenuAction } from "./ContextMenu.vue";
import { NavigationKey } from "../composables/useNavigation";
import { WorkspaceKey } from "../composables/useWorkspace";
import { BridgeKey } from "../lib/bridge";
import { resolveCodeFile, resolveCodeRange } from "../lib/codeAnchors";
import {
  codeAnchor,
  pickRegionAnchor,
  planConnectors,
  type AnchorPoint,
  type ConnectorLink,
  type EdgeHint,
  type EdgeSide,
  type LineAnchor,
  type PlannedPath,
  type RectLike,
} from "../lib/connectorGeometry";
import { basename } from "../lib/files";
import { regionTone } from "../lib/regionColors";
import {
  DEFAULT_CODE_PADDING,
  DEFAULT_THEORY_PADDING,
  REGION_LABEL_HEIGHT,
  codeFrameRect,
  distributeAnchorYs,
  frameRectFor,
  frameStorageKey,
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
import type { TheoryLink, TheoryLinksView, TheoryRegion } from "../lib/types";
import SourcePanel from "../panels/SourcePanel.vue";
import TheoryPanel from "../panels/TheoryPanel.vue";

import {
  CODE_MIN_WIDTH,
  CONNECTOR_RAIL_WIDTH as RAIL_WIDTH,
  THEORY_MIN_WIDTH,
  canSplitReading,
  theoryRatio,
} from "../lib/readingLayout";

const DEFAULT_RATIO = 0.5;
const HINT_STORAGE_KEY = "heron.unified-workspace-hint";

const workspace = inject(WorkspaceKey)!;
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
let pointerId: number | null = null;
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
    !canSplitReading(availableWidth.value),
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
const effectiveRatio = computed(() => {
  const preferred = clamp(dragRatio.value ?? ratio.value);
  if (!availableWidth.value) {
    return preferred;
  }
  if (constrained.value) {
    return preferred;
  }
  return theoryRatio(preferred, availableWidth.value);
});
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
  const preview = effectiveRatio.value;
  // Allocate pixel-clamped tracks: theory can never collapse below its hard
  // minimum while code keeps its own minimum.
  const content = Math.max(
    THEORY_MIN_WIDTH + CODE_MIN_WIDTH,
    availableWidth.value - RAIL_WIDTH,
  );
  const theoryPx = Math.round(
    Math.min(content - CODE_MIN_WIDTH, Math.max(THEORY_MIN_WIDTH, preview * content)),
  );
  return {
    gridTemplateColumns: `${theoryPx}px ${RAIL_WIDTH}px minmax(${CODE_MIN_WIDTH}px, 1fr)`,
  };
});

const splitPercent = computed(() => Math.round(effectiveRatio.value * 100));
const splitValueText = computed(
  () => `理论 ${splitPercent.value}%，代码 ${100 - splitPercent.value}%`,
);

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
    if (target) revealPane(target.pane);
  });
}

function resetRatio() {
  ratios[workMode.mode.value] = DEFAULT_RATIO;
  persistLayout();
  scheduleConnectors();
}

function collapsePane(side: "left" | "right") {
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
  const rect = panes.value.getBoundingClientRect();
  if (rect.width > 0) {
    const offset = event.clientX - rect.left;
    const edge = offset / rect.width;
    dragRatio.value = edge < minRatio || edge > maxRatio || rect.width <= RAIL_WIDTH
      ? edge
      : clamp((offset - RAIL_WIDTH / 2) / (rect.width - RAIL_WIDTH));
    scheduleConnectors();
  }
}

function startDrag(event: PointerEvent) {
  if (event.button !== 0 || pointerId !== null) {
    return;
  }
  pointerId = event.pointerId;
  event.preventDefault();
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
}

function cancelDrag() {
  pointerId = null;
  dragRatio.value = null;
}

function endDrag(event: PointerEvent) {
  if (event.pointerId !== pointerId) {
    return;
  }
  const next = dragRatio.value;
  cancelDrag();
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
  getLineAnchor: (line: number) => LineAnchor | null;
  getRangeAnchor?: (start: number, end: number) => CodeRangeAnchor | null;
  relayout?: () => void;
} | null>(null);
const linksView = ref<TheoryLinksView | null>(null);
const followLinks = computed(() => {
  const firstLinkByRegion = new Map<string, TheoryLink>();
  const file = linksView.value?.file;
  if (file) {
    const regionIds = new Set(
      file.regions
        .filter((region) => region.theory.path === workspace.state.theoryPath)
        .map((region) => region.id),
    );
    for (const link of file.links) {
      const id = link.regionId;
      if (id && !link.muted && regionIds.has(id) && !firstLinkByRegion.has(id)) {
        firstLinkByRegion.set(id, link);
      }
    }
  }
  return firstLinkByRegion;
});
const followPaused = ref(false);
const followTarget = ref<{ regionId: string; path: string; start: number } | null>(null);
let followFrame = 0;
let followGeneration = 0;
let linksGeneration = 0;

watch(() => workspace.state.project?.root, () => {
  linksGeneration++;
  linksView.value = null;
  void loadLinks();
}, { flush: "sync" });

watch([() => workspace.state.theoryPath, () => workspace.state.project?.root], () => {
  followGeneration++;
  followTarget.value = null;
});

watch(
  () => workspace.state.selectedPath,
  () => { followGeneration += 1; },
  { flush: "sync" },
);

watch([() => workspace.state.selectedPath, workMode.mode], ([path, mode]) => {
  if (mode !== "theory" || followTarget.value?.path !== path) {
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
      void nextTick(scheduleConnectors);
    }
  } catch {
    if (request === linksGeneration && root === workspace.state.project?.root) {
      linksView.value = null;
      void nextTick(scheduleConnectors);
    }
  }
}

function onTheoryScroll() {
  if (workMode.mode.value !== "theory" || followPaused.value || followFrame) {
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
    const bandTop = paneRect.top + paneRect.height * 0.2;
    const bandBottom = paneRect.top + paneRect.height * 0.6;
    for (const mark of pane.querySelectorAll<HTMLElement>(
      ".theory-region-mark[data-region-id]",
    )) {
      const rect = mark.getBoundingClientRect();
      if (rect.bottom < bandTop || rect.top > bandBottom) {
        continue;
      }
      const owners = markOwnerIds(mark);
      for (const id of owners) {
        const link = links.get(id);
        if (!link) {
          continue;
        }
        if (id !== followTarget.value?.regionId) {
          const result = await resolveCodeFile(link.code, bridge.readProjectFile, workspace.state.tree);
          if (generation !== followGeneration || followPaused.value || workMode.mode.value !== "theory") return;
          // Selecting another owner of the same formula may not scroll the reader.
          const currentOwners = markOwnerIds(mark);
          if (
            !pane.contains(mark) || links !== followLinks.value ||
            currentOwners.length !== owners.length || owners.some((owner, i) => owner !== currentOwners[i])
          ) return;
          if (result.status !== "exact" && result.status !== "moved") continue;
          workspace.selectCode(link.code.path);
          followTarget.value = { regionId: id, path: link.code.path, start: result.start };
        }
        return;
      }
    }
  });
}

function onTheoryViewportScroll() {
  onTheoryScroll();
  scheduleConnectors();
}

function pauseFollowing() {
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
    if (!region || region.theory.path !== workspace.state.theoryPath) {
      return [];
    }
    const located = resolveCodeRange(content, link.code);
    return [{
      link,
      region,
      tone: regionTone(region.id, region.color),
      status: located.status,
      start: located.start,
      end: located.end,
    }];
  });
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
    if (!region || region.theory.path !== workspace.state.theoryPath) {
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
const connectorTheoryHints = ref<EdgeHint[]>([]);
const connectorCodeHints = ref<EdgeHint[]>([]);
let hoveredMark: HTMLElement | null = null;
const hoveredRegionIds = ref<Set<string>>(new Set());
const hoveredCodeRegionIds = ref<Set<string>>(new Set());
const hoveredLinkIds = ref<Set<string>>(new Set());
const selectedRegionId = ref<string | null>(null);
const FRAMES_ENABLED_KEY = "heron.region-frames-enabled";
const framesEnabled = ref(true);
const framePads = reactive<Record<string, FramePadding>>({});
let frameSaveTimer = 0;

interface TheoryFrameView {
  key: string;
  regionId: string;
  label: string;
  tone: number;
  rect: FrameRect;
  dashed: boolean;
  active: boolean;
  labelHidden: boolean;
  labelBlocked?: boolean;
}

interface CodeFrameView {
  key: string;
  linkId: string;
  regionId: string;
  label: string;
  range: string;
  tone: number;
  rect: FrameRect;
  dashed: boolean;
  active: boolean;
  labelHidden: boolean;
  labelBlocked?: boolean;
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
  constrained.value
    ? visiblePane.value === "code" ? codeFrames.value : []
    : hiddenSide.value === null ? codeFrames.value : [],
);
const activeRegionIds = computed(() => {
  const ids = new Set(hoveredRegionIds.value);
  for (const id of hoveredCodeRegionIds.value) ids.add(id);
  if (selectedRegionId.value) ids.add(selectedRegionId.value);
  return ids;
});

function frameKey(kind: "region" | "link", id: string): string {
  return `${kind}:${id}`;
}

function theoryPadding(regionId: string): FramePadding {
  return normalizeFramePadding(framePads[frameKey("region", regionId)], DEFAULT_THEORY_PADDING);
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

function containsPoint(rect: FrameRect, x: number, y: number): boolean {
  return x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom;
}

function pointInPane(event: PointerEvent): { x: number; y: number } | null {
  const pane = panes.value;
  if (!pane) return null;
  const rect = pane.getBoundingClientRect();
  return { x: event.clientX - rect.left, y: event.clientY - rect.top };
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
  if (target.path && target.start) {
    revealCodeTarget(target.path, target.start, target.regionId ?? "");
  }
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

function revealCodeTarget(path: string, start: number, regionId: string) {
  workspace.selectCode(path);
  followTarget.value = { regionId, path, start };
  void nextTick(scheduleConnectors);
}

function focusEdgeHint(event: MouseEvent, hint: EdgeHintView) {
  openHintPicker(event, hint);
}

function onTheoryPointerMove(event: PointerEvent) {
  const target = event.target;
  // A corner handle straddles the frame edge. Keep the frame active while the
  // pointer is on it, otherwise the handle would disappear mid-drag.
  if (target instanceof Element && target.closest(".region-frame-handle")) {
    return;
  }
  const mark =
    target instanceof Element
      ? target.closest<HTMLElement>(".theory-region-mark[data-region-id]")
      : null;
  // A shared formula belongs to several regions. Hovering the mark itself must
  // light up every owner pair, not only the frame under the pointer.
  if (mark) {
    hoveredMark = mark;
    refreshTheoryHover();
    return;
  }
  const point = pointInPane(event);
  if (framesEnabled.value && point) {
    const frame = theoryFrames.value.find((candidate) =>
      containsPoint(candidate.rect, point.x, point.y),
    );
    if (frame) {
      hoveredMark = null;
      hoveredRegionIds.value = new Set([frame.regionId]);
      return;
    }
  }
  hoveredMark = null;
  refreshTheoryHover();
}

function refreshTheoryHover() {
  if (hoveredMark && theoryPane.value?.contains(hoveredMark)) {
    hoveredRegionIds.value = new Set(markOwnerIds(hoveredMark));
  } else {
    onTheoryPointerLeave();
  }
}

function onTheoryPointerLeave(event?: PointerEvent) {
  // Frame handles and tabs are overlay siblings of the pane, not descendants. Moving
  // onto one leaves the pane even though the pair should stay hovered; clearing here
  // would hide the handle under the pointer, which then re-activates the frame.
  if (event?.relatedTarget instanceof Element && event.relatedTarget.closest(".unified-frames")) {
    return;
  }
  hoveredMark = null;
  hoveredRegionIds.value = new Set();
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
  const point = pointInPane(event);
  if (!framesEnabled.value || !point) {
    onCodePointerLeave();
    return;
  }
  const frame = codeFrames.value.find((candidate) =>
    containsPoint(candidate.rect, point.x, point.y),
  );
  hoveredCodeRegionIds.value = new Set(frame ? [frame.regionId] : []);
  hoveredLinkIds.value = new Set(frame ? [frame.linkId] : []);
}

function onCodePointerLeave(event?: PointerEvent) {
  if (event?.relatedTarget instanceof Element && event.relatedTarget.closest(".unified-frames")) {
    return;
  }
  hoveredCodeRegionIds.value = new Set();
  hoveredLinkIds.value = new Set();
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

function nudgeFramePadding(
  kind: "region" | "link",
  id: string,
  side: keyof FramePadding,
) {
  const key = frameKey(kind, id);
  const current = framePaddingOf(kind, id);
  framePads[key] = normalizeFramePadding(
    { ...current, [side]: current[side] + 4 },
    framePaddingOf(kind, id),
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
  if (frame.key === resizingKey.value || activeRegionIds.value.has(frame.regionId)) {
    return true;
  }
  if (hoveredLinkIds.value.has(frame.linkId)) return true;
  const active = workspace.state.activeLine;
  const pair = framePairs.value.find((item) => item.link.id === frame.linkId);
  return Boolean(pair && active >= pair.start && active <= pair.end);
}

function frameStyle(frame: { tone: number; rect: FrameRect }) {
  return {
    left: `${frame.rect.left}px`,
    top: `${frame.rect.top}px`,
    width: `${frame.rect.width}px`,
    height: `${frame.rect.height}px`,
    "--frame-tone": `var(--region-${frame.tone})`,
  };
}

function focusTheoryFrame(frame: TheoryFrameView) {
  selectedRegionId.value = frame.regionId;
  window.dispatchEvent(
    new CustomEvent("heron-focus-region", {
      detail: { path: workspace.state.theoryPath, regionId: frame.regionId },
    }),
  );
}

function focusCodeFrame(frame: CodeFrameView) {
  const pair = framePairs.value.find((item) => item.link.id === frame.linkId);
  if (!pair) return;
  selectedRegionId.value = pair.region.id;
  workspace.setActiveLine(pair.start);
  window.dispatchEvent(
    new CustomEvent("heron-focus-region", {
      detail: { path: workspace.state.theoryPath, regionId: pair.region.id },
    }),
  );
}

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

function clearConnectors() {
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
    labelVisible: rect.labelVisible,
    labelTop: rect.labelTop - originY,
  };
}

const LABEL_BAND = 18;

function frameContentRect(rect: FrameRect, pad: FramePadding): RectLike {
  return {
    left: rect.left + pad.left,
    top: rect.top + pad.top,
    right: rect.right - pad.right,
    bottom: rect.bottom - pad.bottom,
    width: Math.max(0, rect.width - pad.left - pad.right),
    height: Math.max(0, rect.height - pad.top - pad.bottom),
  };
}

/**
 * A frame's name sits in the 18px band reserved above its own content. When
 * another frame's content already occupies that band, the name would cover
 * that content, so it stays quiet until the pair is hovered or focused. The
 * tab keeps its place for pointer and keyboard access.
 */
// Conservative estimate of the rendered label width; erring wide only hides
// the label sooner, never lets it overlap text.
function labelBandWidth(label: string): number {
  return Math.min(220, Math.max(24, label.length * 7 + 10));
}

/** Whether a label drawn at this point would cover text (or sit closer than
 * 4px above it). Hit-testing sees the real rendered rows, including the line
 * above a code range, which padding arithmetic alone cannot know. */
function labelHitsText(left: number, top: number, width: number): boolean {
  // jsdom (component tests) has no hit testing; the real window does.
  if (typeof document.elementsFromPoint !== "function") {
    return false;
  }
  const points: Array<[number, number]> = [
    [left + width / 2, top + 6],
    [left + 6, top + 6],
    [left + width - 6, top + 6],
    [left + width / 2, top + REGION_LABEL_HEIGHT + 2],
  ];
  for (const [x, y] of points) {
    for (const element of document.elementsFromPoint(x, y)) {
      if (element.closest(".region-frame-tab")) {
        continue;
      }
      if (element.closest(".doc-markdown, .pdf-pages, .monaco-editor")) {
        return true;
      }
    }
  }
  return false;
}

function muteCollidingLabels<T extends { key: string; rect: FrameRect; labelHidden: boolean }>(
  frames: T[],
  paddingOf: (frame: T) => FramePadding,
) {
  const contents = frames.map((frame) => frameContentRect(frame.rect, paddingOf(frame)));
  frames.forEach((frame, index) => {
    frame.labelHidden = frames.some((_, otherIndex) => {
      if (otherIndex === index) {
        return false;
      }
      const content = contents[otherIndex];
      return (
        frame.rect.left < content.right &&
        frame.rect.right > content.left &&
        frame.rect.top < content.bottom &&
        frame.rect.top + LABEL_BAND > content.top
      );
    });
  });
}

function updateConnectors() {
  const pane = panes.value;
  const theory = theoryPane.value;
  const code = codePane.value;
  const source = sourcePane.value;
  if (
    !pane || !theory || !code || !source ||
    framePairs.value.length === 0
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
  const scrollElement = theory.querySelector<HTMLElement>(".theory-scroll");
  const viewport = localRect(
    rectOf(scrollElement ?? theory),
    panesRect.left,
    panesRect.top,
  );
  const railLeft = theoryRect.right;
  const railRight = codeRect.left;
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

  const fragmentMap = new Map<string, RectLike[]>();
  for (const mark of theory.querySelectorAll<HTMLElement>(
    ".theory-region-mark[data-region-id]",
  )) {
    const rect = localRect(rectOf(mark), panesRect.left, panesRect.top);
    if (rect.width <= 0 || rect.height <= 0) {
      continue;
    }
    for (const id of markOwnerIds(mark)) {
      if (!regionsById.value.has(id)) {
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
  const columnEl = theory.querySelector<HTMLElement>(".doc-markdown, .pdf-pages");
  const column = columnEl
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
    for (const [regionId, pairs] of pairsByRegion) {
      const block = unionRects(fragmentMap.get(regionId) ?? []);
      if (!block) {
        continue;
      }
      // Outline the whole reading column, not the ragged last-line width.
      const columnBlock: RectLike = {
        left: column ? column.left : block.left,
        top: block.top,
        right: column ? column.right : block.right,
        bottom: block.bottom,
        width: column ? column.width : block.width,
        height: block.height,
      };
      const region = pairs[0].region;
      const rect = frameRectFor(
        [columnBlock],
        theoryPadding(regionId),
        viewport,
        labelBandWidth(region.label?.trim() || "未命名区域"),
      );
      if (!rect) {
        continue;
      }
      theoryFrameRects.set(regionId, rect);
      nextTheoryFrames.push({
        key: frameKey("region", regionId),
        regionId,
        label: region.label?.trim() || "未命名区域",
        tone: pairs[0].tone,
        rect,
        dashed: region.review === "draft" || pairs.some((pair) => pair.status === "stale"),
        active: false,
        labelHidden: !rect.labelVisible,
      });
    }
  }

  const codeAnchors = new Map<string, AnchorPoint | null>();
  for (const pair of framePairs.value) {
    if (pair.status === "stale") {
      continue;
    }
    const line = typeof source.getLineAnchor === "function"
      ? source.getLineAnchor(pair.start)
      : null;
    if (showFrames && codeVisible) {
      const range = typeof source.getRangeAnchor === "function"
        ? source.getRangeAnchor(pair.start, pair.end)
        : null;
      const codeLabel = `${basename(pair.link.code.path)} L${pair.start}–L${pair.end}`;
      const frame = range ? codeFrameRect(range, codePadding(pair.link.id), labelBandWidth(codeLabel)) : null;
      if (frame) {
        const local = localFrame(frame, panesRect.left, panesRect.top);
        nextCodeFrames.push({
          key: frameKey("link", pair.link.id),
          linkId: pair.link.id,
          regionId: pair.region.id,
          label: basename(pair.link.code.path),
          range: `L${pair.start}–L${pair.end}`,
          tone: pair.tone,
          rect: local,
          dashed: pair.link.review === "draft" || pair.region.review === "draft",
          active: false,
          labelHidden: !local.labelVisible,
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

  if (splitVisible) {
    const regionAnchors = new Map<string, AnchorPoint | null>();
    for (const region of currentRegions.value) {
      regionAnchors.set(
        region.id,
        pickRegionAnchor(fragmentMap.get(region.id) ?? [], viewport, railLeft - 2),
      );
    }

    // One anchor per link along the theory frame's right edge so several pairs
    // sharing a region stay distinguishable and their curves do not cross.
    const theoryAnchors = new Map<string, AnchorPoint | null>();
    if (showFrames) {
      for (const [regionId, pairs] of pairsByRegion) {
        const frame = theoryFrameRects.get(regionId);
        if (!frame) {
          continue;
        }
        const ordered = pairs
          .filter((pair) => pair.status !== "stale")
          .map((pair) => ({ pair, anchor: codeAnchors.get(pair.link.id) }))
          .filter((entry) => entry.anchor) as Array<{ pair: FramePair; anchor: AnchorPoint }>;
        ordered.sort((a, b) => a.anchor.y - b.anchor.y);
        const ys = distributeAnchorYs(frame.top, frame.bottom, ordered.length);
        ordered.forEach((entry, index) => {
          theoryAnchors.set(entry.pair.link.id, {
            x: frame.right,
            y: ys[index],
            visible: true,
            side: null,
          });
        });
      }
    }

    const plan = planConnectors(
      connectorLinks.value,
      regionAnchors,
      codeAnchors,
      railLeft,
      railRight,
      theoryAnchors,
    );
    connectorPaths.value = plan.paths;
    connectorTheoryHints.value = plan.theoryHints;
    connectorCodeHints.value = plan.codeHints;
  } else {
    connectorPaths.value = [];
    connectorTheoryHints.value = [];
    connectorCodeHints.value = [];
  }
  muteCollidingLabels(nextTheoryFrames, (frame) => theoryPadding(frame.regionId));
  muteCollidingLabels(nextCodeFrames, (frame) => codePadding(frame.linkId));
  theoryFrames.value = nextTheoryFrames;
  codeFrames.value = nextCodeFrames;
}

// Runs after the frames render: a label that would cover text (or sit closer
// than 4px above it) is blocked for good, whatever the padding arithmetic
// said and even when its frame is active. Only blocks, never unblocks, so the
// recheck cannot loop.
let labelRecheckTimer = 0;
function recheckLabels() {
  // Measure the rendered tab itself: frames are positioned inside their own
  // pane container, so guessing an origin is wrong.
  for (const tab of document.querySelectorAll<HTMLElement>(".region-frame-tab")) {
    const frameEl = tab.closest(".region-frame");
    if (!frameEl) {
      continue;
    }
    if (frameEl.classList.contains("is-label-blocked")) {
      continue;
    }
    const b = tab.getBoundingClientRect();
    if (b.width === 0 || b.height === 0) {
      continue;
    }
    if (!labelHitsText(b.left, b.top, b.width)) {
      continue;
    }
    const kind = frameEl.getAttribute("data-frame-kind");
    const key = frameEl.getAttribute(kind === "theory" ? "data-region-id" : "data-link-id");
    const target =
      kind === "theory"
        ? theoryFrames.value.find((frame) => frame.regionId === key)
        : codeFrames.value.find((frame) => frame.linkId === key);
    if (target) {
      target.labelHidden = true;
      target.labelBlocked = true;
    }
  }
}

watch(
  [theoryFrames, codeFrames],
  async () => {
    await nextTick();
    recheckLabels();
    // Monaco and the theory reader can finish layout a moment later; one
    // bounded recheck catches that without polling.
    window.clearTimeout(labelRecheckTimer);
    labelRecheckTimer = window.setTimeout(recheckLabels, 400);
  },
  { flush: "post" },
);

let connectorFrame = 0;
function scheduleConnectors() {
  if (connectorFrame) {
    return;
  }
  connectorFrame = window.requestAnimationFrame(() => {
    connectorFrame = 0;
    updateConnectors();
  });
}

const showFirstUseHint = ref(false);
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
  if (showFirstUseHint.value) {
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
    label: showFirstUseHint.value ? "隐藏分栏提示" : "分栏使用提示",
    select: toggleFirstUseHint,
  });
  return items;
});

watch(connectorLinks, scheduleConnectors, { flush: "post" });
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
watch(dragRatio, scheduleConnectors);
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
  selectedRegionId.value = detail.regionId ?? null;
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
    theoryObserver = new MutationObserver(() => {
      if (hoveredMark) refreshTheoryHover();
      scheduleConnectors();
    });
    theoryObserver.observe(theoryPane.value, {
      childList: true,
      subtree: true,
      attributeFilter: ["data-region-id", "data-region-ids", "data-region-tones"],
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
  followGeneration++;
  linksGeneration++;
  window.removeEventListener("heron-links-changed", loadLinks);
  window.removeEventListener("heron-focus-region", revealTheoryPane);
  window.removeEventListener("heron-region-selected", onRegionSelected);
  window.removeEventListener("heron-reading-reset", resetReadingPreferences);
  theoryPane.value?.removeEventListener("scroll", onTheoryViewportScroll, true);
  window.removeEventListener("resize", scheduleConnectors);
  window.clearTimeout(frameSaveTimer);
  window.clearTimeout(labelRecheckTimer);
  resizeObserver?.disconnect();
  resizeObserver = null;
  theoryObserver?.disconnect();
  theoryObserver = null;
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
    :class="{ 'is-compact-heads': compactHeads }"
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
    <div v-if="showFirstUseHint" class="unified-hint" role="status">
      <span>
        拖动中间分隔条调整宽度；拖到边缘可收起一侧。悬停区域框可拖动四角调整大小，双击手柄恢复默认。
      </span>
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
      :class="{ 'is-dragging': dragRatio !== null }"
      :style="style"
    >
      <section
        id="unified-theory-pane"
        v-show="hiddenSide !== 'left'"
        ref="theoryPane"
        class="unified-pane"
        :class="{ 'is-active-pane': activePane === 'theory' }"
        aria-label="理论文档"
        @pointerdown.capture="activatePane('theory')"
        @focusin.capture="activatePane('theory')"
        @pointerover="onTheoryPointerMove"
        @pointermove="onTheoryPointerMove"
        @pointerleave="onTheoryPointerLeave"
      >
        <div v-if="followPaused && workMode.mode.value === 'theory'" class="follow-chip">
          <button
            type="button"
            title="继续让理论滚动带动代码定位"
            @click="resumeFollowing"
          >
            已暂停 · 恢复跟随
          </button>
        </div>
        <TheoryPanel
          :frames-enabled="framesEnabled"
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
          @lostpointercapture="cancelDrag"
          @keydown.left.prevent="nudge(-1)"
          @keydown.right.prevent="nudge(1)"
          @keydown.home.prevent="collapsePane('left')"
          @keydown.end.prevent="collapsePane('right')"
          @keydown.enter.prevent="collapsePane('left')"
          @dblclick.prevent="resetRatio"
        />
        <div v-if="aboveHints.length || otherFileHint" class="unified-edge-stack is-top">
          <button
            v-for="hint in aboveHints"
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
            <span v-if="hint.count > 1" class="unified-edge-count">{{ hint.count }}</span>
          </button>
          <button
            v-if="otherFileHint"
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
            <span v-if="otherFileHint.count > 1" class="unified-edge-count">{{ otherFileHint.count }}</span>
          </button>
        </div>
        <div v-if="belowHints.length" class="unified-edge-stack is-bottom">
          <button
            v-for="hint in belowHints"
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
            <span v-if="hint.count > 1" class="unified-edge-count">{{ hint.count }}</span>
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
        @wheel.passive="pauseFollowing"
        @pointerdown="pauseFollowing"
        @pointermove="onCodePointerMove"
        @pointerleave="onCodePointerLeave"
      >
        <SourcePanel
          ref="sourcePane"
          embedded
          :reveal-target="followTarget"
          @scroll="scheduleConnectors"
        />
      </section>
      <div
        v-if="framesEnabled && (shownTheoryFrames.length || shownCodeFrames.length)"
        class="unified-frames"
        @pointerleave="onFrameOverlayLeave"
      >
        <div
          v-for="frame in shownTheoryFrames"
          :key="frame.key"
          class="region-frame is-theory"
          :class="{
            'is-active': isTheoryFrameActive(frame),
            'is-dashed': frame.dashed,
            'is-clipped': frame.rect.clipped,
            'is-label-muted': frame.labelHidden,
            'is-label-blocked': frame.labelBlocked,
          }"
          :style="frameStyle(frame)"
          :data-frame-kind="'theory'"
          :data-region-id="frame.regionId"
        >
          <button
            type="button"
            class="region-frame-tab"
            :aria-label="`定位原理区域：${frame.label}`"
            :title="`定位原理区域：${frame.label}`"
            @click="focusTheoryFrame(frame)"
          >
            <span class="region-frame-label">{{ frame.label }}</span>
          </button>
          <button
            v-for="corner in FRAME_CORNERS"
            :key="corner"
            type="button"
            class="region-frame-handle"
            :class="`is-${corner}`"
            :aria-label="`调整区域框大小：${frame.label}`"
            title="拖动调整区域框大小；方向键微调，双击恢复"
            @pointerdown="startFrameResize($event, 'region', frame.regionId, corner)"
            @pointermove="moveFrameResize"
            @pointerup="endFrameResize"
            @pointercancel="endFrameResize"
            @lostpointercapture="endFrameResize"
            @dblclick.prevent="resetFramePadding('region', frame.regionId)"
            @keydown.left.prevent="nudgeFramePadding('region', frame.regionId, 'left')"
            @keydown.right.prevent="nudgeFramePadding('region', frame.regionId, 'right')"
            @keydown.up.prevent="nudgeFramePadding('region', frame.regionId, 'top')"
            @keydown.down.prevent="nudgeFramePadding('region', frame.regionId, 'bottom')"
          />
        </div>
        <div
          v-for="frame in shownCodeFrames"
          :key="frame.key"
          class="region-frame is-code"
          :class="{
            'is-active': isCodeFrameActive(frame),
            'is-dashed': frame.dashed,
            'is-clipped': frame.rect.clipped,
            'is-label-muted': frame.labelHidden,
            'is-label-blocked': frame.labelBlocked,
          }"
          :style="frameStyle(frame)"
          :data-frame-kind="'code'"
          :data-region-id="frame.regionId"
          :data-link-id="frame.linkId"
        >
          <button
            type="button"
            class="region-frame-tab is-code"
            :aria-label="`定位关联代码：${frame.label} ${frame.range}`"
            :title="`定位关联代码：${frame.label} ${frame.range}`"
            @click="focusCodeFrame(frame)"
          >
            <span class="region-frame-label">{{ frame.label }}</span>
            <span class="region-frame-range">{{ frame.range }}</span>
          </button>
          <button
            v-for="corner in FRAME_CORNERS"
            :key="corner"
            type="button"
            class="region-frame-handle"
            :class="`is-${corner}`"
            :aria-label="`调整代码框大小：${frame.label}`"
            title="拖动调整代码框大小；方向键微调，双击恢复"
            @pointerdown="startFrameResize($event, 'link', frame.linkId, corner)"
            @pointermove="moveFrameResize"
            @pointerup="endFrameResize"
            @pointercancel="endFrameResize"
            @lostpointercapture="endFrameResize"
            @dblclick.prevent="resetFramePadding('link', frame.linkId)"
            @keydown.left.prevent="nudgeFramePadding('link', frame.linkId, 'left')"
            @keydown.right.prevent="nudgeFramePadding('link', frame.linkId, 'right')"
            @keydown.up.prevent="nudgeFramePadding('link', frame.linkId, 'top')"
            @keydown.down.prevent="nudgeFramePadding('link', frame.linkId, 'bottom')"
          />
        </div>
      </div>
      <svg
        v-if="!hiddenSide"
        class="unified-connectors"
        aria-hidden="true"
        focusable="false"
        width="100%"
        height="100%"
      >
        <path
          v-for="line in connectorPaths"
          :key="line.id"
          :d="line.d"
          :stroke="`var(--region-${line.tone})`"
          :class="{ 'is-active': isLineActive(line) }"
        />
      </svg>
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
</template>

<style scoped>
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
  font-size: 12px;
  font-weight: 600;
  letter-spacing: 0.02em;
}

.unified-toolbar-meta {
  min-width: 0;
  max-width: 260px;
  overflow: hidden;
  color: var(--muted);
  font-size: 11.5px;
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
  border-radius: 6px;
  background: transparent;
  color: var(--muted);
  font-size: 11.5px;
  cursor: pointer;
  transition: background-color var(--motion-hover, 160ms) var(--ease-out, ease), color var(--motion-hover, 160ms) var(--ease-out, ease);
}

.unified-tool-button:hover,
.unified-tool-button:focus-visible {
  background: var(--shell-strong);
  color: var(--ink);
}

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
  font-size: 11px;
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
  font-size: 11.5px;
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
  font-size: 15px;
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

.follow-chip {
  position: absolute;
  top: 6px;
  right: 10px;
  z-index: 20;
}

.follow-chip button {
  height: 24px;
  padding: 0 10px;
  border: 1px solid var(--line-strong);
  border-radius: 999px;
  background: var(--canvas);
  color: #5f666f;
  font-size: 11.5px;
  cursor: pointer;
  box-shadow: 0 2px 6px rgb(20 32 38 / 10%);
}

.follow-chip button:hover,
.follow-chip button:focus-visible {
  color: var(--accent);
  border-color: var(--accent-line);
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
  z-index: 3;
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
  touch-action: none;
  background: transparent;
  z-index: 4;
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

.unified-divider:hover::after,
.unified-divider:focus-visible::after,
.unified-panes.is-dragging .unified-divider::after {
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
  font-size: 11px;
  letter-spacing: 3px;
  writing-mode: vertical-rl;
}

.unified-connectors {
  position: absolute;
  inset: 0;
  z-index: 3;
  pointer-events: none;
  overflow: visible;
}

.unified-frames {
  position: absolute;
  inset: 0;
  z-index: 2;
  pointer-events: none;
}

.region-frame {
  position: absolute;
  border: 1px solid color-mix(in srgb, var(--frame-tone) 35%, transparent);
  border-radius: 10px;
  background: color-mix(in srgb, var(--frame-tone) 7%, transparent);
  pointer-events: none;
  transition: background-color var(--motion-hover, 160ms) var(--ease-out, ease), border-color var(--motion-hover, 160ms) var(--ease-out, ease);
}

.region-frame.is-dashed {
  border-style: dashed;
}

.region-frame.is-active {
  border-color: color-mix(in srgb, var(--frame-tone) 80%, transparent);
  background: color-mix(in srgb, var(--frame-tone) 9%, transparent);
}

.region-frame.is-clipped {
  border-radius: 0;
  border-left-color: transparent;
  border-right-color: transparent;
}

/* A frame carries its name inside the top-left corner, on the quiet band the
   top padding reserves, so labels never sit on a code line or a paragraph. */
.region-frame-tab {
  position: absolute;
  left: 8px;
  top: 4px;
  z-index: 1;
  max-width: calc(100% - 20px);
  display: inline-flex;
  align-items: baseline;
  gap: 6px;
  padding: 0;
  overflow: hidden;
  border: 0;
  border-radius: 0;
  background: transparent;
  color: color-mix(in srgb, var(--frame-tone) 82%, var(--ink));
  font-size: 11.5px;
  font-weight: 500;
  line-height: 1;
  white-space: nowrap;
  cursor: pointer;
  pointer-events: auto;
  box-shadow: none;
  transition: opacity var(--motion-hover, 160ms) var(--ease-out, ease);
}

/* A name whose band is occupied by another frame's content stays quiet. */
.region-frame.is-label-muted .region-frame-tab {
  opacity: 0;
}

.region-frame.is-label-muted .region-frame-tab:hover,
.region-frame.is-label-muted .region-frame-tab:focus-visible,
.region-frame.is-label-muted.is-active .region-frame-tab {
  opacity: 1;
}

/* A label that would cover text never reappears on hover, focus or selection. */
.region-frame.is-label-blocked .region-frame-tab,
.region-frame.is-label-blocked .region-frame-tab:hover,
.region-frame.is-label-blocked .region-frame-tab:focus-visible,
.region-frame.is-label-blocked.is-active .region-frame-tab {
  opacity: 0;
  pointer-events: none;
}

.region-frame-tab:hover,
.region-frame-tab:focus-visible {
  color: var(--frame-tone);
  text-decoration: underline;
  text-underline-offset: 2px;
}

.region-frame-label {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}

.region-frame-range {
  flex: none;
  color: var(--ink-2, var(--muted));
  font: 11px var(--mono);
  font-weight: 400;
}

.region-frame-handle {
  position: absolute;
  width: 6px;
  height: 6px;
  padding: 0;
  border: 0;
  border-radius: 50%;
  background: var(--frame-tone);
  opacity: 0;
  pointer-events: none;
  z-index: 1;
  transition: opacity var(--motion-hover, 160ms) var(--ease-out, ease);
}

.region-frame.is-active .region-frame-handle,
.region-frame:hover .region-frame-handle {
  opacity: 1;
  pointer-events: auto;
}

.region-frame-handle.is-nw { left: -3px; top: -3px; cursor: nwse-resize; }
.region-frame-handle.is-ne { right: -3px; top: -3px; cursor: nesw-resize; }
.region-frame-handle.is-sw { left: -3px; bottom: -3px; cursor: nesw-resize; }
.region-frame-handle.is-se { right: -3px; bottom: -3px; cursor: nwse-resize; }

.region-frame-handle:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
  opacity: 1;
}

@media (prefers-reduced-motion: reduce) {
  .region-frame {
    transition: none;
  }
}

.unified-connectors path {
  fill: none;
  stroke-width: 1.5;
  opacity: 0.35;
  vector-effect: non-scaling-stroke;
}

.unified-connectors path.is-active {
  stroke-width: 1.5;
  opacity: 1;
}

.unified-edge-stack {
  position: absolute;
  left: 50%;
  z-index: 6;
  display: flex;
  flex-direction: column;
  gap: 3px;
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
  width: 20px;
  height: 20px;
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
  width: auto;
  min-width: 20px;
  gap: 3px;
  padding: 0 5px;
}

.unified-edge-hint.has-count .unified-edge-dot {
  position: static;
}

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
  color: var(--muted);
  font: 11px/1 var(--sans);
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
  border-radius: 10px;
  background: var(--canvas);
  box-shadow: var(--shadow-popover, 0 16px 40px rgb(20 32 38 / 16%));
}

.unified-hint-picker-title {
  margin: 0 0 4px;
  padding: 0 4px;
  color: var(--muted);
  font-size: 11px;
  line-height: 1.5;
}

.unified-hint-target {
  display: grid;
  gap: 1px;
  padding: 6px 8px;
  border: 0;
  border-radius: 6px;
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
  font-size: 12px;
  font-weight: 550;
}

.unified-hint-target-meta {
  color: var(--muted);
  font-size: 11px;
}

@media (prefers-reduced-motion: no-preference) {
  .unified-connectors path {
    transition: opacity var(--motion-hover, 160ms) var(--ease-out, ease), stroke-width var(--motion-hover, 160ms) var(--ease-out, ease);
  }
}
</style>
