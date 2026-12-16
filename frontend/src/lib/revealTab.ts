import type { ObjectDirective } from "vue";

// Scroll just the tab strip. scrollIntoView can also move the paper or workspace.
const observers = new WeakMap<HTMLElement, ResizeObserver>();
function reveal(strip: HTMLElement) {
  const active = strip.querySelector<HTMLElement>(".is-active");
  if (!active || !strip.clientWidth) return;
  const tab = active.getBoundingClientRect();
  const view = strip.getBoundingClientRect();
  if (tab.left < view.left) strip.scrollLeft -= view.left - tab.left;
  else if (tab.right > view.right) strip.scrollLeft += tab.right - view.right;
}

export const vRevealTab: ObjectDirective<HTMLElement, string> = {
  mounted(strip) {
    const observer = new ResizeObserver(() => reveal(strip));
    observers.set(strip, observer);
    observer.observe(strip);
    reveal(strip);
  },
  updated(strip, binding) {
    if (binding.value !== binding.oldValue) reveal(strip);
  },
  unmounted(strip) {
    observers.get(strip)?.disconnect();
    observers.delete(strip);
  },
};
