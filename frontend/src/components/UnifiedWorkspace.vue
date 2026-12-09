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
import { formulaOwnerIds } from "../lib/theoryMarks";
import type { TheoryLink, TheoryLinksView } from "../lib/types";
import SourcePanel from "../panels/SourcePanel.vue";
import TheoryPanel from "../panels/TheoryPanel.vue";

import {
  CODE_MIN_WIDTH,
  CONNECTOR_RAIL_WIDTH as RAIL_WIDTH,
  READING_SPLIT_MIN_WIDTH,
  THEORY_TARGET_WIDTH,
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
    availableWidth.value < READING_SPLIT_MIN_WIDTH,
);
// Focus and explicit navigation can temporarily choose the visible pane during fallback.
const paneOverride = ref<WorkMode | null>(null);
const visiblePane = computed(() => paneOverride.value ?? workMode.mode.value);
const hiddenSide = computed<"left" | "right" | null>(() => {
  if (constrained.value) {
    return visiblePane.value === "theory" ? "right" : "left";
  }
  return collapsedSide.value;
});
const effectiveRatio = computed(() => {
  const content = Math.max(0, availableWidth.value - RAIL_WIDTH);
  const preferred = clamp(dragRatio.value ?? ratio.value);
  if (!content) {
    return preferred;
  }
  if (constrained.value) {
    return preferred;
  }
  const upper = 1 - CODE_MIN_WIDTH / content;
  const lower = Math.min(THEORY_TARGET_WIDTH / content, upper);
  return Math.min(upper, Math.max(lower, preferred));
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
  return {
    gridTemplateColumns: `minmax(0, ${preview}fr) ${RAIL_WIDTH}px minmax(${CODE_MIN_WIDTH}px, ${1 - preview}fr)`,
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
const connectorLinks = computed<ConnectorLink[]>(() => {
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
    if (!located || located.status === "stale") {
      return [];
    }
    return [{
      id: link.id,
      regionId: region.id,
      tone: regionTone(region.id, region.color),
      codePath: link.code.path,
      start: located.start,
      end: located.end,
      active: false,
    }];
  });
});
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

interface EdgeHintView {
  id: string;
  side: EdgeSide;
  kind: "theory" | "code";
  tone: number;
  regionIds: string[];
  linkIds: string[];
  title: string;
}

function regionLabel(id: string): string {
  return regionsById.value.get(id)?.label?.trim() || "未命名区域";
}

function linkLabel(id: string): string {
  const link = linksById.value.get(id);
  return link ? `${basename(link.code.path)}:${link.code.start}` : "关联代码";
}

const edgeHints = computed<EdgeHintView[]>(() => {
  const views: EdgeHintView[] = [];
  for (const hint of connectorTheoryHints.value) {
    const where = hint.side === "above" ? "视口上方" : "视口下方";
    const labels = hint.regionIds.slice(0, 3).map(regionLabel);
    views.push({
      id: `theory-${hint.side}`,
      side: hint.side,
      kind: "theory",
      tone: hint.tone,
      regionIds: hint.regionIds,
      linkIds: [],
      title: `${where}还有 ${hint.regionIds.length} 个原理区域：${labels.join("、")}${hint.regionIds.length > 3 ? " 等" : ""}。点击定位。`,
    });
  }
  for (const hint of connectorCodeHints.value) {
    const where = hint.side === "above" ? "视口上方" : "视口下方";
    const labels = hint.linkIds.slice(0, 3).map(linkLabel);
    views.push({
      id: `code-${hint.side}`,
      side: hint.side,
      kind: "code",
      tone: hint.tone,
      regionIds: [],
      linkIds: hint.linkIds,
      title: `${where}还有 ${hint.linkIds.length} 条代码关联：${labels.join("、")}${hint.linkIds.length > 3 ? " 等" : ""}。点击定位。`,
    });
  }
  return views;
});
const aboveHints = computed(() => edgeHints.value.filter((hint) => hint.side === "above"));
const belowHints = computed(() => edgeHints.value.filter((hint) => hint.side === "below"));
const otherFileHint = computed(() => {
  const links = otherFileLinks.value;
  const first = links[0];
  if (!first) {
    return null;
  }
  const paths = [...new Set(links.map((link) => basename(link.path)))];
  return {
    count: links.length,
    tone: first.tone,
    link: first,
    title: `${links.length} 条关联在其他文件：${paths.slice(0, 3).join("、")}${paths.length > 3 ? " 等" : ""}。点击打开第一条关联。`,
  };
});

function revealCodeTarget(path: string, start: number, regionId: string) {
  workspace.selectCode(path);
  followTarget.value = { regionId, path, start };
  void nextTick(scheduleConnectors);
}

function focusTheoryHint(hint: EdgeHintView) {
  const regionId = hint.regionIds[0];
  if (!regionId) {
    return;
  }
  window.dispatchEvent(
    new CustomEvent("heron-focus-region", {
      detail: { path: workspace.state.theoryPath, regionId },
    }),
  );
  scheduleConnectors();
}

function focusCodeHint(hint: EdgeHintView) {
  const id = hint.linkIds[0];
  const link = connectorLinks.value.find((candidate) => candidate.id === id);
  if (link) {
    revealCodeTarget(link.codePath, link.start, link.regionId);
  }
}

function focusEdgeHint(hint: EdgeHintView) {
  if (hint.kind === "theory") {
    focusTheoryHint(hint);
  } else {
    focusCodeHint(hint);
  }
}

function focusOtherFile() {
  const hint = otherFileHint.value;
  if (hint) {
    revealCodeTarget(hint.link.path, hint.link.start, hint.link.regionId);
  }
}

function onTheoryPointerOver(event: PointerEvent) {
  const target = event.target;
  if (!(target instanceof Element)) {
    return;
  }
  hoveredMark = target.closest<HTMLElement>(".theory-region-mark[data-region-id]");
  refreshTheoryHover();
}

function refreshTheoryHover() {
  if (hoveredMark && theoryPane.value?.contains(hoveredMark)) {
    hoveredRegionIds.value = new Set(markOwnerIds(hoveredMark));
  } else {
    onTheoryPointerLeave();
  }
}

function onTheoryPointerLeave() {
  hoveredMark = null;
  hoveredRegionIds.value = new Set();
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
  return line.active || (active >= line.start && active <= line.end);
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
}

function updateConnectors() {
  const pane = panes.value;
  const theory = theoryPane.value;
  const code = codePane.value;
  const source = sourcePane.value;
  if (
    !pane || !theory || !code || !source ||
    hiddenSide.value ||
    connectorLinks.value.length === 0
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
  if (railRight <= railLeft || viewport.height <= 0) {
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

  const regionAnchors = new Map<string, AnchorPoint | null>();
  for (const region of currentRegions.value) {
    regionAnchors.set(
      region.id,
      pickRegionAnchor(fragmentMap.get(region.id) ?? [], viewport, railLeft - 2),
    );
  }

  const codeAnchors = new Map<string, AnchorPoint | null>();
  for (const link of connectorLinks.value) {
    const line = typeof source.getLineAnchor === "function"
      ? source.getLineAnchor(link.start)
      : null;
    if (!line) {
      codeAnchors.set(link.id, null);
      continue;
    }
    const codeX = Math.max(
      codeRect.left + 6,
      Math.min(codeRect.left + line.left, codeRect.right - 2),
    );
    const anchor = codeAnchor(line, codeX);
    codeAnchors.set(link.id, { ...anchor, y: anchor.y - panesRect.top });
  }

  const plan = planConnectors(
    connectorLinks.value,
    regionAnchors,
    codeAnchors,
    railLeft,
    railRight,
  );
  connectorPaths.value = plan.paths;
  connectorTheoryHints.value = plan.theoryHints;
  connectorCodeHints.value = plan.codeHints;
}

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

onMounted(() => {
  const saved = window.localStorage.getItem(storage.mode);
  if (saved === "theory" || saved === "code") {
    workMode.set(saved);
  }
  void loadLinks();
  window.addEventListener("heron-links-changed", loadLinks);
  window.addEventListener("heron-focus-region", revealTheoryPane);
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
  window.removeEventListener("heron-reading-reset", resetReadingPreferences);
  theoryPane.value?.removeEventListener("scroll", onTheoryViewportScroll, true);
  window.removeEventListener("resize", scheduleConnectors);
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
  <div class="unified-workspace">
    <header class="unified-toolbar" role="toolbar" aria-label="理论/代码分栏">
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
        v-if="!constrained"
        type="button"
        class="unified-tool-button"
        :aria-expanded="collapsedSide !== 'left'"
        aria-controls="unified-theory-pane"
        :aria-label="collapsedSide === 'left' ? '在分栏工具栏展开理论窗格' : '收起理论窗格'"
        :title="collapsedSide === 'left' ? '在分栏工具栏展开理论窗格' : '收起理论窗格'"
        @click="togglePane('left')"
      >{{ collapsedSide === "left" ? "展开理论" : "收起理论" }}</button>
      <button
        v-if="!constrained"
        type="button"
        class="unified-tool-button"
        :aria-expanded="collapsedSide !== 'right'"
        aria-controls="unified-code-pane"
        :aria-label="collapsedSide === 'right' ? '在分栏工具栏展开代码窗格' : '收起代码窗格'"
        :title="collapsedSide === 'right' ? '在分栏工具栏展开代码窗格' : '收起代码窗格'"
        @click="togglePane('right')"
      >{{ collapsedSide === "right" ? "展开代码" : "收起代码" }}</button>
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
        拖动中间分隔条调整宽度；拖到边缘可收起一侧，也可用上方按钮收起或展开。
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
        aria-label="理论文档"
        @pointerover="onTheoryPointerOver"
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
        <TheoryPanel />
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
            :aria-label="hint.title"
            :title="hint.title"
            @click="focusEdgeHint(hint)"
          >
            <svg aria-hidden="true" width="10" height="10" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.5">
              <path d="M2 8L6 4L10 8" />
            </svg>
            <span
              class="unified-edge-dot"
              :style="{ background: `var(--region-${hint.tone})` }"
            />
          </button>
          <button
            v-if="otherFileHint"
            type="button"
            class="unified-edge-hint is-file"
            :aria-label="otherFileHint.title"
            :title="otherFileHint.title"
            @click="focusOtherFile"
          >
            <svg aria-hidden="true" width="10" height="10" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.4">
              <path d="M3 1.5h4l2 2v7H3z" />
              <path d="M7 1.5v2h2" />
            </svg>
            <span
              class="unified-edge-dot"
              :style="{ background: `var(--region-${otherFileHint.tone})` }"
            />
          </button>
        </div>
        <div v-if="belowHints.length" class="unified-edge-stack is-bottom">
          <button
            v-for="hint in belowHints"
            :key="hint.id"
            type="button"
            class="unified-edge-hint"
            :aria-label="hint.title"
            :title="hint.title"
            @click="focusEdgeHint(hint)"
          >
            <svg aria-hidden="true" width="10" height="10" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.5">
              <path d="M2 4L6 8L10 4" />
            </svg>
            <span
              class="unified-edge-dot"
              :style="{ background: `var(--region-${hint.tone})` }"
            />
          </button>
        </div>
      </div>
      <section
        id="unified-code-pane"
        v-show="hiddenSide !== 'right'"
        ref="codePane"
        class="unified-pane"
        aria-label="源代码"
        @wheel.passive="pauseFollowing"
        @pointerdown="pauseFollowing"
      >
        <SourcePanel
          ref="sourcePane"
          embedded
          :reveal-target="followTarget"
          @scroll="scheduleConnectors"
        />
      </section>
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
          :class="{ 'is-active': isLineActive(line) || hoveredRegionIds.has(line.regionId) }"
        />
      </svg>
    </div>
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
  gap: 6px;
  padding: 4px 8px;
  min-height: 32px;
  border-bottom: 1px solid var(--line);
  background: var(--canvas);
  flex: 0 0 auto;
}

.unified-toolbar-label {
  color: var(--ink);
  font-size: 11.5px;
  font-weight: 600;
  letter-spacing: 0.4px;
}

.unified-toolbar-meta {
  min-width: 0;
  max-width: 260px;
  overflow: hidden;
  color: #5f666f;
  font-size: 11px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.unified-toolbar-spacer {
  flex: 1;
}

.unified-tool-button {
  height: 22px;
  padding: 0 8px;
  border: 1px solid var(--line-strong);
  border-radius: 5px;
  background: var(--canvas);
  color: #5f666f;
  font-size: 11px;
  cursor: pointer;
}

.unified-tool-button:hover,
.unified-tool-button:focus-visible {
  border-color: var(--accent-line);
  color: var(--accent);
}

.unified-tool-help {
  width: 22px;
  padding: 0;
  font-weight: 600;
}

.unified-view-switch {
  display: inline-flex;
  height: 22px;
  overflow: hidden;
  border: 1px solid var(--line-strong);
  border-radius: 5px;
  background: var(--canvas);
}

.unified-view-switch button {
  min-width: 44px;
  padding: 0 9px;
  border: 0;
  background: transparent;
  color: var(--muted);
  font-size: 11px;
  cursor: pointer;
}

.unified-view-switch button + button {
  border-left: 1px solid var(--line);
}

.unified-view-switch button:hover,
.unified-view-switch button:focus-visible {
  color: var(--accent);
}

.unified-view-switch button[aria-pressed="true"] {
  background: var(--accent-soft);
  color: var(--accent);
  font-weight: 600;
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
  border-left: 1px solid var(--line);
  border-right: 1px solid var(--line);
  z-index: 3;
}

.unified-divider {
  position: absolute;
  top: 0;
  bottom: 0;
  left: 50%;
  width: 7px;
  margin-left: -3.5px;
  cursor: col-resize;
  touch-action: none;
  background: transparent;
  z-index: 4;
}

.unified-divider::after {
  content: "";
  position: absolute;
  left: 3px;
  top: 42%;
  width: 1px;
  height: 16%;
  background: var(--line-strong);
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
  background: var(--accent);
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
  z-index: 2;
  pointer-events: none;
  overflow: visible;
}

.unified-connectors path {
  fill: none;
  stroke-width: 1.25;
  opacity: 0.42;
  vector-effect: non-scaling-stroke;
}

.unified-connectors path.is-active {
  stroke-width: 2;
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

.unified-edge-dot {
  position: absolute;
  right: 2px;
  bottom: 2px;
  width: 5px;
  height: 5px;
  border-radius: 50%;
}

@media (prefers-reduced-motion: no-preference) {
  .unified-connectors path {
    transition: opacity 120ms ease, stroke-width 120ms ease;
  }
}
</style>
