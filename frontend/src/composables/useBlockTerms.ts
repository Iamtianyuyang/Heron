import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch, type Ref } from "vue";
import { localResearch } from "../lib/researchStore";
import { definitionsByRegion, termPlacement } from "../lib/symbolUsage";
import type { Definition } from "../lib/matchTable";
import type { TheoryLinksView } from "../lib/types";

interface Source {
  document(): { root?: string; path?: string | null };
  registry: Ref<TheoryLinksView | null>;
}

export function useBlockTerms(source: Source) {
  const terms = shallowRef<Definition[]>([]);
  const preview = ref<{ id: string; left: number; top: number; width: number; maxHeight: number; above: boolean }>();
  const descriptions = computed(() => {
    const registry = source.registry.value;
    const paper = source.document().path;
    if (!registry || !terms.value.length || !paper) return new Map<string, string[]>();
    return definitionsByRegion(terms.value, registry.file, paper);
  });
  let timer = 0;
  let sequence = 0;
  function hide() {
    clearTimeout(timer);
    preview.value = undefined;
  }
  function reveal(event: Event, id: string) {
    hide();
    const target = event.currentTarget;
    if (!descriptions.value.has(id) || !(target instanceof HTMLElement)) return;
    if (event instanceof MouseEvent && event.buttons !== 0) return;
    if (event.type === "focus" && !target.matches(":focus-visible")) return;
    timer = window.setTimeout(() => {
      if (!target.isConnected || !target.matches(":hover,:focus-visible")) return;
      const block = target.closest(".region-frame");
      const pane = target.closest(".unified-panes")?.querySelector(
        block?.classList.contains("is-code") ? "#unified-code-pane" : "#unified-theory-pane");
      if (!block || !pane) return;
      const view = pane.getBoundingClientRect();
      const place = termPlacement({ top:view.top + 34, left:view.left, right:view.right, bottom:view.bottom },
        block.getBoundingClientRect(),target.getBoundingClientRect());
      if (place && place.maxHeight >= 46) preview.value = {id,...place};
    }, event.type === "focus" ? 0 : 280);
  }
  async function reload() {
    const current = ++sequence;
    hide();
    terms.value = [];
    const {root, path} = source.document();
    if (!root || !path || typeof indexedDB === "undefined") return;
    const values = await localResearch.get<Definition[]>("study",["terms",root,path]).catch(() => undefined);
    if (current === sequence && Array.isArray(values)) terms.value = values;
  }
  function dismissKey(event: KeyboardEvent) {
    if (event.key === "Escape") hide();
  }
  watch([() => source.document().root, () => source.document().path],reload,{immediate:true});
  onMounted(() => {
    window.addEventListener("heron-dictionary-changed",reload);
    window.addEventListener("pointerdown",hide,true);
    window.addEventListener("keydown",dismissKey,true);
    window.addEventListener("scroll",hide,true);
    window.addEventListener("resize",hide);
    window.addEventListener("blur",hide);
  });
  onBeforeUnmount(() => {
    sequence++;
    hide();
    window.removeEventListener("heron-dictionary-changed",reload);
    window.removeEventListener("pointerdown",hide,true);
    window.removeEventListener("keydown",dismissKey,true);
    window.removeEventListener("scroll",hide,true);
    window.removeEventListener("resize",hide);
    window.removeEventListener("blur",hide);
  });
  return { preview, descriptions, hide, reveal };
}

