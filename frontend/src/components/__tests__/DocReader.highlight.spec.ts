import { mount } from "@vue/test-utils";
import { describe, expect, it, vi } from "vitest";
import katex from "katex";
import DocReader from "../DocReader.vue";

function quote(text: string) {
  return { text, prefix: "", suffix: "", ordinal: 1, hash: "sha256:0" };
}

describe("DocReader region highlights", () => {
  it("wraps the selected theory range", async () => {
    const wrapper = mount(DocReader, {
      props: {
        html: "<article><h1>Title</h1><p>DDPM learns to reverse a gradual noising process.</p></article>",
        regions: [
          {
            id: "r1",
            tone: 0,
            start: quote("DDPM learns to reverse a gradual noising"),
            end: quote("DDPM learns to reverse a gradual noising"),
          },
        ],
      },
    });
    await new Promise((resolve) => setTimeout(resolve, 0));
    const marks = wrapper.findAll(".theory-region-mark");
    expect(marks).toHaveLength(1);
    expect(marks[0].text()).toContain("DDPM learns");
  });

  it("marks a formula as one node and clears the selection", async () => {
    const rendered = katex.renderToString("x^2", {
      throwOnError: false,
      strict: "ignore",
    });
    const wrapper = mount(DocReader, {
      props: {
        html: `<article><p>Before <span class="math-inline">${rendered}</span> after</p></article>`,
        regions: [
          {
            id: "r1",
            tone: 2,
            start: quote("Before x2 after"),
            end: quote("Before x2 after"),
          },
        ],
      },
    });
    await new Promise((resolve) => setTimeout(resolve, 0));
    const formula = wrapper.find(".katex");
    expect(formula.classes()).toContain("theory-region-mark");
    expect(formula.classes()).toContain("theory-formula-mark");
    expect(formula.attributes("data-region-id")).toBe("r1");
    expect(wrapper.findAll(".katex-html .theory-region-mark")).toHaveLength(0);

    const reader = wrapper.vm as unknown as {
      setSelectedRegion(id: string | null): void;
    };
    reader.setSelectedRegion("r1");
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(formula.classes()).toContain("is-selected");

    reader.setSelectedRegion(null);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(formula.classes()).not.toContain("is-selected");

    await wrapper.setProps({ regions: [] });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(wrapper.findAll(".theory-region-mark")).toHaveLength(0);
    expect(wrapper.find(".katex").exists()).toBe(true);
  });

  it("scrolls a display formula quote to its math block", async () => {
    const rendered = katex.renderToString("x^2", {
      displayMode: true,
      throwOnError: false,
      strict: "ignore",
    });
    const wrapper = mount(DocReader, {
      props: {
        html: `<article><div class="math-block">${rendered}</div></article>`,
        regions: [
          {
            id: "display",
            tone: 3,
            start: quote("x2"),
            end: quote("x2"),
          },
        ],
      },
    });
    await new Promise((resolve) => setTimeout(resolve, 0));
    const block = wrapper.find(".math-block");
    const scrollIntoView = vi.fn();
    (block.element as HTMLElement).scrollIntoView = scrollIntoView;
    const reader = wrapper.vm as unknown as {
      scrollToQuote(value: ReturnType<typeof quote>): boolean;
    };

    expect(reader.scrollToQuote(quote("x2"))).toBe(true);
    expect(scrollIntoView).toHaveBeenCalledWith({ block: "center", inline: "nearest" });
    expect(wrapper.find(".katex").classes()).toContain("theory-formula-mark");
    expect(wrapper.findAll(".katex-html .theory-region-mark")).toHaveLength(0);
  });
});
