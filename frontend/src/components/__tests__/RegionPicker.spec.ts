import { afterEach, describe, expect, it } from "vitest";
import { enableAutoUnmount, mount } from "@vue/test-utils";
import RegionPicker from "../RegionPicker.vue";

enableAutoUnmount(afterEach);

const regions = [
  { id: "reg_train", label: "训练目标", path: "theory/ddpm.md" },
  { id: "reg_sample", label: "反向采样", path: "theory/ddpm.md" },
  { id: "reg_other", label: "附录推导", path: "theory/notes.md" },
];

function mountPicker(list = regions) {
  return mount(RegionPicker, {
    props: { regions: list },
    global: { stubs: { teleport: true } },
  });
}

describe("RegionPicker", () => {
  it("lists every region with its document", () => {
    const wrapper = mountPicker();
    expect(wrapper.text()).toContain("3 个区域");
    expect(wrapper.text()).toContain("训练目标");
    expect(wrapper.text()).toContain("theory/notes.md");
  });

  it("filters by label or document and emits the chosen id", async () => {
    const wrapper = mountPicker();
    await wrapper.find("input").setValue("notes");
    expect(wrapper.findAll(".region-pick-row")).toHaveLength(1);
    await wrapper.find(".region-pick-row").trigger("click");
    expect(wrapper.emitted("select")?.[0]).toEqual(["reg_other"]);
  });

  it("moves the active row with arrows and selects with Enter", async () => {
    const wrapper = mountPicker();
    const input = wrapper.find("input");
    await input.trigger("keydown", { key: "ArrowDown" });
    expect(wrapper.findAll(".region-pick-row")[1].classes()).toContain("is-active");
    await input.trigger("keydown", { key: "Enter" });
    expect(wrapper.emitted("select")?.[0]).toEqual(["reg_sample"]);
  });

  it("does not choose a region while a Chinese IME commits Enter", async () => {
    const wrapper = mountPicker();
    const input = wrapper.find("input");
    await input.trigger("keydown", { key: "Enter", isComposing: true });
    const composing = new KeyboardEvent("keydown", {
      key: "Enter",
      bubbles: true,
      cancelable: true,
    });
    Object.defineProperty(composing, "keyCode", { value: 229 });
    input.element.dispatchEvent(composing);
    expect(wrapper.emitted("select")).toBeUndefined();
  });

  it("explains an empty project and closes on Escape", async () => {
    const wrapper = mountPicker([]);
    expect(wrapper.text()).toContain("还没有原理区域");
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    await wrapper.vm.$nextTick();
    expect(wrapper.emitted("close")).toHaveLength(1);
  });
});
