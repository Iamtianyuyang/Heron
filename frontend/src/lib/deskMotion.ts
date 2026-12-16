import { animate } from "motion/mini";

// Use short, native effects on expendable layers only. The text, selection,
// handles, saved stroke and hit testing are always in their final position.
export const reduceMotion = "(prefers-reduced-motion: reduce)";

export function canAnimate(node: Element) {
  return typeof node.animate === "function" && !document.hidden &&
    window.matchMedia?.(reduceMotion)?.matches === false;
}

export function illuminate(node: SVGPathElement, reverse: boolean, seconds = .21) {
  const travel = [".24", "-1"];
  return animate(node, {
    opacity: [0, 1, 1, 0],
    strokeDashoffset: reverse ? travel.reverse() : travel,
  }, { duration: seconds, ease: "linear" });
}

