import { mount } from "@vue/test-utils";
import { expect, it } from "vitest";
import DocReader from "../DocReader.vue";
import { renderDocument } from "../../lib/markdown";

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
