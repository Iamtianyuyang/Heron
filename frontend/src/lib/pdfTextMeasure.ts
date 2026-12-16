/**
 * PDF.js measures every text-layer span with a hidden canvas whose font
 * changes on almost every item. On math-heavy papers that makes WebView2
 * spend many seconds in `measureText` (one complex page can take tens of
 * seconds before its text layer appears).
 *
 * Text width is linear in font size, and the PDF.js text layer only asks the
 * measuring context for `width`, `fontBoundingBoxAscent` and
 * `fontBoundingBoxDescent` for one of two generic families (`sans-serif` /
 * `monospace`). Measure once at 100px per family/text, cache it, and scale the
 * result. The spans then get the same scale-x geometry without re-shaping
 * hundreds of strings at changing sizes.
 */
const BASE_SIZE = 100;
const MAX_WIDTH_CACHE = 16_384;

let installed = false;
let baseContext: CanvasRenderingContext2D | null = null;
const widthCache = new Map<string, number>();
const metricsCache = new Map<string, { ascent: number; descent: number }>();

function parseFont(font: string): { size: number; family: string } {
  const match = /(?:^|\s)(\d+(?:\.\d+)?)px\s+(.+)$/.exec(font.trim());
  if (!match) return { size: 16, family: "sans-serif" };
  const size = Number(match[1]);
  if (!Number.isFinite(size) || size <= 0) return { size: 16, family: "sans-serif" };
  return { size, family: match[2].trim() || "sans-serif" };
}

function baseMetrics(family: string) {
  let metrics = metricsCache.get(family);
  if (metrics) return metrics;
  if (!baseContext) return { ascent: BASE_SIZE * 0.8, descent: BASE_SIZE * 0.2 };
  baseContext.font = `${BASE_SIZE}px ${family}`;
  const measured = baseContext.measureText("");
  const ascent = Number(measured.fontBoundingBoxAscent);
  const descent = Number(measured.fontBoundingBoxDescent);
  metrics = {
    ascent: Number.isFinite(ascent) ? ascent : BASE_SIZE * 0.8,
    descent: Number.isFinite(descent) ? descent : BASE_SIZE * 0.2,
  };
  metricsCache.set(family, metrics);
  return metrics;
}

function baseWidth(family: string, text: string): number {
  if (!baseContext) return text.length * BASE_SIZE * 0.5;
  const key = `${family}\0${text}`;
  const cached = widthCache.get(key);
  if (cached !== undefined) return cached;
  baseContext.font = `${BASE_SIZE}px ${family}`;
  const width = baseContext.measureText(text).width;
  if (widthCache.size >= MAX_WIDTH_CACHE) widthCache.clear();
  widthCache.set(key, width);
  return width;
}

class FastMeasureContext {
  font = `${BASE_SIZE}px sans-serif`;
  readonly canvas: HTMLCanvasElement;

  constructor(canvas: HTMLCanvasElement) {
    this.canvas = canvas;
  }

  measureText(text: string): TextMetrics {
    const { size, family } = parseFont(this.font);
    const scale = size / BASE_SIZE;
    const metrics = baseMetrics(family);
    return {
      width: baseWidth(family, text) * scale,
      fontBoundingBoxAscent: metrics.ascent * scale,
      fontBoundingBoxDescent: metrics.descent * scale,
    } as TextMetrics;
  }
}

function isTextLayerMeasureCanvas(canvas: HTMLCanvasElement): boolean {
  if (canvas.dataset.heronTextMeasure === "1") return false;
  return (
    canvas.parentElement === document.body &&
    canvas.style.display === "none" &&
    canvas.style.position === "absolute" &&
    canvas.style.width === "0px" &&
    canvas.style.height === "0px"
  );
}

/** Install once per window before PDF.js creates its measuring context. */
export function installFastPdfTextMeasurement(): void {
  if (installed || typeof HTMLCanvasElement === "undefined" || typeof document === "undefined") return;
  installed = true;
  const probe = document.createElement("canvas");
  try {
    baseContext = probe.getContext("2d", { alpha: false, willReadFrequently: true });
  } catch {
    baseContext = null;
  }
  if (!baseContext) return;
  const nativeGetContext = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function (
    this: HTMLCanvasElement,
    contextId: string,
    ...options: unknown[]
  ) {
    if (contextId === "2d" && isTextLayerMeasureCanvas(this)) {
      this.dataset.heronTextMeasure = "1";
      return new FastMeasureContext(this) as unknown as CanvasRenderingContext2D;
    }
    return nativeGetContext.apply(this, [contextId, ...options] as never);
  } as typeof HTMLCanvasElement.prototype.getContext;
}
