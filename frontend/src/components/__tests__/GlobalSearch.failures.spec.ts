import { afterEach, describe, expect, it, vi } from "vitest";
import { enableAutoUnmount, flushPromises, mount } from "@vue/test-utils";
import { reactive } from "vue";
import GlobalSearch from "../GlobalSearch.vue";
import { NavigationKey } from "../../composables/useNavigation";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { BridgeKey } from "../../lib/bridge";

enableAutoUnmount(afterEach);

function mountSearch(impl: {
  search: (q: string) => Promise<unknown>;
  links: () => Promise<unknown>;
}) {
  const navigation = { openTheory: vi.fn(), openExperiment: vi.fn(), openCode: vi.fn() };
  const workspace = reactive({
    state: {
      project: { root: "/work/demo" },
      tree: {
        truncated: false,
        entries: [{ path: "code/ddpm.py", kind: "file", size: 10 }],
      },
    },
  });
  const bridge = { searchProject: impl.search, loadTheoryLinks: impl.links };
  const wrapper = mount(GlobalSearch, {
    props: { open: true },
    global: { provide: { [WorkspaceKey]: workspace, [NavigationKey]: navigation, [BridgeKey]: bridge } },
  });
  return { wrapper, navigation };
}

const linksOk = async () => ({
  file: {
    regions: [
      {
        id: "reg_1",
        theory: { path: "theory/ddpm.md", start: { text: "训练目标 quote" } },
        label: "训练目标",
        summary: "summary",
        muted: false,
      },
    ],
    links: [],
  },
});

describe("GlobalSearch per-class failures", () => {
  it("does not show the zero-match copy while a source is loading", async () => {
    const search = vi.fn(() => new Promise<unknown>(() => {}));
    const { wrapper } = mountSearch({ search, links: linksOk });
    await flushPromises();
    await wrapper.get("input").setValue("zz");
    await new Promise((r) => setTimeout(r, 250));
    expect(wrapper.text()).not.toContain("没有匹配的文件、区域或内容。");
    expect(wrapper.text()).toContain("正在搜索");
  });

  it("keeps file results and offers retry when content search fails", async () => {
    let calls = 0;
    const search = vi.fn(async () => {
      calls += 1;
      if (calls === 1) throw new Error("search backend down");
      return [{ path: "code/ddpm.py", line: 3, text: "def solve():" }];
    });
    const { wrapper } = mountSearch({ search, links: linksOk });
    await flushPromises();
    await wrapper.get("input").setValue("ddpm");
    await new Promise((r) => setTimeout(r, 250));
    expect(wrapper.text()).toContain("code/ddpm.py");
    expect(wrapper.text()).not.toContain("没有匹配的文件、区域或内容。");
    const retry = wrapper.findAll("button").find((b) => b.text().includes("重试内容搜索"));
    expect(retry).toBeTruthy();
    await retry!.trigger("click");
    await flushPromises();
    await new Promise((r) => setTimeout(r, 200));
    expect(wrapper.findAll("button").some((b) => b.text().includes("重试内容搜索"))).toBe(false);
  });

  it("shows a region failure without hiding file or content results", async () => {
    const search = vi.fn(async () => [{ path: "code/ddpm.py", line: 3, text: "def ddpm():" }]);
    const links = vi.fn(async () => { throw new Error("links down"); });
    const { wrapper } = mountSearch({ search, links });
    await flushPromises();
    await wrapper.get("input").setValue("ddpm");
    await new Promise((r) => setTimeout(r, 250));
    expect(wrapper.text()).toContain("code/ddpm.py");
    expect(wrapper.text()).toContain("区域");
    expect(wrapper.findAll("button").some((b) => b.text().includes("重试区域搜索"))).toBe(true);
    expect(wrapper.text()).not.toContain("没有匹配的文件、区域或内容。");
  });

  it("never shows the zero-match copy when both sources fail", async () => {
    const search = vi.fn(async () => { throw new Error("down"); });
    const links = vi.fn(async () => { throw new Error("down"); });
    const { wrapper } = mountSearch({ search, links });
    await flushPromises();
    await wrapper.get("input").setValue("zzz");
    await new Promise((r) => setTimeout(r, 250));
    expect(wrapper.text()).not.toContain("没有匹配的文件、区域或内容。");
    expect(wrapper.text()).toContain("结果可能不完整");
  });

  it("shows the zero-match copy only when every source succeeds", async () => {
    const search = vi.fn(async () => []);
    const { wrapper } = mountSearch({ search, links: linksOk });
    await flushPromises();
    await wrapper.get("input").setValue("zzz");
    await new Promise((r) => setTimeout(r, 250));
    expect(wrapper.text()).toContain("没有匹配的文件、区域或内容。");
  });
});
