import { afterEach, describe, expect, it, vi } from "vitest";
import { enableAutoUnmount, mount } from "@vue/test-utils";
import { reactive } from "vue";
import GlobalSearch from "../GlobalSearch.vue";
import { NavigationKey } from "../../composables/useNavigation";
import { WorkspaceKey } from "../../composables/useWorkspace";

enableAutoUnmount(afterEach);

function mountSearch() {
  const navigation = {
    openTheory: vi.fn(),
    openExperiment: vi.fn(),
    openCode: vi.fn(),
  };
  const workspace = reactive({
    state: {
      tree: {
        truncated: false,
        entries: [
          { path: "code/ddpm.py", kind: "file", size: 10 },
          { path: "papers/ddpm.pdf", kind: "file", size: 10 },
          { path: "theory/ddpm.md", kind: "file", size: 10 },
        ],
      },
    },
  });
  const wrapper = mount(GlobalSearch, {
    props: { open: true },
    global: {
      provide: {
        [WorkspaceKey]: workspace,
        [NavigationKey]: navigation,
      },
    },
  });
  return { wrapper, navigation };
}

describe("GlobalSearch paper PDFs", () => {
  it("lists a paper PDF and labels it as a paper", async () => {
    const { wrapper } = mountSearch();
    await wrapper.get("input").setValue("ddpm.pdf");
    const results = wrapper.findAll(".search-result");
    expect(results).toHaveLength(1);
    expect(results[0].text()).toContain("papers/ddpm.pdf");
    expect(results[0].text()).toContain("论文");
  });

  it("opens a PDF through theory navigation", async () => {
    const { wrapper, navigation } = mountSearch();
    await wrapper.get("input").setValue("ddpm.pdf");
    await wrapper.findAll(".search-result")[0].trigger("click");
    expect(navigation.openTheory).toHaveBeenCalledWith("papers/ddpm.pdf");
    expect(navigation.openCode).not.toHaveBeenCalled();
  });
});
