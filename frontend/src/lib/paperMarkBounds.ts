import type { RectLike } from "./connectorGeometry";

interface PaperFragment {
  sheet: HTMLElement;
  parent: HTMLElement | null;
  width: number;
  height: number;
  dx: number;
  dy: number;
  w: number;
  h: number;
}

// A paper's PDF.js text runs are fixed in page coordinates. Keep their
// offsets while the page moves. Markdown and other flowing text must be
// measured normally. A single reader is local to one synchronous layout pass.
const fragments = new WeakMap<HTMLElement, PaperFragment>();
export function paperMarkBounds() {
  const pages = new Map<HTMLElement, DOMRect>();
  return (mark: HTMLElement): RectLike => {
    const prior = fragments.get(mark);
    const sheet = prior && prior.parent === mark.parentElement && prior.sheet.contains(mark)
      ? prior.sheet : mark.closest<HTMLElement>(".pdf-page");
    if (!sheet) return mark.getBoundingClientRect();
    let page = pages.get(sheet);
    if (!page) {
      page = sheet.getBoundingClientRect();
      pages.set(sheet, page);
    }
    if (prior && prior.sheet === sheet && prior.parent === mark.parentElement &&
        page.width === prior.width && page.height === prior.height) {
      const left = page.left + prior.dx;
      const top = page.top + prior.dy;
      return { left, top, right:left + prior.w, bottom:top + prior.h, width:prior.w, height:prior.h };
    }
    const r = mark.getBoundingClientRect();
    if (page.width && page.height && r.width && r.height) {
      fragments.set(mark, {
        sheet, parent:mark.parentElement, width:page.width, height:page.height,
        dx:r.left-page.left, dy:r.top-page.top, w:r.width, h:r.height,
      });
    } else {
      fragments.delete(mark);
    }
    return r;
  };
}
