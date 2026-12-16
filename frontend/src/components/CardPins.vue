<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import type { TheoryRegion, TheoryLink, SourceFolder } from "../lib/types";
import { displaySource } from "../lib/sourceFolders";
import { markIds } from "../lib/theoryMarks";
import { paperMarkBounds } from "../lib/paperMarkBounds";
import { measureArea } from "../lib/blockDrawing";
import { regionTone } from "../lib/regionColors";
import { layoutNotes, type InsetNote } from "../lib/marginNotes";
import { noteBox, noteShift, validNoteLayout, type NoteLayout } from "../lib/noteLayout";
import {
  FREE_STICKY_LIMIT, readFreeStickies, readStickyPositions,
  type FreeSticky, type StickyPane, type StickyPosition,
} from "../lib/stickyNotes";

const props = defineProps<{
  reader: HTMLElement | null;
  regions: TheoryRegion[];
  links: TheoryLink[];
  sourceFolders?: SourceFolder[];
  sessionKey?: string;
  hidden?: boolean;
}>();
const emit = defineEmits<{ select: [id: string]; locate: [region: TheoryRegion]; edit: [region: TheoryRegion]; remark: [id:string]; code: [link: TheoryLink] }>();
const layer = ref<HTMLElement | null>(null);
const openId = ref("");
const dock = ref<HTMLElement>();
const fixed = ref<string[]>([]);
const selected = ref("");
const height = ref(112);
const compact = ref(false);
const minimized = ref(false);
const together = ref<string[]>([]);
const drag = ref<{y:number;start:number;pointer:number}>();
const pinned = computed(() => fixed.value.flatMap(id => cards.value.get(id) ?? []));
const note = computed(() => pinned.value.find(c=>c.id === selected.value) ?? pinned.value[0]);
const panelWidth = ref(0);
const marginWidth = ref(246);
const marginMode = ref(false);
const hiddenDock = ref(false);
const available = computed(() => panelWidth.value >= 790);
const margin = computed(() => marginMode.value && available.value && !minimized.value && !hiddenDock.value &&
  !props.hidden && pinned.value.length ? Math.min(marginWidth.value, panelWidth.value - 548) : 0);
function changePlacement(side: boolean, id?: string) {
  if (id && !fixed.value.includes(id)) fixed.value.push(id);
  if (id) selected.value = id;
  marginMode.value = side;
  hiddenDock.value = minimized.value = false;
  show("");
  remember();
}
function foldDock() {
  hiddenDock.value = true;
  show("");
  remember();
}
// Match the central divider: the grip follows the pointer. The page
// keeps its readable width throughout the drag and fits once on release.
const marginDrag = ref<{ x:number; start:number; pointer:number; width:number; grip:HTMLElement }>();
const fitMargin = (width: number) => Math.max(218, Math.min(358, panelWidth.value - 548, width));
function nudgeMargin(delta: number) {
  if (marginDrag.value) return;
  marginWidth.value = fitMargin(margin.value + delta);
  remember();
}
function beginMargin(event:PointerEvent) {
  if (event.button !== 0 || !margin.value || marginDrag.value) return;
  const grip = event.currentTarget as HTMLElement;
  grip.setPointerCapture(event.pointerId);
  marginDrag.value = { x:event.clientX, start:margin.value, pointer:event.pointerId, width:margin.value, grip };
  window.addEventListener("keydown", cancelMarginOnEscape, true);
  window.addEventListener("blur", cancelMargin);
  window.addEventListener("resize", cancelMargin);
}
function slideMargin(event:PointerEvent) {
  const item = marginDrag.value;
  if (item && item.pointer === event.pointerId) item.width = fitMargin(item.start + event.clientX - item.x);
}
function cancelMarginOnEscape(event: KeyboardEvent) {
  if (event.key !== "Escape" || event.isComposing) return;
  event.preventDefault();
  event.stopPropagation();
  cancelMargin();
}
function cancelMargin() {
  const item = marginDrag.value;
  if (!item) return;
  marginDrag.value = undefined;
  window.removeEventListener("keydown", cancelMarginOnEscape, true);
  window.removeEventListener("blur", cancelMargin);
  window.removeEventListener("resize", cancelMargin);
  if (item.grip.hasPointerCapture?.(item.pointer)) item.grip.releasePointerCapture(item.pointer);
}
function endMargin(event: PointerEvent) {
  const item = marginDrag.value;
  if (!item || item.pointer !== event.pointerId) return;
  cancelMargin();
  if (event.type !== "pointerup" || event.clientX === item.x) return;
  marginWidth.value = fitMargin(item.start + event.clientX - item.x);
  remember();
}
watch([margin, () => props.sessionKey], cancelMargin);
const pageHeight = ref(0);
const popup = ref<HTMLElement>();
const placements = ref(new Map<string, NoteLayout>());
const area = computed(() => ({
  width:panelWidth.value, height:pageHeight.value, margin:margin.value, y:active.value?.y ?? 0,
}));
const adjusted = computed(() => {
  const pos = placements.value.get(openId.value);
  return pos ? noteBox(pos, area.value) : null;
});
const popupStyle = computed(() => {
  const box = adjusted.value;
  if (box) return { left:box.left+"px",top:box.top+"px",width:box.width+"px",height:box.height+"px",maxHeight:box.height+"px" };
  const {y,height} = area.value;
  if (y > 190 && y+270 > height) return { bottom:"calc(100% - "+(y-8)+"px)",maxHeight:Math.min(300,y-12)+"px" };
  return { top:y+24+"px",maxHeight:Math.min(300,Math.max(1,height-y-30))+"px" };
});
type Motion = "move" | "size";
const pointer = ref<{id:string; mode:Motion; x:number; y:number; pointer:number; initial:NoteLayout; before?:NoteLayout}>();
function initialLayout() {
  if (!popup.value || !active.value) return;
  const el = popup.value;
  return { x:el.offsetLeft-margin.value, offset:el.offsetTop-active.value.y, width:el.offsetWidth, height:el.offsetHeight };
}
function beginPopup(event: PointerEvent, mode: Motion) {
  const initial = initialLayout();
  if (!initial || event.button !== 0 || pointer.value) return;
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
  pointer.value={id:openId.value,mode,x:event.clientX,y:event.clientY,pointer:event.pointerId,initial,before:placements.value.get(openId.value)};
}
function slidePopup(event:PointerEvent) {
  const drag = pointer.value;
  if (!drag || drag.id !== openId.value || drag.pointer !== event.pointerId) return;
  const dx = event.clientX-drag.x, dy=event.clientY-drag.y;
  placements.value.set(drag.id,noteShift(drag.initial,area.value,drag.mode,dx,dy));
}
function endPopup(cancel = false) {
  const drag = pointer.value;
  if (!drag) return;
  if (cancel) {
    if (drag.before) placements.value.set(drag.id,drag.before);
    else placements.value.delete(drag.id);
  }
  pointer.value=undefined;
  remember();
}
function resetPopup() {
  placements.value.delete(openId.value);
  remember();
}
function arrowPopup(event:KeyboardEvent,mode:Motion) {
  const initial=initialLayout();
  if (event.key === "Home") { event.preventDefault(); resetPopup(); return; }
  if (!initial || !["ArrowUp","ArrowDown","ArrowLeft","ArrowRight"].includes(event.key)) return;
  event.preventDefault();
  const step=event.shiftKey ? 24 : 8;
  const dx = event.key === "ArrowLeft" ? -step : event.key === "ArrowRight" ? step : 0;
  const dy = event.key === "ArrowUp" ? -step : event.key === "ArrowDown" ? step : 0;
  placements.value.set(openId.value,noteShift(initial,area.value,mode,dx,dy));
  remember();
}
let floatingEdit = "";
const stickies = shallowRef(new Map<string, StickyPosition>());
const freeStickies = shallowRef<FreeSticky[]>([]);
const editingFreeId = ref<string | null>(null);
const freeDraft = ref("");
const dragId = ref<string | null>(null);
const dragPreview = ref<{
  key: string; kind: "note" | "free"; title: string; text: string; tone: string;
  width: number; left: number; top: number; valid: boolean;
} | null>(null);
const stickyHostAvailable = ref(typeof document !== "undefined" && !!document.getElementById("heron-sticky-layer"));
interface StickyPaneView { left: number; top: number; width: number; height: number }
const stickyLayout = ref<{ paper: StickyPaneView | null; code: StickyPaneView | null }>({ paper: null, code: null });
interface StickyScrollPane { el: HTMLElement; rect: DOMRect; view: StickyPaneView }
interface StickyGeometry { host: HTMLElement; hostRect: DOMRect; paper: StickyScrollPane | null; code: StickyScrollPane | null }
let stickyGeometry: StickyGeometry | null = null;
let codeScrollObserver: MutationObserver | undefined;
let observedCodeContent: HTMLElement | null = null;
let placingSticky = false;
let noteDrag: NoteDragState | undefined;
let dragFrame = 0;
let suppressClick = "";
let suppressTimer = 0;
let swallowStickyClick = false;
let swallowTimer = 0;
interface NoteDragState {
  key: string; kind: "note" | "free"; pointerId: number; capture: HTMLElement | null;
  startX: number; startY: number; offsetX: number; offsetY: number;
  lastX: number; lastY: number; width: number; height: number;
  title: string; text: string; tone: string; moved: boolean;
}
watch(() => props.sessionKey, (key) => {
  cancelNoteDrag();
  cancelFreePlacement();
  openId.value="";
  together.value=[];
  floatingEdit = "";
  editingFreeId.value = null;
  freeDraft.value = "";
  let saved;
  try { saved=key && JSON.parse(localStorage.getItem("heron.notes:"+key) ?? "null"); } catch { /* defaults */ }
  stickies.value = readStickyPositions(saved?.stickies);
  freeStickies.value = readFreeStickies(saved?.freeStickies);
  pointer.value = undefined;
  placements.value = new Map();
  if (Array.isArray(saved?.placements)) {
    for (const entry of saved.placements) {
      if (Array.isArray(entry) && typeof entry[0] === "string" && validNoteLayout(entry[1])) {
        placements.value.set(entry[0],entry[1]);
      }
    }
  }
  fixed.value=Array.isArray(saved?.fixed) ? saved.fixed.filter((id:unknown)=>typeof id==="string") : [];
  selected.value=typeof saved?.selected==="string" ? saved.selected : "";
  height.value=Number.isFinite(saved?.height) ? Math.max(96,Math.min(saved.height,480)) : 112;
  minimized.value=saved?.minimized===true;
  marginMode.value=saved?.margin===true;
  hiddenDock.value=saved?.hiddenDock===true;
  marginWidth.value=Number.isFinite(saved?.width) ? Math.max(218,Math.min(saved.width,358)) : 246;
},{immediate:true});
function remember() {
  if (!props.sessionKey) return;
  const data={fixed:fixed.value,selected:selected.value,height:height.value,minimized:minimized.value,
    margin:marginMode.value,width:marginWidth.value,hiddenDock:hiddenDock.value,placements:[...placements.value],
    stickies:[...stickies.value],freeStickies:freeStickies.value};
  try { localStorage.setItem("heron.notes:"+props.sessionKey,JSON.stringify(data)); } catch { /* session only */ }
}
function togglePin(id:string) {
  if (fixed.value.includes(id)) fixed.value=fixed.value.filter(value=>value!==id);
  else { fixed.value.push(id); selected.value=id; minimized.value=hiddenDock.value=false; }
  show("");
  remember();
  void nextTick(schedule);
}
function resize(next:number) {
  const max=(layer.value?.clientHeight ?? 600)*.45;
  height.value=Math.max(96,Math.min(next,max,480));
  schedule();
}
function beginDrag(event:PointerEvent) {
  if (event.button!==0) return;
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
  drag.value={y:event.clientY,start:dock.value?.offsetHeight ?? height.value,pointer:event.pointerId};
}
function stretch(event:PointerEvent) {
  if (drag.value?.pointer===event.pointerId) resize(drag.value.start+drag.value.y-event.clientY);
}
function stopDrag() { drag.value=undefined;remember(); }
// The title is a preview only. Visiting a marker must not select a block
// or navigate either pane. Click or Enter opens the actual note.
const previewId = ref("");
const previewPin = computed(() => !openId.value && !props.hidden && previewId.value
  ? pins.value.find(pin => pin.id === previewId.value) : undefined);
