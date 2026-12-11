import { flushPromises, mount } from "@vue/test-utils";
import { reactive, ref } from "vue";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  NavigationKey,
  type NavigationApi,
} from "../../../composables/useNavigation";
import {
  WorkspaceKey,
  type WorkspaceApi,
} from "../../../composables/useWorkspace";
import { BridgeKey } from "../../../lib/bridge";
import type { Bridge } from "../../../lib/types";
import AlgorithmExplorer from "../AlgorithmExplorer.vue";

const MODULE_SOURCE =
  '"""Module."""\ndef solve():\n    """Solve."""\n    return 1\n';

class FakeIntersectionObserver {
  static instances: FakeIntersectionObserver[] = [];

  readonly callback: IntersectionObserverCallback;
  target: Element | null = null;
  disconnected = false;

  constructor(callback: IntersectionObserverCallback) {
    this.callback = callback;
    FakeIntersectionObserver.instances.push(this);
  }

  observe(target: Element) {
    this.target = target;
  }

  unobserve() {}

  disconnect() {
    this.disconnected = true;
  }

  takeRecords(): IntersectionObserverEntry[] {
    return [];
  }

  intersect(isIntersecting: boolean) {
    this.callback(
      [{ isIntersecting } as IntersectionObserverEntry],
      this as unknown as IntersectionObserver,
    );
  }
}

afterEach(() => {
  FakeIntersectionObserver.instances = [];
  vi.unstubAllGlobals();
});

function mountExplorer() {
  const state = reactive({
    busy: false,
    treeLoading: false,
    tree: {
      entries: [{ path: "code/solve.py", kind: "file", size: 10 }],
      truncated: false,
    },
    error: null,
    project: { root: "C:/project", codeRoots: ["code"] },
  });
  const workspace = { state } as unknown as WorkspaceApi;
  const readProjectFile = vi.fn(async (path: string) => ({
    path,
    content: MODULE_SOURCE,
  }));
  const bridge = { readProjectFile } as unknown as Bridge;
  const navigation = {
    algorithmId: ref<string | null>(null),
    openAlgorithm: vi.fn(),
  };
  const wrapper = mount(AlgorithmExplorer, {
    global: {
      provide: {
        [WorkspaceKey]: workspace,
        [BridgeKey]: bridge,
        [NavigationKey]: navigation as unknown as NavigationApi,
      },
    },
  });
  return { wrapper, readProjectFile };
}

describe("algorithm explorer lazy index", () => {
  it("builds only when the tab becomes visible", async () => {
    vi.stubGlobal("IntersectionObserver", FakeIntersectionObserver);
    const { wrapper, readProjectFile } = mountExplorer();
    await flushPromises();

    const observer = FakeIntersectionObserver.instances[0];
    expect(observer?.target).not.toBeNull();
    expect(readProjectFile).not.toHaveBeenCalled();

    observer.intersect(false);
    await flushPromises();
    expect(readProjectFile).not.toHaveBeenCalled();

    observer.intersect(true);
    await flushPromises();
    expect(readProjectFile).toHaveBeenCalledWith("code/solve.py");
    expect(observer.disconnected).toBe(true);
    wrapper.unmount();
  });

  it("falls back to building on mount without IntersectionObserver", async () => {
    const { wrapper, readProjectFile } = mountExplorer();
    await flushPromises();
    expect(readProjectFile).toHaveBeenCalledWith("code/solve.py");
    wrapper.unmount();
  });
});
