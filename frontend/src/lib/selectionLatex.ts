/** Only expose source copying when the selection covers one complete formula. */
export function latexForSelection(range: Range): string | null {
  if (range.collapsed) return null;
  const element = range.commonAncestorContainer instanceof Element
    ? range.commonAncestorContainer
    : range.commonAncestorContainer.parentElement;
  const math = element?.closest(".math-inline, .math-block");
  if (!math) return null;
  const full = document.createRange();
  full.selectNodeContents(math);
  if (full.compareBoundaryPoints(Range.START_TO_START, range) > 0 ||
      full.compareBoundaryPoints(Range.END_TO_END, range) < 0) return null;
  const annotation = math.querySelector('.katex annotation[encoding="application/x-tex"]');
  const source = annotation?.textContent?.trim();
  return source || null;
}
