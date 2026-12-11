import { describe, expect, it } from "vitest";
import { renderDocument } from "../../../lib/markdown";
import { headingSlugs, slugify } from "../markdown";
import { resolveTheoryReference } from "../links";
import fixture from "./fixtures/reference-contract.json";

describe("heading slugs", () => {
  it("matches the shared contract fixtures", () => {
    expect(fixture.heading_slugs.length).toBeGreaterThan(0);
    for (const testCase of fixture.heading_slugs) {
      expect(
        [...headingSlugs(testCase.markdown)].sort(),
        testCase.name,
      ).toEqual([...testCase.slugs].sort());
    }
  });

  it("renders the ids the checker accepts for every fixture case", () => {
    for (const testCase of fixture.heading_slugs) {
      const { headings } = renderDocument(testCase.markdown, "theory/a.md", []);
      const ids = headings
        .map((heading) => heading.id)
        .filter((id) => id !== "");
      expect(ids, testCase.name).toEqual(testCase.slugs);
    }
  });

  it("renders duplicate headings with GitHub's ids", () => {
    const { headings, html } = renderDocument(
      "## Notes\n\n## Notes ##\n",
      "theory/a.md",
      [],
    );
    expect(headings.map((heading) => heading.id)).toEqual(["notes", "notes-1"]);
    expect(html).toContain('id="notes"');
    expect(html).toContain('id="notes-1"');
  });

  it("renders no id or section fallback for an empty heading", () => {
    const { headings, html } = renderDocument(
      "##\n\n## Notes\n",
      "theory/a.md",
      [],
    );
    expect(headings.map((heading) => heading.id)).toEqual(["", "notes"]);
    expect(html).not.toContain('id=""');
    expect(html).not.toContain("section-");
  });

  it("resolves a link-label anchor the renderer emits", async () => {
    const markdown = "## [Notes](https://example.com)\n";
    const { headings } = renderDocument(markdown, "theory/a.md", []);
    expect(headings[0]?.id).toBe("notes");
    const reference = await resolveTheoryReference("theory/a.md#notes", {
      exists: () => true,
      read: async () => ({ ok: true, text: markdown, error: null }),
    });
    expect(reference.state).toBe("resolved");
  });

  it("slugifies punctuation like GitHub", () => {
    expect(slugify("A, B & C")).toBe("a-b--c");
    expect(slugify("Spatial Discretization")).toBe("spatial-discretization");
  });
});
