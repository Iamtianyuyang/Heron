/** Clamp PDF zoom to 50–300% in 5% steps. */
export function clampPdfZoom(value: number): number {
  return Math.min(3, Math.max(0.5, Math.round(value * 20) / 20));
}
