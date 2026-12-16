import { afterEach, describe, expect, it, vi } from "vitest";

describe("fast PDF.js text measurement", () => {
  const original = HTMLCanvasElement.prototype.getContext;

  afterEach(() => {
    HTMLCanvasElement.prototype.getContext = original;
    document.body.innerHTML = "";
    vi.resetModules();
  });

  it("caches 100px widths and scales them for TextLayer's hidden measure canvas", async () => {
    let nativeCalls = 0;
    HTMLCanvasElement.prototype.getContext = function (
      this: HTMLCanvasElement,
      contextId: string,
    ) {
      if (contextId !== "2d") return null;
      const canvas = this;
      return {
        canvas,
        font: "10px sans-serif",
        measureText(this: { font: string }, text: string) {
          nativeCalls += 1;
          const size = Number(/^([\d.]+)px/.exec(this.font)?.[1] ?? 16);
          return {
            width: text.length * size,
            fontBoundingBoxAscent: size * 0.8,
            fontBoundingBoxDescent: size * 0.2,
          };
        },
      } as unknown as CanvasRenderingContext2D;
    } as typeof HTMLCanvasElement.prototype.getContext;

    const { installFastPdfTextMeasurement } = await import("../pdfTextMeasure");
    installFastPdfTextMeasurement();
    const normal = document.createElement("canvas");
    const normalContext = normal.getContext("2d") as unknown as { canvas: HTMLCanvasElement };
    expect(normalContext.canvas).toBe(normal);

    const hidden = document.createElement("canvas");
    hidden.style.cssText =
      "position:absolute;top:0;left:0;width:0;height:0;display:none;letter-spacing:normal;word-spacing:normal";
    document.body.append(hidden);
    const fast = hidden.getContext("2d") as unknown as {
      canvas: HTMLCanvasElement;
      font: string;
      measureText(text: string): TextMetrics;
    };
    expect(fast.canvas).toBe(hidden);
    fast.font = "100px sans-serif";
    const atBase = fast.measureText("Hello");
    expect(atBase.width).toBe(500);
    expect(atBase.fontBoundingBoxAscent).toBe(80);
    const before = nativeCalls;
    fast.font = "20px sans-serif";
    const scaled = fast.measureText("Hello");
    expect(scaled.width).toBe(100);
    expect(scaled.fontBoundingBoxAscent).toBe(16);
    expect(scaled.fontBoundingBoxDescent).toBe(4);
    expect(nativeCalls).toBe(before);
  });
});
