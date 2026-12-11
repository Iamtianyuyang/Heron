import { describe, expect, it } from "vitest";
import { renderDocument } from "../../../lib/markdown";
import { headingSlugs, slugify } from "../markdown";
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

  it("slugifies punctuation like GitHub", () => {
    expect(slugify("A, B & C")).toBe("a-b--c");
    expect(slugify("Spatial Discretization")).toBe("spatial-discretization");
  });
});
