import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushPromises, mount } from "@vue/test-utils";
import OutputPanel from "../OutputPanel.vue";
import { BridgeKey } from "../../lib/bridge";
import {
  getOutputStore,
  resetOutputStoreRegistry,
} from "../../composables/useOutput";
import type { Bridge } from "../../lib/types";

const ROOT = "C:/work/demo";
const ARTIFACT_PATH = "C:\\work\\demo\\experiments\\sample.png";

function seedStore() {
  const store = getOutputStore(ROOT, "Demo");
  store.setCollapsed(false);
  store.append({ level: "info", source: "run", text: "hello output" });
  store.flushNow();
  return store;
}

function mountPanel(bridge: Partial<Bridge>) {
  return mount(OutputPanel, {
    props: { projectRoot: ROOT, projectName: "Demo" },
    global: {
      provide: { [BridgeKey]: bridge as unknown as Bridge },
    },
  });
}

function copyButton(wrapper: ReturnType<typeof mountPanel>) {
  const button = wrapper
    .findAll("button")
    .find((item) => item.text() === "复制");
  if (!button) {
    throw new Error("copy button not found");
  }
  return button;
}

function stubClipboard(writeText: (text: string) => Promise<void>) {
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText: vi.fn(writeText) },
  });
  return navigator.clipboard.writeText as ReturnType<typeof vi.fn>;
}

beforeEach(() => {
  window.localStorage.clear();
  resetOutputStoreRegistry();
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  window.localStorage.clear();
  resetOutputStoreRegistry();
});

describe("output panel copy actions", () => {
  it("copies output through the bridge clipboard command", async () => {
    seedStore();
    const copyText = vi.fn(async () => {});
    const writeText = stubClipboard(async () => {});
    const wrapper = mountPanel({ copyText });
    await flushPromises();

    await copyButton(wrapper).trigger("click");
    await flushPromises();

    expect(copyText).toHaveBeenCalledTimes(1);
    expect(copyText).toHaveBeenCalledWith(expect.stringContaining("hello output"));
    expect(writeText).not.toHaveBeenCalled();
    expect(wrapper.find('[role="alert"]').exists()).toBe(false);
  });

  it("falls back to the browser clipboard when the bridge rejects", async () => {
    seedStore();
    const copyText = vi.fn(async () => {
      throw new Error("clipboard command unavailable");
    });
    const writeText = stubClipboard(async () => {});
    const wrapper = mountPanel({ copyText });
    await flushPromises();

    await copyButton(wrapper).trigger("click");
    await flushPromises();

    expect(copyText).toHaveBeenCalledTimes(1);
    expect(writeText).toHaveBeenCalledTimes(1);
    expect(writeText).toHaveBeenCalledWith(expect.stringContaining("hello output"));
    expect(wrapper.find('[role="alert"]').exists()).toBe(false);
  });

  it("keeps a copy failure visible after the short flash expires", async () => {
    vi.useFakeTimers();
    seedStore();
    const copyText = vi.fn(async () => {
      throw new Error("桥接不可用");
    });
    stubClipboard(async () => {
      throw new Error("permission denied");
    });
    const wrapper = mountPanel({ copyText });
    await flushPromises();

    await copyButton(wrapper).trigger("click");
    await flushPromises();

    const alert = wrapper.get('[role="alert"]');
    expect(alert.text()).toContain("复制失败");
    expect(alert.text()).toContain("permission denied");

    vi.advanceTimersByTime(5000);
    await flushPromises();
    expect(wrapper.get('[role="alert"]').text()).toContain("复制失败");
  });

  it("copies an artifact path through the bridge clipboard command", async () => {
    const store = getOutputStore(ROOT, "Demo");
    store.setCollapsed(false);
    store.setArtifacts([
      { name: "sample.png", path: ARTIFACT_PATH, size: 10, runId: "run-1" },
    ]);
    store.setTab("artifacts");
    const copyText = vi.fn(async () => {});
    const writeText = stubClipboard(async () => {});
    const wrapper = mountPanel({ copyText });
    await flushPromises();

    await wrapper
      .get('button[aria-label="复制 sample.png 的路径"]')
      .trigger("click");
    await flushPromises();

    expect(copyText).toHaveBeenCalledWith(ARTIFACT_PATH);
    expect(writeText).not.toHaveBeenCalled();
  });
});
