import { mount } from "@vue/test-utils";
import { describe, expect, it, vi } from "vitest";
import PdfReader from "../PdfReader.vue";

vi.mock("pdfjs-dist", () => ({
  getDocument: vi.fn(() => ({
    promise: new Promise(() => {}),
    destroy: vi.fn(async () => {}),
  })),
  GlobalWorkerOptions: {},
  TextLayer: class {},
}));

function quote(text: string) {
  return { text, prefix: "", suffix: "", ordinal: 1, hash: "sha256:0" } as never;
}

describe("PdfReader.scrollToQuote contract", () => {
  it("returns an honest miss instead of synchronous success", async () => {
    const wrapper = mount(PdfReader, { props: { data: "", name: "x.pdf" } });
    const exposed = wrapper.vm as unknown as { scrollToQuote: (q: never) => unknown };
    const result = exposed.scrollToQuote(quote("not present"));
    expect(result).toBeInstanceOf(Promise);
    await expect(result as Promise<boolean>).resolves.toBe(false);
  });
});
