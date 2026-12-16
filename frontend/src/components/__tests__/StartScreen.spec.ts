import { mount } from "@vue/test-utils";
import { describe, expect, it } from "vitest";
import StartScreen from "../StartScreen.vue";
import { rememberPdfPosition, rememberTheoryPath } from "../../lib/theorySession";
import logo from "../../../../assets/brand/icons/logo-128.png";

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
    expect(wrapper.get(".start-anchor img").attributes("src")).toBe(logo);
    expect(wrapper.get(".start-anchor .start-tagline").text()).toBe("本地科研工作区");
    expect(wrapper.findAll(".start-window-controls .window-control")).toHaveLength(3);
    expect(wrapper.findAll(".desk-brand")).toHaveLength(0);
  });

  it("opens the local FlashAttention example only on request and blocks duplicate opens", async () => {
    const wrapper = mount(StartScreen, { props });
    const example = wrapper.get("button.start-example");
    expect(example.text()).toContain("FlashAttention");
    expect(wrapper.emitted("open-example")).toBeUndefined();
    await example.trigger("click");
    await wrapper.setProps({ busy: true });
    await example.trigger("click");
    await wrapper.setProps({ busy: false, available: false });
    await example.trigger("click");
    expect(wrapper.emitted("open-example")).toEqual([[]]);
    expect(wrapper.emitted("open")).toBeUndefined();
  });

  it("shows a titled Chinese alert for an anchor rejection", () => {
    const error = "project.yaml: YAML anchors and aliases are not supported (found `&` at line 1, column 17)";
    const wrapper = mount(StartScreen, { props: { ...props, error } });
    const alert = wrapper.get('[role="alert"]');
    expect(alert.text()).toContain("无法打开项目");
    expect(alert.text()).toContain("请展开");
    expect(wrapper.text()).not.toContain("YAML anchors and aliases are not supported");
  });

  it("shows the reader page only for the matching available project", () => {
    const root = "/research/ddpm";
    const path = "papers/ddpm.pdf";
    rememberTheoryPath(root, path);
    rememberPdfPosition(root + "::" + path, { index: 2, offset: .96, page: 4 });
    const wrapper = mount(StartScreen, { props: { ...props, recent: [
      { root, name: "DDPM", available: true },
      { root: "/other", name: "Other", available: true },
    ] } });
    expect(wrapper.findAll(".resume-file")).toHaveLength(1);
    expect(wrapper.get(".resume-file").text()).toBe("继续阅读 · ddpm.pdf · 第 4 页");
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

  it("shows how to connect a formula and code on the local start screen", () => {
    const wrapper = mount(StartScreen, { props });
    expect(wrapper.get(".start-note").text()).toBe("研究记录保存在本机");
    const practice = wrapper.get(".first-wire");
    expect(practice.get('[role="status"]').text()).toMatch(/P̃|213/);
    expect(practice.find(".practice-formula math").exists()).toBe(true);
    expect(practice.get(".practice-signature").text()).toContain("_fwd_kernel");
  });

  it("emits import for an existing folder", async () => {
    const wrapper = mount(StartScreen, { props });
    await wrapper.findAll(".start-aux-link")[1].trigger("click");
    expect(wrapper.emitted("import")).toHaveLength(1);
  });
});
