import { mount, enableAutoUnmount } from "@vue/test-utils";
import { afterEach, describe, expect, it } from "vitest";
import FirstWire from "../FirstWire.vue";
import StartScreen from "../StartScreen.vue";
import source from "../../../../examples/flash-attention/code/flash_attn/flash_attn_triton.py?raw";
import readme from "../../../../examples/flash-attention/README.md?raw";

enableAutoUnmount(afterEach);

const pTheory = '[data-side="theory"][data-example="p"]';
const pCode = '[data-side="code"][data-example="p"]';
const qkCode = '[data-side="code"][data-example="qk"]';

describe("First-wire practice", () => {
  it("keeps the equation and both line numbers in sync with the opened sample", () => {
    const wrapper = mount(FirstWire);
    const formula = wrapper.get(".practice-formula annotation").text();
    expect(formula).toContain(String.raw`\exp(S_{ij} - m_{ij})`);
    expect(readme).toContain(formula);
    expect(wrapper.findAll("math msub")).toHaveLength(3);
    const lines = source.split(/\r?\n/);
    for (const selector of [pCode, qkCode]) {
      const row = wrapper.get(selector);
      const n = Number(row.get("small").text());
      expect(lines[n - 1].trim()).toBe(row.get("code").text());
    }
  });

  it("retains the first end after a mismatch, recovers, and resets without opening anything", async () => {
    const wrapper = mount(StartScreen, {
      props: { available:true, busy:false, error:null, recent:[], recentLoading:false },
    });
    const example = wrapper.get(".first-wire");
    await example.get(pTheory).trigger("click", { detail:0 });
    await example.get(qkCode).trigger("click", { detail:0 });
    expect(example.get(pTheory).attributes("aria-pressed")).toBe("true");
    expect(example.get('[role="status"]').text()).toContain("再选一次");
    expect(example.find(".practice-reset").exists()).toBe(false);
    await example.get(pCode).trigger("click", { detail:0 });
    expect(example.findAll(".is-linked")).toHaveLength(4);
    expect(example.find(".wire-trace").exists()).toBe(false);
    await example.get(".practice-reset").trigger("click");
    expect(example.findAll(".is-linked")).toHaveLength(2);
    expect(wrapper.emitted("open-example")).toBeUndefined();
    expect(wrapper.emitted("open")).toBeUndefined();
  });

  it("supports starting from code, escaping and retrying in either direction", async () => {
    const wrapper = mount(FirstWire);
    await wrapper.get(pCode).trigger("click", { detail:0 });
    expect(wrapper.get(pCode).attributes("aria-pressed")).toBe("true");
    await wrapper.get(pCode).trigger("keydown", { key:"Escape" });
    expect(wrapper.get(pCode).attributes("aria-pressed")).toBe("false");
    await wrapper.get(pCode).trigger("click", { detail:0 });
    await wrapper.get(pTheory).trigger("click", { detail:0 });
    expect(wrapper.get('[role="status"]').text()).toContain("连好了");
    expect(wrapper.findAll('[aria-pressed="true"]')).toHaveLength(0);
  });
});
