import { flushPromises, mount } from "@vue/test-utils";
import { defineComponent, provide, reactive, ref } from "vue";
import { describe, expect, it, vi } from "vitest";
import AlgorithmsView from "../../../components/AlgorithmsView.vue";
import {
  NavigationKey,
  type NavigationApi,
} from "../../../composables/useNavigation";
import {
  WorkspaceKey,
  type WorkspaceApi,
} from "../../../composables/useWorkspace";
import { BridgeKey } from "../../../lib/bridge";
import type { Bridge, ProjectTree } from "../../../lib/types";
import { AlgorithmIndexKey, useAlgorithmIndex } from "../useAlgorithmIndex";

const MODULE_SOURCE =
  '"""Module."""\ndef solve():\n    """Solve."""\n    return 1\n';

function projectTree(): ProjectTree {
  return {
    entries: [{ path: "code/solve.py", kind: "file", size: 10 }],
    truncated: false,
  };
}

function harness(tree: ProjectTree | null) {
  const state = reactive({
    project: { root: "C:/project", codeRoots: ["code"] },
    tree,
  });
  const workspace = { state } as unknown as WorkspaceApi;
  const readProjectFile = vi.fn(async (path: string) => ({
    path,
    content: MODULE_SOURCE,
  }));
  const bridge = { readProjectFile } as unknown as Bridge;
  const navigation = {
    algorithmId: ref<string | null>(null),
    selectAlgorithm: vi.fn(),
    openCode: vi.fn(),
    openTheory: vi.fn(),
  };
  const index = useAlgorithmIndex(workspace, bridge);
  const Harness = defineComponent({
    props: { open: { type: Boolean, default: false } },
    components: { AlgorithmsView },
    setup() {
      provide(WorkspaceKey, workspace);
      provide(BridgeKey, bridge);
      provide(NavigationKey, navigation as unknown as NavigationApi);
      provide(AlgorithmIndexKey, index);
    },
    template: `<AlgorithmsView v-if="open" />`,
  });
  return { state, readProjectFile, index, Harness };
}

describe("lazy algorithm index", () => {
  it("does not build on workspace mount and builds when the surface opens", async () => {
    const { state, readProjectFile, index, Harness } = harness(projectTree());
    const wrapper = mount(Harness, { props: { open: false } });
    await flushPromises();

    // The project tree is already available, but no surface has been opened.
    state.tree = projectTree();
    await flushPromises();
    expect(readProjectFile).not.toHaveBeenCalled();
    expect(index.state.index).toBeNull();

    wrapper.setProps({ open: true });
    await flushPromises();
    expect(readProjectFile).toHaveBeenCalledWith("code/solve.py");
    expect(index.state.index?.modules.map((module) => module.path)).toEqual([
      "code/solve.py",
    ]);
    wrapper.unmount();
  });

  it("builds once the tree arrives when the surface opened first", async () => {
    const { state, readProjectFile, index, Harness } = harness(null);
    const wrapper = mount(Harness, { props: { open: true } });
    await flushPromises();
    expect(readProjectFile).not.toHaveBeenCalled();
    expect(index.state.loading).toBe(false);

    state.tree = projectTree();
    await flushPromises();
    expect(readProjectFile).toHaveBeenCalledWith("code/solve.py");
    expect(index.state.index).not.toBeNull();
    wrapper.unmount();
  });

  it("keeps rebuilding after a project refresh once built", async () => {
    const { state, readProjectFile, index, Harness } = harness(projectTree());
    const wrapper = mount(Harness, { props: { open: true } });
    await flushPromises();
    expect(readProjectFile).toHaveBeenCalledTimes(1);

    await index.ensure();
    expect(readProjectFile).toHaveBeenCalledTimes(1);

    state.tree = projectTree();
    await flushPromises();
    expect(readProjectFile).toHaveBeenCalledTimes(2);
    wrapper.unmount();
  });
});
