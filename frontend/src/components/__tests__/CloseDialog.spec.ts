import { mount, enableAutoUnmount } from "@vue/test-utils";
import { nextTick } from "vue";
import { afterEach, describe, expect, it, vi } from "vitest";
import CloseDialog from "../CloseDialog.vue";

enableAutoUnmount(afterEach);

function element<T extends HTMLElement>(selector: string): T {
  const found = document.querySelector<T>(selector);
  if (!found) throw new Error(`missing ${selector}`);
  return found;
}

function mountDialog(state: "confirm" | "canceling" | "failed" = "confirm") {
  const appRoot = document.createElement("div");
  const background = document.createElement("button");
  background.id = "background-action";
  background.textContent = "background";
  appRoot.append(background);
  document.body.append(appRoot);
  background.focus();
  const wrapper = mount(CloseDialog, {
    attachTo: document.body,
    props: {
      state,
      message: "实验仍在运行。取消并确认清理完成后，Heron 会退出。",
      error: state === "failed" ? "等待实验清理超时。" : null,
      appRoot,
    },
  });
  return { wrapper, appRoot, background };
}

function keydown(key: string, shiftKey = false) {
  window.dispatchEvent(new KeyboardEvent("keydown", { key, shiftKey, bubbles: true }));
}

describe("CloseDialog", () => {
  it("focuses the safe action, traps Tab, and marks the app root inert", async () => {
    const { wrapper, appRoot, background } = mountDialog();
    await nextTick();
    await vi.waitFor(() => expect(document.activeElement).toBe(element(".close-safe")));
    expect(appRoot.hasAttribute("inert")).toBe(true);
    expect(appRoot.getAttribute("aria-hidden")).toBe("true");
    expect(element<HTMLButtonElement>(".close-safe").disabled).toBe(false);
    expect(element<HTMLButtonElement>(".close-danger").disabled).toBe(false);

    keydown("Tab");
    expect(document.activeElement).toBe(element(".close-danger"));
    keydown("Tab", true);
    expect(document.activeElement).toBe(element(".close-safe"));

    element<HTMLButtonElement>(".close-safe").click();
    expect(wrapper.emitted("cancel")).toHaveLength(1);
    wrapper.unmount();
    await vi.waitFor(() => expect(document.activeElement).toBe(background));
    expect(appRoot.hasAttribute("inert")).toBe(false);
    expect(appRoot.hasAttribute("aria-hidden")).toBe(false);
  });

  it("shows the initial focus ring and drops it on the first pointer interaction", async () => {
    const { wrapper } = mountDialog();
    await nextTick();
    await vi.waitFor(() => expect(element(".close-safe").classList.contains("has-initial-ring")).toBe(true));
    window.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    await nextTick();
    expect(element(".close-safe").classList.contains("has-initial-ring")).toBe(false);
    wrapper.unmount();
  });

  it("cancels on Escape, ignores Escape while canceling, and shows progress", async () => {
    const { wrapper } = mountDialog();
    await nextTick();
    keydown("Escape");
    expect(wrapper.emitted("cancel")).toHaveLength(1);

    await wrapper.setProps({ state: "canceling" });
    await nextTick();
    expect(element(".close-dialog").getAttribute("aria-busy")).toBe("true");
    expect(element(".close-progress").textContent).toContain("正在取消并退出");
    expect(element<HTMLButtonElement>(".close-safe").disabled).toBe(true);
    expect(element<HTMLButtonElement>(".close-danger").disabled).toBe(true);
    keydown("Escape");
    expect(wrapper.emitted("cancel")).toHaveLength(1);
  });

  it("replaces progress with an alert and retries cleanup from the failed state", async () => {
    const { wrapper } = mountDialog();
    await wrapper.setProps({ state: "failed", error: "等待实验清理超时。" });
    await nextTick();
    expect(element("#close-dialog-title").textContent).toContain("无法退出 Heron");
    expect(element(".close-body").getAttribute("role")).toBe("alert");
    expect(element(".close-error-text").textContent).toContain("等待实验清理超时。");
    await vi.waitFor(() => expect(document.activeElement).toBe(element(".close-safe")));
    const retry = [...document.querySelectorAll("button")].find((button) => button.textContent?.includes("重试清理"));
    expect(retry).toBeTruthy();
    retry!.click();
    expect(wrapper.emitted("retry")).toHaveLength(1);
    await wrapper.setProps({ retrying: true });
    await nextTick();
    expect([...document.querySelectorAll("button")].find((button) => button.textContent?.includes("正在重试"))?.disabled).toBe(true);
    keydown("Escape");
    expect(wrapper.emitted("dismiss")).toHaveLength(1);
  });
});
