/** Clamp PDF zoom to 50–300% in 5% steps. */
export function clampPdfZoom(value: number): number {
  return Math.min(3, Math.max(0.5, Math.round(value * 20) / 20));
}

let remembered = 1;

/** Zoom shared by PDF views for this session, so switching papers keeps it. */
export function rememberedZoom(): number {
  return remembered;
}

export function rememberZoom(value: number): void {
  remembered = clampPdfZoom(value);
}
