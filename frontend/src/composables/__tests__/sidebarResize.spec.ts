// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { clampLibraryWidth, useLibraryWidth } from "../useLibraryWidth";
import { useResizableSections } from "../useResizableSections";

afterEach(() => {
  window.localStorage.clear();
  document.documentElement.style.removeProperty("--library-width");
});

function fakeBody(height: number): HTMLElement {
  return {
    getBoundingClientRect: () => ({
      height,
      width: 0,
      top: 0,
      left: 0,
      right: 0,
      bottom: height,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    }),
  } as unknown as HTMLElement;
}

describe("left sidebar resizing", () => {
  it("clamps navigation width, persists changes and resets the default", () => {
    expect(clampLibraryWidth(100, 1440)).toBe(204);
    expect(clampLibraryWidth(900, 1440)).toBe(540);
    window.localStorage.setItem("heron.library.width", "320");
    const width = useLibraryWidth(() => null);
    width.restore();
    expect(width.width.value).toBe(320);
    expect(document.documentElement.style.getPropertyValue("--library-width")).toBe("320px");
    width.nudge(-12);
    expect(width.width.value).toBe(308);
    expect(window.localStorage.getItem("heron.library.width")).toBe("308");
    width.reset();
    expect(width.width.value).toBeNull();
    expect(document.documentElement.style.getPropertyValue("--library-width")).toBe("");
    expect(window.localStorage.getItem("heron.library.width")).toBeNull();
  });

  it("persists section heights, clamps to the minimum and resets on double click", () => {
    const sections = useResizableSections("heron.nav.sections");
    const body = fakeBody(160);
    sections.nudge("cards", 24, body, { min: 96 });
    expect(sections.heights.cards).toBe(184);
    expect(sections.style("cards")).toEqual({ height: "184px", maxHeight: "184px" });
    expect(JSON.parse(window.localStorage.getItem("heron.nav.sections") ?? "{}")).toEqual({ cards: 184 });
    sections.nudge("cards", -500, body, { min: 96 });
    expect(sections.heights.cards).toBe(96);
    sections.reset("cards");
    expect(sections.heights.cards).toBeUndefined();
    expect(sections.style("cards")).toBeUndefined();
    expect(window.localStorage.getItem("heron.nav.sections")).toBeNull();
  });
});
