import { mount } from "@vue/test-utils";
import { describe, expect, it } from "vitest";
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
});
