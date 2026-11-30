import { mount } from "@vue/test-utils";
import { describe, expect, it } from "vitest";
import StartScreen from "../StartScreen.vue";

const props = {
  available: true,
  busy: false,
  error: null,
  recent: [],
  recentLoading: false,
};

describe("StartScreen project creation", () => {
  it("emits create with the trimmed project name", async () => {
    const wrapper = mount(StartScreen, { props });
    await wrapper.get(".start-actions .secondary-button").trigger("click");
    await wrapper.get(".start-create input").setValue("  new-paper  ");
    await wrapper.get(".start-create").trigger("submit");
    expect(wrapper.emitted("create")?.[0]).toEqual(["new-paper"]);
  });

  it("keeps submit disabled until a name is entered", async () => {
    const wrapper = mount(StartScreen, { props });
    await wrapper.get(".start-actions .secondary-button").trigger("click");
    expect(
      wrapper.get('.start-create button[type="submit"]').attributes("disabled"),
    ).toBeDefined();
  });

  it("emits import for an existing folder", async () => {
    const wrapper = mount(StartScreen, { props });
    await wrapper.get(".start-import").trigger("click");
    expect(wrapper.emitted("import")).toHaveLength(1);
  });
});
