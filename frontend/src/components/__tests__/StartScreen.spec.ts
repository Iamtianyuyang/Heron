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
  it("shows the quiet Heron anchor above the open field", () => {
    const wrapper = mount(StartScreen, { props });
    expect(wrapper.get(".start-anchor .start-wordmark").text()).toBe("Heron");
    expect(wrapper.get(".start-anchor .start-tagline").text()).toBe("本地科研工作区");
  });

  it("shows a titled Chinese alert for an anchor rejection", () => {
    const error = "project.yaml: YAML anchors and aliases are not supported (found `&` at line 1, column 17)";
    const wrapper = mount(StartScreen, { props: { ...props, error } });
    const alert = wrapper.get('[role="alert"]');
    expect(alert.text()).toContain("无法打开项目");
    expect(alert.text()).toContain("请展开");
    expect(wrapper.text()).not.toContain("YAML anchors and aliases are not supported");
  });

  it("emits create with the trimmed project name", async () => {
    const wrapper = mount(StartScreen, { props });
    await wrapper.findAll(".start-aux-link")[0].trigger("click");
    await wrapper.get(".start-create input").setValue("  new-paper  ");
    await wrapper.get(".start-create").trigger("submit");
    expect(wrapper.emitted("create")?.[0]).toEqual(["new-paper"]);
  });

  it("keeps submit disabled until a name is entered", async () => {
    const wrapper = mount(StartScreen, { props });
    await wrapper.findAll(".start-aux-link")[0].trigger("click");
    expect(
      wrapper.get('.start-create button[type="submit"]').attributes("disabled"),
    ).toBeDefined();
  });

  it("describes read-only source and where run records and links are stored", () => {
    const wrapper = mount(StartScreen, { props });
    expect(wrapper.get(".start-note").text()).toBe(
      "源码目前以只读方式打开；实验运行记录保存在应用数据目录；理论关联保存在项目的 theory/links.yaml。",
    );
  });

  it("emits import for an existing folder", async () => {
    const wrapper = mount(StartScreen, { props });
    await wrapper.findAll(".start-aux-link")[1].trigger("click");
    expect(wrapper.emitted("import")).toHaveLength(1);
  });
});
