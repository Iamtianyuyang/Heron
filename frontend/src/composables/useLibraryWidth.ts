import { ref, watch } from "vue";
import { startPointerDrag } from "../lib/resizeDrag";

const STORAGE_KEY = "heron.library.width";
export const LIBRARY_WIDTH_MIN = 204;
export const LIBRARY_WIDTH_MAX = 540;

function readStored(): number | null {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return null;
    const value = Number(raw);
    return Number.isFinite(value) && value >= LIBRARY_WIDTH_MIN && value <= LIBRARY_WIDTH_MAX
      ? Math.round(value)
      : null;
  } catch {
    return null;
  }
}

function bounds(viewport = window.innerWidth): { min: number; max: number } {
  const max = Math.max(
    LIBRARY_WIDTH_MIN,
    Math.min(LIBRARY_WIDTH_MAX, Math.round(viewport * 0.42)),
  );
  return { min: Math.min(LIBRARY_WIDTH_MIN, max), max };
}

export function clampLibraryWidth(value: number, viewport = window.innerWidth): number {
  const { min, max } = bounds(viewport);
  return Math.round(Math.min(max, Math.max(min, value)));
}

function applyWidth(value: number | null): number | null {
  const root = document.documentElement;
  if (value === null) {
    root.style.removeProperty("--library-width");
    return null;
  }
  const clamped = clampLibraryWidth(value);
  root.style.setProperty("--library-width", `${clamped}px`);
  return clamped;
}

function store(value: number | null): void {
  try {
    if (value === null) window.localStorage.removeItem(STORAGE_KEY);
    else window.localStorage.setItem(STORAGE_KEY, String(value));
  } catch {
    // Storage is optional; the current session still resizes.
  }
}

export function useLibraryWidth(sidebar: () => HTMLElement | null | undefined) {
  const width = ref<number | null>(readStored());
  const resizing = ref(false);

  function restore() {
    if (width.value === null) return;
    width.value = applyWidth(width.value);
  }

  function onWindowResize() {
    if (width.value === null) return;
    const clamped = applyWidth(width.value);
    if (clamped !== width.value) width.value = clamped;
  }

  function start(event: PointerEvent) {
    const aside = sidebar();
    if (!aside) return;
    const startWidth = aside.getBoundingClientRect().width || width.value || 260;
    const { min, max } = bounds();
    startPointerDrag(event, {
      axis: "x",
      onStart: () => {
        resizing.value = true;
      },
      onMove: (dx) => {
        const next = clampLibraryWidth(startWidth + dx);
        // Keep bounds from the drag start so the handle tracks the pointer
        // even if the viewport changes mid-drag.
        const clamped = Math.min(max, Math.max(min, next));
        width.value = applyWidth(clamped);
      },
      onEnd: () => {
        resizing.value = false;
        store(width.value);
      },
    });
  }

  function nudge(delta: number) {
    if (width.value === null) {
      const aside = sidebar();
      const current = aside?.getBoundingClientRect().width;
      if (!current) return;
      width.value = applyWidth(current);
    }
    width.value = applyWidth((width.value ?? 260) + delta);
    store(width.value);
  }

  function reset() {
    width.value = null;
    applyWidth(null);
    store(null);
  }

  watch(width, (value) => {
    if (value === null) applyWidth(null);
  });

  return { width, resizing, start, nudge, reset, restore, onWindowResize };
}
