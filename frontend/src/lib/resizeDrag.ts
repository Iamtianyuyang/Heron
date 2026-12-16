export interface PointerDragOptions {
  axis: "x" | "y";
  onStart?: () => void;
  onMove: (delta: number, event: PointerEvent) => void;
  onEnd?: () => void;
}

/** Shared pointer drag for sidebar width and stacked section resizers. */
export function startPointerDrag(event: PointerEvent, options: PointerDragOptions): void {
  if (event.pointerType === "mouse" && event.button !== 0) return;
  if (event.isPrimary === false && event.pointerType !== "mouse") return;
  event.preventDefault();
  const startX = event.clientX;
  const startY = event.clientY;
  const body = document.body;
  let finished = false;

  body.classList.add(options.axis === "x" ? "is-resizing-column" : "is-resizing-row");
  options.onStart?.();

  const move = (next: PointerEvent) => {
    const delta = options.axis === "x" ? next.clientX - startX : next.clientY - startY;
    options.onMove(delta, next);
  };
  const finish = () => {
    if (finished) return;
    finished = true;
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", finish);
    window.removeEventListener("pointercancel", finish);
    window.removeEventListener("blur", finish);
    body.classList.remove("is-resizing-column", "is-resizing-row");
    options.onEnd?.();
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", finish);
  window.addEventListener("pointercancel", finish);
  window.addEventListener("blur", finish);
}
