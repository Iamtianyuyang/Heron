import { reactive, ref } from "vue";
import { startPointerDrag } from "../lib/resizeDrag";

const DEFAULT_LIMITS = { min: 72, max: 620 };

function readStored(key: string): Record<string, number> {
  try {
    const raw = window.localStorage.getItem(key);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as unknown;
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
    const result: Record<string, number> = {};
    for (const [id, value] of Object.entries(parsed)) {
      if (typeof value === "number" && Number.isFinite(value) && value >= 40 && value <= 2000) {
        result[id] = Math.round(value);
      }
    }
    return result;
  } catch {
    return {};
  }
}

export function useResizableSections(storageKey: string) {
  const heights = reactive<Record<string, number>>(readStored(storageKey));
  const active = ref<string | null>(null);

  function persist() {
    try {
      if (Object.keys(heights).length === 0) window.localStorage.removeItem(storageKey);
      else window.localStorage.setItem(storageKey, JSON.stringify(heights));
    } catch {
      // Resizing still works for the current session without storage.
    }
  }

  function style(id: string): Record<string, string> | undefined {
    const height = heights[id];
    if (!height) return undefined;
    return { height: `${height}px`, maxHeight: `${height}px` };
  }

  function value(id: string, fallback: number): number {
    return heights[id] ?? fallback;
  }

  function maxFor(viewport = window.innerHeight): number {
    return Math.max(DEFAULT_LIMITS.min, Math.min(DEFAULT_LIMITS.max, Math.round(viewport * 0.78)));
  }

  function start(
    id: string,
    event: PointerEvent,
    body: HTMLElement | null | undefined,
    options: { min?: number; max?: number; invert?: boolean } = {},
  ) {
    if (!body) return;
    const startHeight = heights[id] ?? body.getBoundingClientRect().height;
    const min = options.min ?? DEFAULT_LIMITS.min;
    const max = options.max ?? maxFor();
    startPointerDrag(event, {
      axis: "y",
      onStart: () => {
        active.value = id;
      },
      onMove: (dy) => {
        const delta = options.invert ? -dy : dy;
        const next = Math.round(Math.min(max, Math.max(min, startHeight + delta)));
        heights[id] = next;
      },
      onEnd: () => {
        active.value = null;
        persist();
      },
    });
  }

  function nudge(
    id: string,
    delta: number,
    body: HTMLElement | null | undefined,
    options: { min?: number; max?: number } = {},
  ) {
    if (!body) return;
    const min = options.min ?? DEFAULT_LIMITS.min;
    const max = options.max ?? maxFor();
    const current = heights[id] ?? body.getBoundingClientRect().height;
    heights[id] = Math.round(Math.min(max, Math.max(min, current + delta)));
    persist();
  }

  function reset(id: string) {
    delete heights[id];
    persist();
  }

  return { heights, active, style, value, start, nudge, reset };
}
