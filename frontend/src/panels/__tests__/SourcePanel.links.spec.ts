import { flushPromises, shallowMount } from "@vue/test-utils";
import { reactive } from "vue";
import { afterEach, expect, it, vi } from "vitest";
import SourcePanel from "../SourcePanel.vue";
import { WorkspaceKey } from "../../composables/useWorkspace";
import { BridgeKey } from "../../lib/bridge";
import type { TheoryLink } from "../../lib/types";

vi.mock("../../lib/monaco", () => ({ MONACO_THEME: "heron-workbench", monaco: { editor: { getEditors: () => [] } } }));

afterEach(() => localStorage.clear());
vi.stubGlobal("ResizeObserver", class {
  observe() {}
  disconnect() {}
});

interface PanelView {
  file: {
    regions: unknown[];
    links: TheoryLink[];
    evidence: unknown[];
  };
  hash: string;
}

interface PanelSetup {
  linksView: PanelView | null;
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { promise, resolve, reject };
}

function makeView(path: string): PanelView {
  const quote = { text: "Theory", prefix: "", suffix: "", ordinal: 1, hash: "" };
  return {
    file: {
      regions: [],
      links: [{
        id: "lnk_a", regionId: null, muted: false, role: "implements", note: "",
        source: "user", review: "confirmed", createdAt: "", updatedAt: "",
        theory: { path: "theory/a.md", heading: [], quote },
        code: { path, start: 1, end: 1, snippet: "target", hash: "", language: null, symbol: null },
      }],
      evidence: [],
    },
    hash: path,
  };
}

it("disables copying the old file while another file or project loads", async () => {
  const state = reactive({
    project: { root: "project-a", codeRoots: ["code"] },
    selectedPath: "code/a.py", openPaths: ["code/a.py", "code/b.py"],
    file: { path: "code/a.py", content: "target" }, fileLoading: false, treeLoading: false,
    activeLine: 1, codeSelection: null, theoryPaths: [], theoryPath: null, tree: null,
  });
  const wrapper = shallowMount(SourcePanel, {
    global: { provide: { [WorkspaceKey]: { state }, [BridgeKey]: {} } },
  });
  await flushPromises();
  const setup = (wrapper.vm.$ as unknown as { setupState: { canCopyLocation: (path: string, root: string) => boolean } }).setupState;
  expect(setup.canCopyLocation("code/a.py", "project-a")).toBe(true);
  state.selectedPath = "code/b.py";
  state.fileLoading = true;
  expect(setup.canCopyLocation("code/a.py", "project-a")).toBe(false);
  state.project = { root: "project-b", codeRoots: ["code"] };
  state.selectedPath = "code/a.py";
  state.treeLoading = true;
  state.fileLoading = false;
  expect(setup.canCopyLocation("code/a.py", "project-b")).toBe(false);
  wrapper.unmount();
});

it("ignores late success and failure from the previous project", async () => {
  const state = reactive({
    project: { root: "project-a", codeRoots: ["code"] },
    selectedPath: "code/a.py",
    openPaths: ["code/a.py"],
    file: { path: "code/a.py", content: "target" },
    activeLine: 1,
    codeSelection: null,
    theoryPaths: [],
    theoryPath: null,
    tree: null,
  });
  const oldSuccess = deferred<PanelView>();
  const oldFailure = deferred<PanelView>();
  const loadTheoryLinks = vi.fn()
    .mockReturnValueOnce(oldSuccess.promise)
    .mockReturnValueOnce(oldFailure.promise)
    .mockResolvedValueOnce(makeView("code/new.py"));
  const wrapper = shallowMount(SourcePanel, {
    global: {
      provide: {
        [WorkspaceKey]: { state },
        [BridgeKey]: { loadTheoryLinks },
      },
    },
  });
  await flushPromises();
  window.dispatchEvent(new Event("heron-links-changed"));
  await flushPromises();
  expect(loadTheoryLinks).toHaveBeenCalledTimes(2);

  state.project = { root: "project-b", codeRoots: ["code"] };
  await flushPromises();
  const setup = (wrapper.vm.$ as unknown as { setupState: PanelSetup }).setupState;
  expect(setup.linksView?.file.links[0].code.path).toBe("code/new.py");

  oldSuccess.resolve(makeView("code/old-success.py"));
  await flushPromises();
  expect(setup.linksView?.file.links[0].code.path).toBe("code/new.py");
  oldFailure.reject(new Error("old project failed"));
  await flushPromises();
  expect(setup.linksView?.file.links[0].code.path).toBe("code/new.py");
  wrapper.unmount();
});