let previewTimer: number | undefined;

function hidePreview() {
  window.clearTimeout(previewTimer);
  previewTimer = undefined;
  previewId.value = "";
}

function previewTitle(id: string, event: PointerEvent | FocusEvent) {
  hidePreview();
  if (openId.value || props.hidden) return;
  if (event.type === "focus") {
    if ((event.currentTarget as HTMLElement).matches(":focus-visible")) previewId.value = id;
    return;
  }
  if ((event as PointerEvent).pointerType === "touch") return;
  previewTimer = window.setTimeout(() => { previewId.value = id; }, 280);
}

function dismissPreview(event: KeyboardEvent) {
  if (event.key === "Escape") hidePreview();
}

function closeCard() {
  const origin = layer.value?.querySelector<HTMLElement>(".note-pin[aria-expanded=true]");
  endPopup(true);
  show("");
  origin?.focus({ preventScroll: true });
  hidePreview();
}

function choosePin(ids: string[], event: MouseEvent) {
  hidePreview();
  if (ids.includes(openId.value)) { show(""); return; }
  together.value = ids;
  show(ids[0]);
  if (event.detail === 0) void nextTick(() => {
    popup.value?.querySelector<HTMLElement>(".note-content")?.focus({ preventScroll: true });
  });
}
const pins = ref<{ id: string; ids:string[]; y: number; page: number }[]>([]);
const cards = computed(() => new Map(props.regions.map(region => [region.id, region])));
// Layout-only keys. Editing a connection's note must never overwrite the card.
const linkNotes = computed(() => {
  const notes = new Map<string,TheoryLink>();
  for (const link of props.links) {
    if (link.regionId && !link.muted && link.note.trim() && cards.value.has(link.regionId)) {
      notes.set("link-note:"+link.id,link);
    }
  }
  return notes;
});
const inlineSources = computed(() => {
  const sources=new Map(cards.value);
  for (const [id,link] of linkNotes.value) {
    const owner=cards.value.get(link.regionId!);
    if (owner) sources.set(id,{...owner,id,summary:link.note,
      label:"L"+link.code.start+" · "+(link.code.symbol || link.code.path.split("/").pop())});
  }
  return sources;
});
const insets = ref<InsetNote[]>([]);
const overflow = ref<string[]>([]);
const foot = ref<HTMLElement>();
function inlineCard(id:string) {
  const card = inlineSources.value.get(id);
  return card && card.id !== openId.value ? card : undefined;
}
function inlineTitle(card:TheoryRegion,width:number) {
  const label=card.label.replace(/^第\s*\d+\s*页\s*·\s*/,"");
  const link=linkNotes.value.get(card.id);
  const code=link?.code;
  const symbol=card.theory.start.text.trim();
  if (code?.startColumn && code.endColumn && code.start===code.end && symbol &&
      !/\s/.test(symbol) && [...symbol].length<=5) return symbol+" · L"+code.start;
  const short=label.match(/^(?:L\d+|(?:算法|公式|表|图)\s*[\d.]+)/)?.[0];
  return width<(link?100:112) && short ? short : label;
}
function freeTone(note: FreeSticky) {
  return `var(--region-${Math.abs(note.color) % 5})`;
}
interface StickyExistingItem {
  key: string; card: TheoryRegion; title: string; tone: string; pos: StickyPosition; hasMore: boolean;
}
const stickyExisting = computed<StickyExistingItem[]>(() => {
  const list: StickyExistingItem[] = [];
  for (const [key, pos] of stickies.value) {
    const card = inlineSources.value.get(key);
    if (!card) continue;
    const link = linkNotes.value.get(key);
    list.push({
      key, card, pos,
      title: inlineTitle(card, pos.width),
      tone: `var(--region-${regionTone(link?.regionId ?? key, card.color)})`,
      hasMore: !linkNotes.value.has(key),
    });
  }
  return list;
});
const stickyPaperNotes = computed(() => stickyExisting.value.filter(note => note.pos.pane === "paper"));
const stickyCodeNotes = computed(() => stickyExisting.value.filter(note => note.pos.pane === "code"));
const stickyPaperFree = computed(() => freeStickies.value.filter(note => note.pane === "paper"));
const stickyCodeFree = computed(() => freeStickies.value.filter(note => note.pane === "code"));
function stickyPaneStyle(view: StickyPaneView) {
  return { left: view.left + "px", top: view.top + "px", width: view.width + "px", height: view.height + "px" };
}
function stickyNoteStyle(note: StickyExistingItem) {
  return {
    "--note-tone": note.tone,
    "--note-lines": 6,
    left: note.pos.x + "px",
    top: note.pos.y + "px",
    width: note.pos.width + "px",
  };
}
function freeNoteStyle(note: FreeSticky) {
  return {
    "--note-tone": freeTone(note),
    "--note-lines": 6,
    left: note.x + "px",
    top: note.y + "px",
    width: note.width + "px",
  };
}
const inlineNotes = computed(() => insets.value.flatMap(({id,box,clip}) => {
  const card = inlineCard(id);
  if (!card) return [];
  return [{card, title:inlineTitle(card,box.right-box.left), inline:!!box.inline, style:{
    "--note-tone":"var(--region-"+regionTone(linkNotes.value.get(card.id)?.regionId ?? card.id,card.color)+")",
    "--note-lines":box.lines,
    top:box.top+"px", left:box.left+"px", width:(box.right-box.left)+"px",
    maxHeight:(box.bottom-box.top)+"px",
    clipPath:clip,
  }}];
}));
const below = computed(() => overflow.value.flatMap(id => inlineSources.value.get(id) ?? []));
const displayed = computed(()=>new Set(inlineNotes.value.map(n=>n.card.id)));
function editInline(card:TheoryRegion) {
  floatingEdit = "";
  show("");
  const link=linkNotes.value.get(card.id);
  if (link) emit("remark",link.id);
  else emit("edit",card);
}
function showSaved(id:string) {
  const reopen = floatingEdit === id;
  floatingEdit = "";
  show(reopen ? id : "");
}
const current = computed(() => cards.value.get(openId.value));
const active = computed(() => pins.value.find(pin => pin.ids.includes(openId.value)));
const targets = computed(() => props.links.filter(link => link.regionId === openId.value && !link.muted));
const clamp = (value: number, min: number, max: number) => Math.max(min, Math.min(value, max));
function stickyContentElement(pane: StickyPane) {
  return stickyHostElement()?.querySelector<HTMLElement>(`.sticky-content[data-pane="${pane}"]`) ?? null;
}
function stickyHostElement() {
  return document.getElementById("heron-sticky-layer") ?? layer.value;
}
function findCodeScroller() {
  const pane = document.querySelector<HTMLElement>("#unified-code-pane");
  if (!pane) return null;
  const scrollers = Array.from(pane.querySelectorAll<HTMLElement>(".monaco-editor .monaco-scrollable-element"));
  return scrollers.find(element => element.classList.contains("editor-scrollable")) ??
    scrollers.find(element => element.clientHeight > 80) ?? null;
}
function codeLinesContent() {
  return document.querySelector<HTMLElement>("#unified-code-pane .monaco-editor .lines-content");
}
function codeScrollOffset() {
  const lines = codeLinesContent();
  if (lines) {
    const left = parseFloat(lines.style.left);
    const top = parseFloat(lines.style.top);
    return { left: Number.isFinite(left) ? -left : 0, top: Number.isFinite(top) ? -top : 0 };
  }
  const scroller = findCodeScroller();
  return { left: scroller?.scrollLeft ?? 0, top: scroller?.scrollTop ?? 0 };
}
function paneScroll(pane: StickyPane, info: StickyScrollPane) {
  return pane === "code" ? codeScrollOffset() : { left: info.el.scrollLeft, top: info.el.scrollTop };
}
function syncCodeScroll() {
  if (!stickyLayout.value.code) return;
  const content = stickyContentElement("code");
  if (!content) return;
  const scroll = codeScrollOffset();
  content.style.transform = `translate(${-scroll.left}px, ${-scroll.top}px)`;
}
function observeCodeScroll() {
  const lines = stickyLayout.value.code ? codeLinesContent() : null;
  if (!lines) {
    codeScrollObserver?.disconnect();
    codeScrollObserver = undefined;
    observedCodeContent = null;
    return;
  }
  if (observedCodeContent === lines) return;
  codeScrollObserver?.disconnect();
  codeScrollObserver = new MutationObserver(syncCodeScroll);
  codeScrollObserver.observe(lines, { attributes: true, attributeFilter: ["style"] });
  observedCodeContent = lines;
}
function measureStickyGeometry(): StickyGeometry | null {
  const host = stickyHostElement();
  if (!host) return null;
  const hostRect = host.getBoundingClientRect();
  if (hostRect.width <= 0 || hostRect.height <= 0) return null;
  const viewOf = (element: HTMLElement): StickyPaneView => {
    const rect = element.getBoundingClientRect();
    return { left: rect.left - hostRect.left, top: rect.top - hostRect.top, width: rect.width, height: rect.height };
  };
  const paperElement = props.reader
    ? props.reader.querySelector<HTMLElement>(".pdf-reader") ?? props.reader
    : null;
  const paperRect = paperElement?.getBoundingClientRect();
  const codeElement = findCodeScroller();
  const codeRect = codeElement?.getBoundingClientRect();
  const paper = paperElement && paperRect && paperRect.width > 0 && paperRect.height > 0 &&
    getComputedStyle(paperElement).display !== "none"
    ? { el: paperElement, rect: paperRect, view: viewOf(paperElement) } : null;
  const code = codeElement && codeRect && codeRect.width > 0 && codeRect.height > 0 &&
    getComputedStyle(codeElement).display !== "none"
    ? { el: codeElement, rect: codeRect, view: viewOf(codeElement) } : null;
  return { host, hostRect, paper, code };
}
function paneAtPoint(geometry: StickyGeometry, x: number, y: number) {
  const inside = (rect: DOMRect) => x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom;
  if (geometry.code && inside(geometry.code.rect)) return { pane: "code" as const, info: geometry.code };
  if (geometry.paper && inside(geometry.paper.rect)) return { pane: "paper" as const, info: geometry.paper };
  return null;
}
function syncStickyTransforms() {
  const geometry = stickyGeometry ?? measureStickyGeometry();
  if (!geometry) return;
  for (const pane of ["paper", "code"] as const) {
    const info = geometry[pane];
    const content = stickyContentElement(pane);
    if (info && content) {
      const scroll = paneScroll(pane, info);
      content.style.transform = `translate(${-scroll.left}px, ${-scroll.top}px)`;
    }
  }
}
function onStickyPaneScroll(event: Event) {
  if (!(event.target instanceof HTMLElement) || !stickyLayout.value.code) return;
  const target = event.target;
  if (!target.closest("#unified-code-pane") || !target.classList.contains("monaco-scrollable-element")) return;
  syncCodeScroll();
}
function armSuppressClick(key: string) {
  window.clearTimeout(suppressTimer);
  suppressClick = key;
  suppressTimer = window.setTimeout(() => { if (suppressClick === key) suppressClick = ""; }, 80);
}
function consumeNoteClick(event: MouseEvent, key: string) {
  if (!suppressClick || suppressClick !== key) return;
  suppressClick = "";
  window.clearTimeout(suppressTimer);
  event.preventDefault();
  event.stopImmediatePropagation();
}
function noteSource(key: string, width: number) {
  const card = inlineSources.value.get(key);
  if (card) {
    const link = linkNotes.value.get(key);
    return {
      kind: "note" as const, title: inlineTitle(card, width), text: card.summary,
      tone: `var(--region-${regionTone(link?.regionId ?? key, card.color)})`,
    };
  }
  const free = freeStickies.value.find(note => note.id === key);
  if (!free) return null;
  return { kind: "free" as const, title: "便利贴", text: free.text, tone: freeTone(free) };
}
function beginNoteDrag(event: PointerEvent, key: string) {
  if (noteDrag || event.button !== 0 || !event.isPrimary || !(event.target instanceof Element)) return;
  const target = event.target;
  if (target.closest(".margin-reset,.margin-note-more,.sticky-delete,textarea,.sticky-edit-actions")) return;
  if (event.pointerType === "touch" && !target.closest(".margin-grip")) return;
  const article = (event.currentTarget as HTMLElement).closest<HTMLElement>(".margin-note, .foot-row") ??
    event.currentTarget as HTMLElement;
  const rect = article.getBoundingClientRect();
  const isFoot = article.classList.contains("foot-row");
  const width = isFoot ? 196 : clamp(rect.width, 120, 320);
  const height = isFoot ? 64 : Math.max(24, rect.height);
  const source = noteSource(key, width);
  if (!source) return;
  const offsetX = isFoot ? Math.min(Math.max(0, event.clientX - rect.left), width - 24) : event.clientX - rect.left;
  const offsetY = isFoot ? Math.min(Math.max(0, event.clientY - rect.top), 20) : event.clientY - rect.top;
  const capture = target.closest<HTMLElement>("button") ?? article;
  suppressClick = "";
  noteDrag = {
    key, kind: source.kind, pointerId: event.pointerId, capture,
    startX: event.clientX, startY: event.clientY, offsetX, offsetY,
    lastX: event.clientX, lastY: event.clientY, width, height,
    title: source.title, text: source.text, tone: source.tone, moved: false,
  };
  try { capture.setPointerCapture(event.pointerId); } catch { /* capture is optional */ }
  capture.addEventListener("lostpointercapture", onDragLostCapture);
  window.addEventListener("pointermove", moveNoteDrag, true);
  window.addEventListener("pointerup", releaseNoteDrag, true);
  window.addEventListener("pointercancel", onDragLostCapture, true);
  window.addEventListener("keydown", onDragEscape, true);
  window.addEventListener("blur", cancelNoteDrag);
  window.addEventListener("resize", cancelNoteDrag);
  window.addEventListener("wheel", cancelNoteDrag, true);
  window.addEventListener("scroll", cancelNoteDrag, true);
}
function updateDragPreview(drag: NoteDragState) {
  const geometry = measureStickyGeometry();
  const source = noteSource(drag.key, drag.width);
  if (!geometry) { dragPreview.value = null; return; }
  const hit = paneAtPoint(geometry, drag.lastX, drag.lastY);
  dragPreview.value = {
    key: drag.key, kind: drag.kind, title: source?.title ?? drag.title, text: source?.text ?? drag.text,
    tone: source?.tone ?? drag.tone, width: drag.width,
    left: drag.lastX - drag.offsetX - geometry.hostRect.left,
    top: drag.lastY - drag.offsetY - geometry.hostRect.top,
    valid: !!hit,
  };
}
function moveNoteDrag(event: PointerEvent) {
  const drag = noteDrag;
  if (!drag || event.pointerId !== drag.pointerId) return;
  if (!drag.moved && Math.hypot(event.clientX - drag.startX, event.clientY - drag.startY) < 4) return;
  event.preventDefault();
  drag.moved = true;
  dragId.value = drag.key;
  drag.lastX = event.clientX;
  drag.lastY = event.clientY;
  if (dragFrame) return;
  dragFrame = requestAnimationFrame(() => {
    dragFrame = 0;
    if (noteDrag === drag) updateDragPreview(drag);
  });
}
function setStickyPosition(key: string, pos: StickyPosition) {
  if (freeStickies.value.some(note => note.id === key)) {
    freeStickies.value = freeStickies.value.map(note => note.id === key ? { ...note, ...pos } : note);
  } else {
    stickies.value = new Map(stickies.value).set(key, pos);
  }
  remember();
  schedule();
}
function releaseNoteDrag(event: PointerEvent) {
  const drag = noteDrag;
  if (!drag || event.pointerId !== drag.pointerId) return;
  if (drag.moved) {
    event.preventDefault();
    const geometry = measureStickyGeometry();
    const hit = geometry ? paneAtPoint(geometry, event.clientX, event.clientY) : null;
    if (hit) {
      const scroller = hit.info.el;
      const scroll = paneScroll(hit.pane, hit.info);
      const rawX = event.clientX - drag.offsetX - hit.info.rect.left + scroll.left;
      const rawY = event.clientY - drag.offsetY - hit.info.rect.top + scroll.top;
      const minX = scroll.left + 4;
      const maxX = Math.max(minX, scroll.left + scroller.clientWidth - drag.width - 4);
      const minY = scroll.top + 4;
      const maxY = Math.max(minY, scroll.top + scroller.clientHeight - Math.min(drag.height, 140) - 4);
      setStickyPosition(drag.key, {
        pane: hit.pane,
        x: clamp(rawX, minX, maxX),
        y: clamp(rawY, minY, maxY),
        width: drag.width,
      });
      armSuppressClick(drag.key);
    }
  }
  finishNoteDrag(drag);
}
function onDragEscape(event: KeyboardEvent) {
  if (event.key !== "Escape" || !noteDrag) return;
  event.preventDefault();
  event.stopImmediatePropagation();
  cancelNoteDrag();
}
function onDragLostCapture(event: PointerEvent) {
  if (event.pointerId === noteDrag?.pointerId) cancelNoteDrag();
}
function finishNoteDrag(drag: NoteDragState) {
  noteDrag = undefined;
  dragId.value = null;
  dragPreview.value = null;
  cancelAnimationFrame(dragFrame);
  dragFrame = 0;
  drag.capture?.removeEventListener("lostpointercapture", onDragLostCapture);
  if (drag.capture?.hasPointerCapture?.(drag.pointerId)) {
    try { drag.capture.releasePointerCapture(drag.pointerId); } catch { /* capture is optional */ }
  }
  window.removeEventListener("pointermove", moveNoteDrag, true);
  window.removeEventListener("pointerup", releaseNoteDrag, true);
  window.removeEventListener("pointercancel", onDragLostCapture, true);
  window.removeEventListener("keydown", onDragEscape, true);
  window.removeEventListener("blur", cancelNoteDrag);
  window.removeEventListener("resize", cancelNoteDrag);
  window.removeEventListener("wheel", cancelNoteDrag, true);
  window.removeEventListener("scroll", cancelNoteDrag, true);
}
function cancelNoteDrag() {
  const drag = noteDrag;
  if (!drag) return;
  if (drag.moved) armSuppressClick(drag.key);
  finishNoteDrag(drag);
}
function stickyFor(key: string): StickyPosition | undefined {
  const existing = stickies.value.get(key);
  if (existing) return existing;
  const free = freeStickies.value.find(note => note.id === key);
  return free ? { pane: free.pane, x: free.x, y: free.y, width: free.width } : undefined;
}
function unstick(key: string) {
  if (!stickies.value.has(key)) return;
  const next = new Map(stickies.value);
  next.delete(key);
  stickies.value = next;
  remember();
  schedule();
}
function noteKey(event: KeyboardEvent, key: string) {
  if (event.key === "Home") {
    event.preventDefault();
    event.stopPropagation();
    unstick(key);
    return;
  }
  if (!["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(event.key)) return;
  event.preventDefault();
  event.stopPropagation();
  const geometry = measureStickyGeometry();
  if (!geometry) return;
  let pos = stickyFor(key);
  let height = 80;
  if (!pos) {
    const element = (event.currentTarget as Element | null)?.closest<HTMLElement>("[data-note-id]");
    if (!element || !geometry.paper) return;
    const rect = element.getBoundingClientRect();
    pos = {
      pane: "paper",
      x: rect.left - geometry.paper.rect.left + geometry.paper.el.scrollLeft,
      y: rect.top - geometry.paper.rect.top + geometry.paper.el.scrollTop,
      width: clamp(rect.width, 120, 320),
    };
    height = rect.height;
  } else if (pos.pane === "paper" || pos.pane === "code") {
    const element = (event.currentTarget as Element | null)?.closest<HTMLElement>("[data-note-id]");
    if (element) height = element.getBoundingClientRect().height;
  }
  const info = pos.pane === "code" ? geometry.code : geometry.paper;
  if (!info) return;
  const scroll = paneScroll(pos.pane, info);
  const step = event.shiftKey ? 24 : 8;
  const dx = event.key === "ArrowLeft" ? -step : event.key === "ArrowRight" ? step : 0;
  const dy = event.key === "ArrowUp" ? -step : event.key === "ArrowDown" ? step : 0;
  const minX = scroll.left + 4;
  const maxX = Math.max(minX, scroll.left + info.el.clientWidth - pos.width - 4);
  const minY = scroll.top + 4;
  const maxY = Math.max(minY, scroll.top + info.el.clientHeight - Math.min(height, 140) - 4);
  setStickyPosition(key, { ...pos, x: clamp(pos.x + dx, minX, maxX), y: clamp(pos.y + dy, minY, maxY) });
}
function editFree(id: string) {
  const note = freeStickies.value.find(item => item.id === id);
  if (!note) return;
  editingFreeId.value = id;
  freeDraft.value = note.text;
  window.setTimeout(() => {
    const editor = document.querySelector<HTMLTextAreaElement>(`.sticky-note[data-note-id="${id}"] textarea`);
    editor?.focus();
    editor?.select();
  }, 20);
}
function saveFree(id: string) {
  const text = freeDraft.value.slice(0, FREE_STICKY_LIMIT);
  freeStickies.value = text.trim()
    ? freeStickies.value.map(note => note.id === id ? { ...note, text } : note)
    : freeStickies.value.filter(note => note.id !== id);
  if (editingFreeId.value === id) editingFreeId.value = null;
  freeDraft.value = "";
  remember();
  schedule();
}
function cancelFree(id: string) {
  const note = freeStickies.value.find(item => item.id === id);
  if (note && !note.text.trim()) freeStickies.value = freeStickies.value.filter(item => item.id !== id);
  if (editingFreeId.value === id) editingFreeId.value = null;
  freeDraft.value = "";
  remember();
  schedule();
}
function deleteFree(id: string) {
  freeStickies.value = freeStickies.value.filter(note => note.id !== id);
  if (editingFreeId.value === id) editingFreeId.value = null;
  freeDraft.value = "";
  remember();
  schedule();
}
function startFreeSticky() {
  cancelNoteDrag();
  if (!layer.value) return;
  placingSticky = true;
  document.querySelector(".unified-panes")?.classList.add("is-placing-sticky");
}
function cancelFreePlacement() {
  placingSticky = false;
  document.querySelector(".unified-panes")?.classList.remove("is-placing-sticky");
}
function onPlacementKey(event: KeyboardEvent) {
  if (event.key !== "Escape" || !placingSticky) return;
  event.preventDefault();
  cancelFreePlacement();
}
function onPlacementClick(event: MouseEvent) {
  if (!swallowStickyClick) return;
  swallowStickyClick = false;
  window.clearTimeout(swallowTimer);
  event.preventDefault();
  event.stopPropagation();
  event.stopImmediatePropagation();
}
function onPlacementPointer(event: PointerEvent) {
  if (!placingSticky) return;
  if (event.type === "pointerdown" && (event.button !== 0 || !event.isPrimary)) return;
  if (event.target instanceof Element && !event.target.closest(".unified-panes")) {
    cancelFreePlacement();
    return;
  }
  const geometry = measureStickyGeometry();
  const hit = geometry ? paneAtPoint(geometry, event.clientX, event.clientY) : null;
  if (!geometry || !hit) {
    if (event.target instanceof Element && event.target.closest("#heron-sticky-layer")) return;
    event.preventDefault();
    event.stopPropagation();
    event.stopImmediatePropagation();
    swallowStickyClick = true;
    window.clearTimeout(swallowTimer);
    swallowTimer = window.setTimeout(() => { swallowStickyClick = false; }, 120);
    cancelFreePlacement();
    return;
  }
  event.preventDefault();
  event.stopPropagation();
  event.stopImmediatePropagation();
  swallowStickyClick = true;
  window.clearTimeout(swallowTimer);
  swallowTimer = window.setTimeout(() => { swallowStickyClick = false; }, 120);
  const scroller = hit.info.el;
  const scroll = paneScroll(hit.pane, hit.info);
  const width = 190;
  const minX = scroll.left + 4;
  const maxX = Math.max(minX, scroll.left + scroller.clientWidth - width - 4);
  const minY = scroll.top + 4;
  const maxY = Math.max(minY, scroll.top + scroller.clientHeight - 120 - 4);
  const id = `sticky-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
  const note: FreeSticky = {
    id, text: "", pane: hit.pane,
    x: clamp(event.clientX - hit.info.rect.left + scroll.left - 12, minX, maxX),
    y: clamp(event.clientY - hit.info.rect.top + scroll.top - 12, minY, maxY),
    width, color: freeStickies.value.length % 5,
  };
  freeStickies.value = [...freeStickies.value, note];
  cancelFreePlacement();
  remember();
  schedule();
  editingFreeId.value = id;
  freeDraft.value = "";
  window.setTimeout(() => {
    document.querySelector<HTMLTextAreaElement>(`.sticky-note[data-note-id="${id}"] textarea`)?.focus();
  }, 40);
}
let frame = 0;
let scrollSettleTimer = 0;
let measuredScrollTop = 0;
let scrollTarget: HTMLElement | null = null;
let lastScrollAt = 0;
let changes: MutationObserver | undefined;
let sizes: ResizeObserver | undefined;

function measure() {
  frame = 0;
  lastScrollAt = 0;
  const bounds = layer.value?.getBoundingClientRect();
  const reader = props.reader;
  if (!reader || !bounds || !bounds.height || props.hidden) {
    cancelNoteDrag();
    stickyGeometry = null;
    stickyLayout.value = { paper: null, code: null };
    pins.value = []; insets.value=[]; overflow.value=[]; return;
  }
  scrollTarget = reader.querySelector<HTMLElement>(".pdf-reader") ?? reader;
  measuredScrollTop = scrollTarget.scrollTop;
  clearPinShift();
  panelWidth.value = bounds.width;
  pageHeight.value = bounds.height;
  const viewport = (reader.querySelector(".pdf-reader") ?? reader).getBoundingClientRect();
  const bottom = viewport.bottom + (foot.value?.getBoundingClientRect().height ?? 0);
  const top = bounds.top;
  function anchor(rect:{top:number;bottom:number}) {
    if (rect.bottom<viewport.top || rect.top>bottom) return;
    return Math.max(viewport.top,rect.top)-top;
  }
  type Anchor = {id:string; y:number; page:number};
  const positions = new Map<string,Anchor>();
  function register(id:string,rect:{top:number;bottom:number},page:number) {
    const y=anchor(rect);
    if (y!==undefined) positions.set(id,{id,y,page});
  }
  // Area-anchored annotations need no text-layer fragments here. Their page
  // boxes are measured below; skipping the mark pass avoids walking thousands
  // of wrapped spans on every note reflow of a math-heavy paper.
  if ([...cards.value.values()].some(card => !card.theory.area)) {
    const measureMark = paperMarkBounds();
    for (const mark of reader.querySelectorAll<HTMLElement>(".theory-region-mark[data-region-id]")) {
      const ids = markIds(mark).filter(id => {
        const card = cards.value.get(id);
        // Fixed PDF areas require an exact document digest. A quote can also
        // occur in a different revision and must not bypass that check.
        return card && !card.theory.area && !positions.has(id);
      });
      if (!ids.length) continue;
      const rect=measureMark(mark);
      const page = mark.closest<HTMLElement>(".pdf-page");
      for (const id of ids) register(id,rect,page ? Number(page.dataset.page) + 1 : 0);
    }
  }
  for (const { id, theory } of cards.value.values()) {
    if (!theory.area) continue;
    const box = measureArea(reader, theory.area);
    if (box) register(id,box,theory.area.page);
  }
  const sticky = stickies.value;
  const visible = [...positions.values()].filter(point =>
    !sticky.has(point.id) &&
    point.y >= viewport.top - bounds.top - 5 && point.y < viewport.bottom - bounds.top - 12
  ).sort((a, b) => a.y - b.y);
  // Count the existing footnote row when checking what is in view. Without
  // this a note at the lower edge would alternately create and remove the row.
  const candidates = [...positions.values()].filter(point =>
    !sticky.has(point.id) && (!fixed.value.includes(point.id) || hiddenDock.value || minimized.value)
  );
  for (const [id,link] of linkNotes.value) {
    if (sticky.has(id)) continue;
    const point=positions.get(link.regionId!);
    // Imported projects sometimes mirror the summary onto the first link.
    // Keep the two edit targets, but only print identical text once.
    if (!point || (cards.value.get(point.id)?.summary.trim()===link.note.trim() &&
      candidates.some(p=>p.id===point.id))) continue;
    candidates.push({...point,id});
  }
  candidates.sort((a,b)=>a.y-b.y);
  // The first pass reserves a safe allowance. Reuse the actual height of
  // a rendered note at this width, including the text hidden by a line clamp.
  const measured = new Map<string,{width:number;height:number}>();
  for (const element of layer.value?.querySelectorAll<HTMLElement>(".margin-note") ?? []) {
    const id=element.dataset.noteId;
    const body=element.querySelector<HTMLElement>(".margin-note-body span");
    if (!body || !id || body.textContent!==inlineSources.value.get(id)?.summary) continue;
    const rect=element.getBoundingClientRect();
    if (rect.height>0) measured.set(id,{width:rect.width,height:Math.ceil(rect.height+Math.max(0,body.scrollHeight-body.clientHeight))});
  }
  const result = layoutNotes(reader,bounds,viewport,candidates,inlineSources.value,measured,undefined);
  insets.value=result.placed;
  overflow.value=result.overflow;
  stickyGeometry = measureStickyGeometry();
  stickyLayout.value = {
    paper: stickyGeometry?.paper?.view ?? null,
    code: stickyGeometry?.code?.view ?? null,
  };
  observeCodeScroll();
  void nextTick(syncStickyTransforms);
  compact.value=bounds.width<500;
  const groups:typeof pins.value=[];
  for(const point of visible) {
    const previous=groups.at(-1);
    if(previous && point.y-previous.y<28) previous.ids.push(point.id);
    else groups.push({...point,ids:[point.id]});
  }
  pins.value=groups;
  if (previewId.value && !previewPin.value) hidePreview();
  if (!active.value) openId.value = "";
}
function schedule() {
  if (lastScrollAt && performance.now() - lastScrollAt < 160) {
    deferMeasure();
    return;
  }
  if (!frame) frame = requestAnimationFrame(measure);
}
function deferMeasure() {
  window.clearTimeout(scrollSettleTimer);
  scrollSettleTimer = window.setTimeout(() => {
    scrollSettleTimer = 0;
    if (!frame) frame = requestAnimationFrame(measure);
  }, 160);
}
function clearPinShift() {
  for (const element of layer.value?.querySelectorAll<HTMLElement>(
    ".note-pin, .margin-note:not(.is-moving), .paper-note",
  ) ?? []) {
    element.style.transform = "";
  }
}
function applyPinShift(shift: number) {
  const transform = shift ? `translateY(${shift}px)` : "";
  for (const element of layer.value?.querySelectorAll<HTMLElement>(
    ".note-pin, .margin-note:not(.is-moving), .paper-note",
  ) ?? []) {
    element.style.transform = transform;
  }
}
// Keep notes glued to the paper while the wheel moves by applying the scroll
// delta as a transform. A full ink-aware reflow runs once after scrolling
// settles instead of on every frame.
function onReaderScroll(event: Event) {
  if (!(event.target instanceof HTMLElement)) return;
  const target = event.target;
  if (target !== props.reader && !target.classList.contains("pdf-reader")) return;
  if (scrollTarget !== target) {
    scrollTarget = target;
    measuredScrollTop = target.scrollTop;
  }
  applyPinShift(measuredScrollTop - target.scrollTop);
  if (stickyLayout.value.paper) {
    const content = stickyContentElement("paper");
    if (content) content.style.transform = `translate(${-target.scrollLeft}px, ${-target.scrollTop}px)`;
  }
  lastScrollAt = performance.now();
  deferMeasure();
}
function outside(event: Event) {
  hidePreview();
  if (!layer.value?.contains(event.target as Node)) openId.value = "";
}
function observe() {
  changes?.disconnect();
  sizes?.disconnect();
  if (!props.reader || !layer.value) return;
  changes?.observe(props.reader, { subtree: true, childList: true, attributes: true, attributeFilter: ["data-region-id", "data-region-ids", "data-scale", "data-digest", "data-paper-ready"] });
  sizes?.observe(layer.value);
  sizes?.observe(props.reader);
  schedule();
}
watch(() => props.reader, (next, prev) => {
  prev?.removeEventListener("scroll", onReaderScroll, true);
  next?.addEventListener("scroll", onReaderScroll, true);
  observe();
}, { immediate: true, flush: "post" });
watch(inlineSources, schedule, { flush: "post" });
// Reflow once on initial display or a width change. Position-only updates
// during scrolling must not trigger a second round of measurement.
watch(() => inlineNotes.value.map(n => n.card.id+"@"+n.style.width).join("|"), schedule, { flush:"post" });
watch([() => props.hidden, () => props.sessionKey], () => { hidePreview(); cancelFreePlacement(); });
watch([() => props.hidden, () => props.reader], () => { cancelNoteDrag(); schedule(); });
watch([margin, () => props.hidden, hiddenDock, minimized, pinned], schedule, { flush: "post" });
onMounted(() => {
  if (document.getElementById("heron-sticky-layer")) stickyHostAvailable.value = true;
  changes = new MutationObserver(records => {
    if (records.some(change => change.attributeName === "data-scale")) cancelNoteDrag();
    schedule();
  });
  if (typeof ResizeObserver !== "undefined") sizes = new ResizeObserver(schedule);
  document.addEventListener("pointerdown", outside);
  document.addEventListener("keydown", dismissPreview, true);
  document.addEventListener("scroll", onStickyPaneScroll, true);
  window.addEventListener("pointerdown", onPlacementPointer, true);
  window.addEventListener("click", onPlacementClick, true);
  window.addEventListener("keydown", onPlacementKey, true);
  window.addEventListener("pdf-text-ready", schedule);
  observe();
});
onBeforeUnmount(() => {
  cancelMargin();
  cancelNoteDrag();
  cancelFreePlacement();
  window.clearTimeout(suppressTimer);
  window.clearTimeout(swallowTimer);
  changes?.disconnect();
  sizes?.disconnect();
  document.removeEventListener("pointerdown", outside);
  document.removeEventListener("keydown", dismissPreview, true);
  document.removeEventListener("scroll", onStickyPaneScroll, true);
  window.removeEventListener("pointerdown", onPlacementPointer, true);
  window.removeEventListener("click", onPlacementClick, true);
  window.removeEventListener("keydown", onPlacementKey, true);
  hidePreview();
  window.removeEventListener("pdf-text-ready", schedule);
  props.reader?.removeEventListener("scroll", onReaderScroll, true);
  window.clearTimeout(scrollSettleTimer);
  codeScrollObserver?.disconnect();
  codeScrollObserver = undefined;
  observedCodeContent = null;
  cancelAnimationFrame(frame);
});
function show(id: string) {
  hidePreview();
  openId.value = id;
  if (id) emit("select", id);
  else together.value=[];
  void nextTick(schedule);
}
defineExpose({ show, showSaved, margin, startFreeSticky });
</script>

<template>
  <div v-show="!hidden" ref="layer" class="card-pins" @keydown.esc="openId && closeCard()">
    <svg v-if="active && adjusted" class="card-leader" aria-hidden="true" width="100%" height="100%">
      <line :x1="margin + 14" :y1="active.y + 12" :x2="adjusted.left" :y2="adjusted.top + 20"/>
    </svg>
    <button v-for="pin of pins" :key="pin.id" type="button" class="note-pin"
      :class="{'is-fixed':pin.ids.some(id=>fixed.includes(id)), 'has-body':pin.ids.every(id=>displayed.has(id))}" :style="{top: pin.y + 'px'}" :aria-expanded="pin.ids.includes(openId)"
      :aria-label="'查看卡片 ' + cards.get(pin.id)?.label + (pin.ids.length > 1 ? '，共 ' + pin.ids.length + ' 张' : '')"
      @pointerenter="previewTitle(pin.id, $event)" @pointerleave="hidePreview"
      @focus="previewTitle(pin.id, $event)" @blur="hidePreview"
      @click.stop="choosePin(pin.ids, $event)">
      <span v-if="pin.ids.length>1">{{ pin.ids.length }}</span>
      <svg v-else width="15" height="15" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" aria-hidden="true">
        <path d="M4 3h12v10l-4 4H4zM12 17v-4h4M7 7h6M7 10h3"/>
      </svg>
    </button>
    <article v-for="{card,title,style,inline} in inlineNotes" :key="'inline-'+card.id" class="margin-note"
      :style="style" :data-note-id="card.id" :class="{'is-moving':dragId===card.id, 'is-inline':inline, 'has-more':!linkNotes.has(card.id)}"
      @pointerdown.stop="beginNoteDrag($event,card.id)" @click.capture="consumeNoteClick($event,card.id)" @click.stop>
      <button type="button" class="margin-note-body" :aria-label="'编辑笔记 '+card.label" title="单击编辑 · 拖动到论文或代码任意位置"
        @click="editInline(card)">
        <strong :title="card.label">{{ title }}</strong>
        <span>{{ card.summary }}</span>
      </button>
      <button type="button" class="margin-grip" :aria-label="'移动笔记 '+card.label"
        title="拖动到论文或代码任意位置 · 方向键微调"
        aria-keyshortcuts="ArrowLeft ArrowRight ArrowUp ArrowDown Home" @keydown="noteKey($event,card.id)">
        <svg width="8" height="12" viewBox="0 0 8 12" fill="currentColor" aria-hidden="true">
          <circle v-for="n in 6" :key="n" :cx="n%2?2:6" :cy="2+4*Math.floor((n-1)/2)" r="1.1"/>
        </svg>
      </button>
      <button v-if="!linkNotes.has(card.id)" class="margin-note-more" type="button" :aria-label="'展开笔记 '+card.label" title="查看完整卡片、关联和停靠选项"
        @click="show(card.id)">
        <svg viewBox="0 0 16 16" width="13" height="13" fill="currentColor" aria-hidden="true">
          <circle cx="3" cy="8" r="1.25"/><circle cx="8" cy="8" r="1.25"/><circle cx="13" cy="8" r="1.25"/>
        </svg>
      </button>
    </article>
    <div v-if="previewPin" class="note-preview" aria-hidden="true"
      :style="{ top: Math.max(4,Math.min(previewPin.y - 3, pageHeight - 42)) + 'px' }">
      <span>{{ cards.get(previewPin.id)?.label }}</span>
      <small v-if="previewPin.ids.length > 1">{{ previewPin.ids.length }} 张</small>
    </div>
    <article v-if="active && current" ref="popup" class="paper-note" :style="popupStyle" @click.stop>
      <header>
        <button class="note-move" type="button" aria-label="移动卡片" title="拖动卡片 · 方向键微调，Home 复位"
          @pointerdown.prevent="beginPopup($event,'move')" @pointermove="slidePopup"
          @pointercancel="endPopup(true)" @lostpointercapture="endPopup()" @keydown="arrowPopup($event,'move')">
          {{ active.page ? '第 ' + active.page + ' 页 · ' : '' }}原理卡片
        </button>
        <button v-if="adjusted" type="button" class="note-restore" @click="resetPopup">复位</button>
        <button type="button" aria-label="收起卡片" @click="closeCard">×</button>
      </header>
      <div :key="current.id" class="note-content" role="region" tabindex="0" :aria-label="current.label">
        <select v-if="together.length>1" :value="openId" aria-label="此处的卡片" @change="show(($event.target as HTMLSelectElement).value)">
          <option v-for="id in together" :key="id" :value="id">{{ cards.get(id)?.label }}</option>
        </select>
        <h3>{{ current.label }}</h3>
        <p>{{ current.summary || current.theory.start.text }}</p>
        <div v-if="targets.length" class="note-targets">
          <button v-for="link of targets" :key="link.id" type="button"
            :title="displaySource(link.code.path,sourceFolders) + ' · L'+link.code.start"
            @click="emit('code', link)">{{ link.code.symbol || link.code.path.split('/').pop() }} ↗</button>
        </div>
      </div>
      <footer>
        <button type="button" @click="floatingEdit=current.id; emit('edit', current)">编辑卡片</button>
        <button v-if="!fixed.includes(current.id)" type="button" @click="changePlacement(false,current.id)">停靠在原文下方</button>
        <button v-else-if="hiddenDock" type="button" @click="changePlacement(marginMode,current.id)">展开固定卡片</button>
        <button v-else type="button" @click="togglePin(current.id)">取消停靠</button>
        <button v-if="available && (!margin || !fixed.includes(current.id))" type="button"
          @click="changePlacement(true,current.id)">停靠在页边</button>
      </footer>
      <button class="note-size" type="button" aria-label="调整卡片大小" title="拖动调整大小 · Home 复位"
        @pointerdown.prevent="beginPopup($event,'size')" @pointermove="slidePopup"
        @pointercancel="endPopup(true)" @lostpointercapture="endPopup()" @keydown="arrowPopup($event,'size')">
        <svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" aria-hidden="true">
          <path d="M2 10 10 2M7 10l3-3"/>
        </svg>
      </button>
    </article>
  </div>
  <Teleport v-if="stickyHostAvailable" to="#heron-sticky-layer">
    <div class="sticky-root">
      <template v-if="stickyLayout.paper">
        <div class="sticky-pane" :style="stickyPaneStyle(stickyLayout.paper)">
          <div class="sticky-content" data-pane="paper">
            <article v-for="note in stickyPaperNotes" :key="'sp-'+note.key" class="margin-note sticky-note"
              :style="stickyNoteStyle(note)" :data-note-id="note.key"
              :class="{'is-moving':dragId===note.key, 'has-more':note.hasMore}"
              @pointerdown.stop="beginNoteDrag($event,note.key)" @click.capture="consumeNoteClick($event,note.key)" @click.stop>
              <button type="button" class="margin-note-body" :aria-label="'编辑笔记 '+note.card.label" title="单击编辑 · 拖动到任意位置" @click="editInline(note.card)">
                <strong :title="note.card.label">{{ note.title }}</strong>
                <span>{{ note.card.summary }}</span>
              </button>
              <button type="button" class="margin-grip" :aria-label="'移动笔记 '+note.card.label"
                title="拖动到论文或代码任意位置 · 方向键微调 · Home 回到页边"
                aria-keyshortcuts="ArrowLeft ArrowRight ArrowUp ArrowDown Home" @keydown="noteKey($event,note.key)">
                <svg width="8" height="12" viewBox="0 0 8 12" fill="currentColor" aria-hidden="true">
                  <circle v-for="n in 6" :key="n" :cx="n%2?2:6" :cy="2+4*Math.floor((n-1)/2)" r="1.1"/>
                </svg>
              </button>
              <button type="button" class="margin-reset sticky-restore" :aria-label="'回到页边 '+note.card.label"
                :class="{'has-more':note.hasMore}"
                title="取消便利贴，回到页边自动排版" @pointerdown.stop @click.stop="unstick(note.key)">
                <svg width="14" height="14" viewBox="0 0 20 20" stroke="currentColor" fill="none" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M3.5 4v5H9M4 8a6.5 6.5 0 1 1 .5 6"/>
                </svg>
              </button>
              <button v-if="note.hasMore" class="margin-note-more" type="button" :aria-label="'展开笔记 '+note.card.label"
                title="查看完整卡片、关联和停靠选项" @pointerdown.stop @click.stop="show(note.card.id)">
                <svg viewBox="0 0 16 16" width="13" height="13" fill="currentColor" aria-hidden="true">
                  <circle cx="3" cy="8" r="1.25"/><circle cx="8" cy="8" r="1.25"/><circle cx="13" cy="8" r="1.25"/>
                </svg>
              </button>
            </article>
            <article v-for="note in stickyPaperFree" :key="'fp-'+note.id" class="sticky-note free-sticky"
              :style="freeNoteStyle(note)" :data-note-id="note.id"
              :class="{'is-moving':dragId===note.id}"
              @pointerdown.stop="beginNoteDrag($event,note.id)" @click.capture="consumeNoteClick($event,note.id)" @click.stop>
              <template v-if="editingFreeId===note.id">
                <textarea v-model="freeDraft" :maxlength="4096" rows="4" placeholder="写点什么…"
                  @pointerdown.stop @click.stop
                  @keydown.ctrl.enter.prevent="saveFree(note.id)" @keydown.meta.enter.prevent="saveFree(note.id)"
                  @keydown.esc.prevent="cancelFree(note.id)" />
                <div class="sticky-edit-actions">
                  <button type="button" @pointerdown.stop @click.stop="saveFree(note.id)">保存</button>
                  <button type="button" @pointerdown.stop @click.stop="deleteFree(note.id)">删除</button>
                </div>
              </template>
              <template v-else>
                <button type="button" class="sticky-body" aria-label="编辑便利贴" title="单击编辑 · 拖动到任意位置" @click="editFree(note.id)">
                  <strong>便利贴</strong><span>{{ note.text || "写点什么…" }}</span>
                </button>
                <button type="button" class="margin-grip sticky-grip" aria-label="移动便利贴"
                  title="拖动到论文或代码任意位置 · 方向键微调" aria-keyshortcuts="ArrowLeft ArrowRight ArrowUp ArrowDown Home"
                  @keydown="noteKey($event,note.id)">
                  <svg width="8" height="12" viewBox="0 0 8 12" fill="currentColor" aria-hidden="true">
                    <circle v-for="n in 6" :key="n" :cx="n%2?2:6" :cy="2+4*Math.floor((n-1)/2)" r="1.1"/>
                  </svg>
                </button>
                <button type="button" class="sticky-delete" aria-label="删除便利贴" title="删除便利贴"
                  @pointerdown.stop @click.stop="deleteFree(note.id)">×</button>
              </template>
            </article>
          </div>
        </div>
      </template>
      <template v-if="stickyLayout.code">
        <div class="sticky-pane" :style="stickyPaneStyle(stickyLayout.code)">
          <div class="sticky-content" data-pane="code">
            <article v-for="note in stickyCodeNotes" :key="'sc-'+note.key" class="margin-note sticky-note"
              :style="stickyNoteStyle(note)" :data-note-id="note.key"
              :class="{'is-moving':dragId===note.key, 'has-more':note.hasMore}"
              @pointerdown.stop="beginNoteDrag($event,note.key)" @click.capture="consumeNoteClick($event,note.key)" @click.stop>
              <button type="button" class="margin-note-body" :aria-label="'编辑笔记 '+note.card.label" title="单击编辑 · 拖动到任意位置" @click="editInline(note.card)">
                <strong :title="note.card.label">{{ note.title }}</strong>
                <span>{{ note.card.summary }}</span>
              </button>
              <button type="button" class="margin-grip" :aria-label="'移动笔记 '+note.card.label"
                title="拖动到论文或代码任意位置 · 方向键微调 · Home 回到页边"
                aria-keyshortcuts="ArrowLeft ArrowRight ArrowUp ArrowDown Home" @keydown="noteKey($event,note.key)">
                <svg width="8" height="12" viewBox="0 0 8 12" fill="currentColor" aria-hidden="true">
                  <circle v-for="n in 6" :key="n" :cx="n%2?2:6" :cy="2+4*Math.floor((n-1)/2)" r="1.1"/>
                </svg>
              </button>
              <button type="button" class="margin-reset sticky-restore" :aria-label="'回到页边 '+note.card.label"
                :class="{'has-more':note.hasMore}"
                title="取消便利贴，回到页边自动排版" @pointerdown.stop @click.stop="unstick(note.key)">
                <svg width="14" height="14" viewBox="0 0 20 20" stroke="currentColor" fill="none" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M3.5 4v5H9M4 8a6.5 6.5 0 1 1 .5 6"/>
                </svg>
              </button>
              <button v-if="note.hasMore" class="margin-note-more" type="button" :aria-label="'展开笔记 '+note.card.label"
                title="查看完整卡片、关联和停靠选项" @pointerdown.stop @click.stop="show(note.card.id)">
                <svg viewBox="0 0 16 16" width="13" height="13" fill="currentColor" aria-hidden="true">
                  <circle cx="3" cy="8" r="1.25"/><circle cx="8" cy="8" r="1.25"/><circle cx="13" cy="8" r="1.25"/>
                </svg>
              </button>
            </article>
            <article v-for="note in stickyCodeFree" :key="'fc-'+note.id" class="sticky-note free-sticky"
              :style="freeNoteStyle(note)" :data-note-id="note.id"
              :class="{'is-moving':dragId===note.id}"
              @pointerdown.stop="beginNoteDrag($event,note.id)" @click.capture="consumeNoteClick($event,note.id)" @click.stop>
              <template v-if="editingFreeId===note.id">
                <textarea v-model="freeDraft" :maxlength="4096" rows="4" placeholder="写点什么…"
                  @pointerdown.stop @click.stop
                  @keydown.ctrl.enter.prevent="saveFree(note.id)" @keydown.meta.enter.prevent="saveFree(note.id)"
                  @keydown.esc.prevent="cancelFree(note.id)" />
                <div class="sticky-edit-actions">
                  <button type="button" @pointerdown.stop @click.stop="saveFree(note.id)">保存</button>
                  <button type="button" @pointerdown.stop @click.stop="deleteFree(note.id)">删除</button>
                </div>
              </template>
              <template v-else>
                <button type="button" class="sticky-body" aria-label="编辑便利贴" title="单击编辑 · 拖动到任意位置" @click="editFree(note.id)">
                  <strong>便利贴</strong><span>{{ note.text || "写点什么…" }}</span>
                </button>
                <button type="button" class="margin-grip sticky-grip" aria-label="移动便利贴"
                  title="拖动到论文或代码任意位置 · 方向键微调" aria-keyshortcuts="ArrowLeft ArrowRight ArrowUp ArrowDown Home"
                  @keydown="noteKey($event,note.id)">
                  <svg width="8" height="12" viewBox="0 0 8 12" fill="currentColor" aria-hidden="true">
                    <circle v-for="n in 6" :key="n" :cx="n%2?2:6" :cy="2+4*Math.floor((n-1)/2)" r="1.1"/>
                  </svg>
                </button>
                <button type="button" class="sticky-delete" aria-label="删除便利贴" title="删除便利贴"
                  @pointerdown.stop @click.stop="deleteFree(note.id)">×</button>
              </template>
            </article>
          </div>
        </div>
      </template>
      <article v-if="dragPreview" class="margin-note sticky-note sticky-drag-preview"
        :class="{'is-invalid':!dragPreview.valid, 'free-sticky':dragPreview.kind==='free'}"
        :style="{'--note-tone':dragPreview.tone, '--note-lines':5, left:dragPreview.left+'px', top:dragPreview.top+'px', width:dragPreview.width+'px'}"
        aria-hidden="true">
        <template v-if="dragPreview.kind==='free'"><strong>便利贴</strong><span>{{ dragPreview.text || "写点什么…" }}</span></template>
        <template v-else><strong>{{ dragPreview.title }}</strong><span>{{ dragPreview.text }}</span></template>
      </article>
    </div>
  </Teleport>
  <aside v-if="below.length && !hidden" class="note-foot" ref="foot" :style="{marginRight:margin+'px'}" aria-label="本页笔记">
    <div v-for="card in below" :key="card.id" class="foot-row" :data-note-id="card.id"
      @pointerdown.stop="beginNoteDrag($event,card.id)" @click.capture="consumeNoteClick($event,card.id)" @click.stop>
      <button type="button" class="margin-grip" :aria-label="'移动笔记 '+card.label"
        title="拖到论文或代码任意位置" @keydown="noteKey($event,card.id)">
        <svg width="8" height="12" viewBox="0 0 8 12" fill="currentColor" aria-hidden="true">
          <circle v-for="n in 6" :key="n" :cx="n%2?2:6" :cy="2+4*Math.floor((n-1)/2)" r="1.1"/>
        </svg>
      </button>
      <button type="button" class="foot-body" :aria-label="'编辑笔记 '+card.label"
        title="单击编辑 · 拖动可贴在论文或代码任意位置" @click="editInline(card)">
        <strong>{{card.label}}</strong>
        <span>{{card.summary}}</span>
      </button>
    </div>
  </aside>
  <aside v-if="margin && note" ref="dock" class="margin-notes" aria-label="页边卡片栏">
    <div class="margin-header">
      <strong>固定卡片 <span>{{ pinned.length }}</span></strong>
      <button type="button" @click="changePlacement(false)">移到底部</button>
      <button type="button" @click="foldDock">仅标记</button>
    </div>
    <div class="margin-list" tabindex="0" role="region" aria-label="页边卡片内容">
      <article v-for="card in pinned" :key="card.id" :aria-current="note.id === card.id ? 'true' : undefined">
        <button type="button" class="note-origin" :title="'回到原文 · ' + card.label"
          @click="selected=card.id;remember();emit('locate',card)">{{ card.label }} ↗</button>
        <p>{{ card.summary || card.theory.start.text }}</p>
        <footer>
          <button type="button" @click="emit('edit',card)">编辑卡片</button>
          <button type="button" @click="togglePin(card.id)">取消停靠</button>
        </footer>
      </article>
    </div>
    <button type="button" class="margin-grip" aria-label="调整页边卡片宽度"
      :aria-description="margin+' 像素，左右键调整，拖动时按 Esc 取消'"
      :class="{ 'is-sizing': marginDrag }"
      :style="marginDrag && { transform: 'translateX('+(marginDrag.width-marginDrag.start)+'px)' }"
      @pointerdown.prevent="beginMargin" @pointermove="slideMargin" @pointerup="endMargin"
      @lostpointercapture="endMargin" @pointercancel="endMargin"
      @keydown.left.prevent="nudgeMargin(-16)" @keydown.right.prevent="nudgeMargin(16)">
      <span v-if="marginDrag" aria-hidden="true">{{Math.round(marginDrag.width)}} px</span>
    </button>
  </aside>
  <aside v-else-if="!hidden && !hiddenDock && note" ref="dock" class="note-dock" :class="{compact,minimized}" aria-label="固定卡片"
    :style="{height:minimized ? 'var(--bar-pane)' : height+'px'}">
    <button v-if="!minimized" type="button" class="dock-handle" aria-label="调整固定卡片高度"
      @pointerdown.prevent="beginDrag" @pointermove="stretch" @lostpointercapture="stopDrag"
      @keydown.up.prevent="resize(height+20);remember()" @keydown.down.prevent="resize(height-20);remember()" />
    <header>
      <div class="dock-tabs">
        <button v-for="card in pinned" :key="card.id" :title="card.label" :aria-pressed="note.id===card.id"
          @click="selected=card.id;minimized=false;remember()">{{ card.label }}</button>
      </div>
      <button type="button" v-if="available && !minimized" @click="changePlacement(true)">移到页边</button>
      <button v-if="!minimized" type="button" @click="emit('edit',note)">编辑卡片</button>
      <button v-if="!minimized" type="button" @click="foldDock">仅标记</button>
      <button type="button" @click="minimized=!minimized;remember()">{{ minimized?'展开':'收起' }}</button>
      <button type="button" aria-label="取消停靠" @click="togglePin(note.id)">×</button>
    </header>
    <div v-if="!minimized" :key="note.id" class="dock-body" tabindex="0" role="region" :aria-label="note.label">
      <p>{{ note.summary || note.theory.start.text }}</p>
    </div>
  </aside>
</template>

<style scoped>
.card-pins { position:absolute; inset:0; pointer-events:none; z-index: 5; }
.note-pin, .paper-note { position:absolute; pointer-events:auto; }
.margin-note,.margin-landing {
  position:absolute;
  box-sizing:border-box;
  border-inline-start:2px solid color-mix(in srgb,var(--note-tone) 46%,transparent);
  border-radius:1px var(--radius-control) var(--radius-control) 1px;
  background:linear-gradient(90deg,color-mix(in srgb,var(--note-tone) 3%,transparent),transparent);
  user-select:none;
}
.margin-note {pointer-events:auto;}
.margin-cue {
  position:absolute; left:0; top:0; z-index:3; pointer-events:none; display:flex; align-items:center;
  gap:4px; padding:2px 6px; border-radius:var(--radius-control);
  background:var(--ink); color:var(--surface); font-size:var(--type-meta); line-height:var(--line-meta);
  white-space:nowrap; box-shadow:0 1px 4px rgb(21 38 71 / 14%);
}
.margin-note.is-moving {opacity:.25;}
.margin-landing {
  left:0; top:0;
  z-index:2; padding:2px 4px 4px 8px; pointer-events:none;
  font-size:var(--type-meta); line-height:18px; color:var(--body);
  background:var(--surface); border-color:var(--note-tone); box-shadow:var(--shadow-popover);
}
.margin-note button,.note-foot button {
  border:0; padding:0; background:none; color:inherit; text-align:start; cursor:pointer;
  font:inherit; box-sizing:border-box;
}
.margin-note .margin-note-body {
  display:block; width:100%; padding:2px 4px 4px 8px;
  font-size:var(--type-meta); line-height:18px; color:var(--body); cursor:grab;
  border-radius:inherit;
}
.margin-note .margin-note-body:active,.margin-note .margin-grip:active {cursor:grabbing;}
.margin-note strong,.note-foot strong,.margin-landing strong {
  display:block; font-weight:600; margin-bottom:3px; overflow:hidden; text-overflow:ellipsis; white-space:nowrap;
}
.margin-note strong,.margin-landing strong { color:color-mix(in srgb,var(--note-tone) 54%,var(--ink)); }
.margin-note-body span,.note-foot span,.margin-landing span {
  display:-webkit-box; -webkit-box-orient:vertical; -webkit-line-clamp:var(--note-lines,2);
  overflow:hidden; overflow-wrap:anywhere; white-space:pre-wrap; text-wrap:pretty;
}
.margin-note :is(.margin-note-more,.margin-grip,.margin-reset) {
  position:absolute; top:0; right:0; min-width:22px; height:22px; display:grid; place-items:center;
  border-radius:var(--radius-control); color:var(--muted); background:var(--surface);
  opacity:0; pointer-events:none;
}
.margin-note .margin-grip {left:-9px; right:auto; cursor:grab; touch-action:none; min-width:16px; color:var(--note-tone);}
.margin-note .margin-reset.has-more {right:22px;}
.margin-note:is(:hover,:focus-within) :is(.margin-note-more,.margin-grip,.margin-reset) {opacity:1;pointer-events:auto;}
.margin-note:is(:hover,:focus-within) strong {mask-image:linear-gradient(to right,#000 calc(100% - var(--tools) - 8px),transparent calc(100% - var(--tools)));}
.margin-note.has-more,.margin-note.is-manual {--tools:18px;}
.margin-note.is-manual.has-more {--tools:40px;}
@media (pointer:coarse) {
  .margin-note :is(.margin-note-more,.margin-grip,.margin-reset){opacity:1;pointer-events:auto;min-height:24px;min-width:24px;}
  .margin-note .margin-grip {left:-15px;}
  .margin-note strong {mask-image:linear-gradient(to right,#000 calc(100% - var(--tools,0px) - 8px),transparent calc(100% - var(--tools,0px)));}
}
@media (any-pointer:coarse) and (pointer:fine) {
  /* Hybrid laptops still need a touch target, without hiding titles under
     reset and expand controls while a mouse is being used. */
  .margin-note:not(:hover,:focus-within) .margin-grip {
    min-width:24px; min-height:24px; left:-15px; opacity:.48; pointer-events:auto; background:transparent;
  }
}
@media (prefers-reduced-motion:no-preference) {
  .margin-note :is(.margin-note-more,.margin-grip,.margin-reset) {transition:opacity var(--duration-tap) var(--ease-out);}
  .margin-note {transition:opacity var(--duration-tap) var(--ease-out);}
  .margin-note.is-moving {transition:none;}
}
.margin-note:focus-within,.margin-note:hover {
  background:color-mix(in srgb,var(--note-tone) 6%,var(--surface));
  border-color:var(--note-tone);
}
.margin-note :is(.margin-note-more,.margin-reset,.margin-grip):hover,.note-foot button:hover { color:var(--accent-strong); background:var(--accent-soft); }
.margin-note button:focus-visible,.note-foot button:focus-visible { outline:2px solid var(--accent); outline-offset:-2px; }
.margin-note.is-inline,.margin-landing.is-inline {
  border:0;
  border-inline-start:3px solid color-mix(in srgb,var(--note-tone) 58%,var(--line));
  border-radius:var(--radius-control);
  background:color-mix(in srgb,var(--note-tone) 7%,var(--card-paper));
  box-shadow:0 1px 2px rgb(21 38 71 / 6%),inset 0 0 0 1px color-mix(in srgb,var(--note-tone) 18%,transparent);
}
.margin-landing.is-inline {box-shadow:var(--shadow-popover);}
.margin-note.is-inline .margin-note-body {display:block;padding:2px 4px 4px 8px;line-height:18px;cursor:grab;}
.margin-note.is-inline strong,.margin-landing.is-inline strong {
  display:inline-block;max-width:84px;margin:0 6px 0 0;overflow:hidden;text-overflow:ellipsis;
  vertical-align:top;white-space:nowrap;mask-image:none!important;
}
.margin-note.is-inline .margin-note-body span,.margin-landing.is-inline span {
  display:inline;-webkit-line-clamp:unset;overflow:visible;white-space:pre-wrap;text-wrap:wrap;
}
.margin-note.is-inline:focus-within,.margin-note.is-inline:hover {
  background:color-mix(in srgb,var(--note-tone) 10%,var(--card-paper));
}
.note-foot {
  flex:none; max-height:min(104px,22%); overflow:auto; border-top:1px solid var(--line); background:var(--surface);
  font-size:var(--type-meta); line-height:18px; overscroll-behavior:contain;
}
.foot-row {display:flex;align-items:stretch;}
.note-foot .margin-grip {
  display:grid;flex:0 0 28px;min-height:28px;place-items:center;cursor:grab;touch-action:none;color:var(--muted);
}
.note-foot .foot-body {
  display:grid; align-items:start; grid-template-columns:fit-content(38%) minmax(0,1fr);
  flex:1; min-width:0; gap:10px; padding:6px 12px 6px 0; cursor:grab;
}
.note-foot strong { color:var(--accent-strong); margin:0; }
.margin-notes {
  position:absolute;
  inset:0 auto var(--bar-pane) 0;
  display:flex;
  flex-direction:column;
  background:var(--shell);
  width:var(--note-margin);
  box-sizing:border-box;
  border-inline-end:1px solid var(--line);
  min-height:0;
}
.margin-header { display:flex; gap:var(--space-2); align-items:center; padding:var(--space-2) var(--space-3); }
.margin-header strong { margin-inline-end:auto; font-size:var(--type-ui); font-weight:600; }
.margin-header strong span { color:var(--muted); font-weight:400; }
.margin-notes button { min-height:var(--target-min); }
.margin-list { min-height:0; overflow:auto; padding:0 var(--space-3); }
.margin-list article {
  background:var(--surface);
  padding:var(--space-3);
  border:1px solid var(--line);
  border-radius:var(--radius-control);
  margin-block-end:var(--space-3);
  overflow-wrap:anywhere;
}
.margin-list article[aria-current] { border-color:color-mix(in srgb,var(--accent) 42%,var(--line)); }
.margin-list p { font-size:var(--type-ui); line-height:1.65; }
.margin-list .note-origin { text-align:start; font-size:var(--type-label); font-weight:600; }
.margin-list footer {
  position:sticky; bottom:0; padding-block:var(--space-1); justify-content:space-between;
  background:var(--surface);
}
.margin-notes > .margin-grip { position:absolute; inset:0 -5px 0 auto; width:10px; cursor:ew-resize; touch-action:none; }
.margin-notes > .margin-grip::before { content:""; position:absolute; top:calc(50% - 16px); left:3px; height:32px; width:3px; border-radius:2px; background:var(--line-strong); }
.margin-notes > .margin-grip:is(:hover,:focus-visible)::before { background:var(--accent); }
.margin-notes > .margin-grip.is-sizing { z-index:8; }
.margin-notes > .margin-grip.is-sizing::before {
  inset:0 auto 0 4px; height:auto; width:2px; background:var(--accent);
  box-shadow:0 0 0 1px rgb(255 255 255 / 72%);
}
.margin-grip.is-sizing span {
  position:absolute; top:var(--space-2); left:50%; transform:translateX(-50%);
  padding:4px 8px; border-radius:var(--radius-control); background:var(--ink); color:var(--surface);
  font-size:var(--type-meta); line-height:var(--line-meta); font-variant-numeric:tabular-nums; white-space:nowrap;
}

.note-pin { left: calc(var(--note-margin, 0px) + 2px); width: var(--target-min); height: var(--target-min); display:grid; place-items:center; padding:0; border: 1px solid #e1e6f5; border-radius: var(--radius-control); background: #f1f4ff; color: #5067ac; cursor:pointer; }
.note-preview {
  position:absolute;
  left:calc(var(--note-margin, 0px) + 32px);
  max-width:min(264px,calc(100% - var(--note-margin, 0px) - 44px));
  display:flex;
  align-items:center;
  gap:var(--space-2);
  box-sizing:border-box;
  padding:var(--space-1) var(--space-2);
  background:var(--card-paper);
  border:1px solid var(--line);
  box-shadow:0 3px 10px #1a264112;
  border-radius:var(--radius-control);
  color:var(--ink);
  font-size:var(--type-label);
  font-weight:500;
  line-height:20px;
  white-space:nowrap;
  pointer-events:none;
}
.note-preview span { overflow:hidden; text-overflow:ellipsis; }
.note-preview small { flex:none; color:var(--muted); font-size:var(--type-meta); }
.note-pin.has-body:not(:hover,:focus-visible,[aria-expanded=true]) {
  border-color:transparent; background:transparent; color:var(--muted);
}
.note-pin:focus-visible { outline:2px solid var(--accent); outline-offset:0; }
.note-pin.is-fixed { box-shadow:inset 3px 0 var(--accent); }
.note-dock { position:relative; flex:none; display:flex; flex-direction:column; padding:var(--space-2) var(--space-4); border-top:1px solid var(--line); background:var(--card-paper); max-height:45%; overflow:hidden; }
.note-dock header { flex-wrap:nowrap; flex:none; }
.note-dock button { min-height:var(--target-min); font-size:var(--type-ui); white-space:nowrap; }
.note-dock .dock-handle { position:absolute; inset:0 0 auto; width:100%; min-height:9px; cursor:ns-resize; touch-action:none; }
.dock-handle::after { content:""; position:absolute; top:3px; left:calc(50% - 18px); width:36px; height:3px; border-radius:3px; background:var(--line-strong); }
.dock-tabs { display:flex; flex:1; min-width:0; overflow:auto; gap:var(--space-2); }
.dock-tabs button { overflow:hidden; min-width:min(100%,130px); text-overflow:ellipsis; padding-inline:var(--space-2); }
.dock-tabs [aria-pressed=true] { color:var(--accent-strong); background:var(--accent-soft); border-radius:var(--radius-control); }
.dock-body { overflow:auto; }
.dock-body p { font-size:var(--type-ui); line-height:1.6; margin:var(--space-1) 0; overflow-wrap:anywhere; }
.paper-note select { max-width:100%; }
.card-leader { position:absolute; inset:0; stroke:var(--accent); stroke-width:1; opacity:.55; }
.card-pins .paper-note {
  box-sizing:border-box;
  display:flex;
  flex-direction:column;
  overflow:hidden;
}
.note-content { min-height:0; overflow:auto; padding-inline-end:var(--space-1); }
.note-content,.dock-body,.margin-list { overscroll-behavior:contain; }
.note-content:focus-visible,.dock-body:focus-visible,.margin-list:focus-visible {
  outline:1px solid var(--accent); outline-offset:-1px;
}
.note-targets { display:flex; flex-wrap:wrap; gap:var(--space-1) var(--space-3); padding-bottom:var(--space-2); }
.note-targets button { text-align:start; font-family:var(--mono); min-height:var(--target-min); }
.paper-note > footer { flex:none; gap:var(--space-2); padding-block-start:var(--space-1); }
.paper-note > footer button { min-height:var(--target-min); }
.paper-note > footer button:first-child { margin-inline-end:auto; }
.paper-note > header { flex:none; }
.paper-note header { flex-wrap:nowrap; }
.paper-note .note-move { margin-right:auto; color:var(--frame-indigo); font-size:var(--type-meta); font-weight:600; cursor:move; touch-action:none; }
.paper-note .note-restore { font-size:var(--type-meta); }
.paper-note .note-size { position:absolute; bottom:1px; right:1px; width:var(--target-min); height:var(--target-min); padding:6px 2px 0 6px; cursor:nwse-resize; touch-action:none; color:var(--muted); }
.paper-note footer { padding-right:var(--space-3); }
.note-pin:hover, .note-pin[aria-expanded=true] { background: var(--accent); color: white; }
.paper-note { left: calc(var(--note-margin, 0px) + 30px); width: min(308px, calc(100% - var(--note-margin, 0px) - 42px)); max-height: min(242px, calc(100% - 12px)); padding: var(--space-3) var(--space-4); background: var(--card-paper); border: 1px solid #dce2f4; border-radius: var(--radius-sheet); box-shadow:0 12px 36px #1a26411c, 0 2px 5px #1a264109; color: var(--ink); overflow-wrap:anywhere; }
header,footer { display:flex; align-items:center; gap:9px; flex-wrap:wrap; }
header { justify-content:space-between; font-size:var(--type-meta); font-weight:600; color:var(--frame-indigo); }
h3 { margin: 6px 0; font-size:var(--type-prose); line-height:1.5; }
p { margin: 5px 0 12px; font-size:var(--type-label); line-height:1.75; white-space:pre-wrap; }
footer { border-top: 1px solid #e3e7f2; padding-top: 9px; }
button { background:none; border:none; color:var(--accent-strong); cursor:pointer; font-size:var(--type-meta); padding:3px 0; overflow-wrap:anywhere; }
header button { min-width: var(--target-min); min-height: var(--target-min); font-size:var(--type-section); padding:0 4px; color:var(--muted); }

/* Free sticky notes live over both the paper and code panes. Each pane clips
   its own content layer; the layer translates with that pane's scroll. */
.sticky-root { position:absolute; inset:0; pointer-events:none; z-index:30; }
.sticky-pane { position:absolute; overflow:hidden; pointer-events:none; }
.sticky-content { position:absolute; inset:0; pointer-events:none; will-change:transform; }
.sticky-note { position:absolute; pointer-events:auto; }
.margin-note.sticky-note,
.sticky-note.free-sticky {
  border:1px solid color-mix(in srgb,var(--note-tone) 42%,var(--line));
  border-inline-start:3px solid color-mix(in srgb,var(--note-tone) 66%,transparent);
  border-radius:6px;
  background:color-mix(in srgb,var(--note-tone) 9%,var(--card-paper,var(--surface)));
  box-shadow:0 4px 14px rgb(21 38 71 / 12%), 0 1px 2px rgb(21 38 71 / 8%);
  overflow:visible;
}
.sticky-note.is-moving { opacity:.28; }
.sticky-note .margin-note-body,
.sticky-note .sticky-body {
  display:block; width:100%; box-sizing:border-box; padding:6px 8px 8px;
  border:0; background:none; color:var(--body); font:inherit; font-size:var(--type-meta);
  line-height:18px; text-align:start; cursor:grab; border-radius:inherit;
}
.sticky-note .margin-note-body:active,
.sticky-note .sticky-body:active { cursor:grabbing; }
.sticky-note strong,
.sticky-drag-preview strong {
  display:block; margin-bottom:3px; font-weight:600; font-size:var(--type-meta);
  color:color-mix(in srgb,var(--note-tone) 54%,var(--ink));
  overflow:hidden; text-overflow:ellipsis; white-space:nowrap;
}
.sticky-note .margin-note-body span,
.sticky-body span,
.sticky-drag-preview > span {
  display:-webkit-box; -webkit-box-orient:vertical; -webkit-line-clamp:6;
  overflow:hidden; white-space:pre-wrap; overflow-wrap:anywhere;
  color:var(--body); font-size:var(--type-meta); line-height:18px;
}
.sticky-note .sticky-restore,
.sticky-note .margin-note-more {
  position:absolute; top:0; right:0; width:22px; height:22px; min-width:22px;
  opacity:.65; pointer-events:auto;
}
.sticky-note .sticky-restore.has-more { right:22px; }
.sticky-note .margin-grip,
.sticky-note .sticky-grip { left:-9px; top:0; width:18px; height:22px; opacity:.65; pointer-events:auto; color:var(--note-tone); }
.sticky-note:hover .sticky-restore,
.sticky-note:hover .margin-note-more,
.sticky-note:hover .margin-grip,
.sticky-note:focus-within .sticky-restore,
.sticky-note:focus-within .margin-note-more,
.sticky-note:focus-within .margin-grip { opacity:1; }
.sticky-note .sticky-delete {
  position:absolute; top:0; right:0; width:24px; height:22px; padding:0;
  border:0; background:transparent; color:var(--muted); font:inherit; font-size:var(--type-ui); line-height:1; cursor:pointer;
}
.sticky-note .sticky-delete:hover { color:var(--danger); }
.sticky-note.free-sticky { background:color-mix(in srgb,var(--note-tone) 13%,var(--card-paper,var(--surface))); }
.free-sticky .sticky-body { padding-right:28px; padding-left:10px; }
.free-sticky .sticky-grip { left:auto; right:24px; }
.sticky-note textarea {
  display:block; width:100%; box-sizing:border-box; min-height:72px; max-height:200px; resize:vertical;
  border:1px solid var(--line-strong); border-radius:4px; background:var(--surface); color:var(--ink);
  padding:6px; font:var(--type-meta)/1.45 var(--sans);
}
.sticky-edit-actions { display:flex; justify-content:flex-end; gap:4px; margin-top:4px; }
.sticky-edit-actions button {
  border:1px solid var(--line); border-radius:4px; background:var(--surface); color:var(--ink);
  padding:2px 8px; font:inherit; font-size:var(--type-meta); cursor:pointer;
}
.sticky-edit-actions button:last-child { color:var(--danger); }
.sticky-drag-preview {
  position:absolute; z-index:45; pointer-events:none; padding:6px 8px 8px; box-sizing:border-box;
  opacity:.94; box-shadow:0 10px 28px rgb(21 38 71 / 20%);
}
.sticky-drag-preview.is-invalid { opacity:.52; border-style:dashed; }
</style>
