import { ref, watch } from "vue";

// Capture the trigger before the block toolbar disappears. Keep the editor in
// viewport coordinates while writing, even if the underlying page scrolls.
export function useNoteSurface(dismissIfClean:()=>void) {
  const editor = ref<HTMLElement>();
  const style = ref<{ left:string; top:string }>();
  let trigger:HTMLElement | undefined;
  let anchor:DOMRect | undefined;
  let block:DOMRect | undefined;
  let prepared = false;

  function prepare() {
    prepared = true;
    const active = document.activeElement;
    trigger = active instanceof HTMLElement && active !== document.body ? active : undefined;
    anchor = trigger?.getBoundingClientRect();
    const toolbar = trigger?.closest<HTMLElement>(".block-quick-actions");
    block = undefined;
    if (toolbar) {
      const id = toolbar.querySelector<HTMLElement>(".block-access")?.dataset.id;
      const frames = toolbar.parentElement?.querySelectorAll<HTMLElement>(".region-frame") ?? [];
      const frame = Array.from(frames).find(el => toolbar.dataset.side === "theory"
        ? el.dataset.regionId === id && el.classList.contains("is-theory") : el.dataset.linkId === id);
      block = frame?.getBoundingClientRect();
      trigger = frame?.querySelector<HTMLElement>(".region-frame-tab") ?? undefined;
    }
    style.value = undefined;
  }

  watch(editor, (element, _, cleanup) => {
    if (!element || !prepared) return;
    prepared = false;
    const outside = (event: PointerEvent) => {
      if (event.button !== 0 || event.composedPath().includes(element)) return;
      dismissIfClean();
    };
    const place = () => {
      const { offsetWidth:w, offsetHeight:h } = element;
      const gap = 8;
      const x = anchor ? (anchor.left+anchor.right-w)/2 : (innerWidth-w)/2;
      const y = anchor?.bottom ?? 80;
      const above = (anchor?.top ?? 80) - gap - h;
      const below = y + gap;
      const limit = innerHeight - h - gap;
      const top = block && block.height < innerHeight - h - 3*gap
        ? block.bottom+gap <= limit ? block.bottom+gap : block.top-gap-h
        : below <= limit ? below : above;
      style.value = {
        left: Math.round(Math.max(gap, Math.min(x,innerWidth-w-gap)))+"px",
        top: Math.round(Math.max(gap, Math.min(top,limit)))+"px",
      };
    };
    place();
    const observer = typeof ResizeObserver !== "undefined" ? new ResizeObserver(place) : undefined;
    observer?.observe(element);
    window.addEventListener("resize",place);
    document.addEventListener("pointerdown",outside,true);
    cleanup(() => {
      observer?.disconnect();
      window.removeEventListener("resize",place);
      document.removeEventListener("pointerdown",outside,true);
      if (trigger?.isConnected && document.activeElement === document.body) trigger.focus({preventScroll:true});
      trigger = anchor = block = undefined;
    });
  }, {flush:"post"});

  return { editor, style, prepare };
}
