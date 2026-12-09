import { mount } from "@vue/test-utils";
import { expect, it } from "vitest";
import DocReader from "../DocReader.vue";
import { classifyLink, externalHref, renderDocument } from "../../lib/markdown";

it("emits the external link and prevents default navigation on click", () => {
  const href = "https://example.com/paper?section=1&format=html#results";
  const { html } = renderDocument(`[**Read the paper**](${href})`, "theory/a.md", []);
  const wrapper = mount(DocReader, { props: { html } });
  try {
    const click = new MouseEvent("click", { bubbles: true, cancelable: true });
    wrapper.get('a[data-doc-kind="external"] strong').element.dispatchEvent(click);

    expect(click.defaultPrevented).toBe(true);
    expect(wrapper.emitted("navigate")).toEqual([[{
      href,
      kind: "external",
      path: null,
      anchor: null,
      startLine: null,
      endLine: null,
      missing: false,
    }]]);
  } finally {
    wrapper.unmount();
  }
});

it("classifies mail and scheme-relative links as external and normalizes them", () => {
  expect(classifyLink("//example.com/paper", "theory/a.md", new Set()).kind).toBe("external");
  expect(classifyLink("mailto:author@example.com", "theory/a.md", new Set()).kind).toBe(
    "external",
  );
  expect(externalHref("//example.com/paper")).toBe("https://example.com/paper");
  expect(externalHref("mailto:author@example.com")).toBe("mailto:author@example.com");
  expect(externalHref(" https://example.com/paper ")).toBe("https://example.com/paper");
});
