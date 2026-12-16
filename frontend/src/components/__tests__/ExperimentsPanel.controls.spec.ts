import { mount } from "@vue/test-utils";
import { expect, it, vi } from "vitest";
import { reactive, computed } from "vue";

const holder: { current: Record<string, unknown> } = { current: {} as Record<string, unknown> };

function makeRun(status: string, id = status === "running" ? "run-active" : "run-old") {
  return {
    id, status, validationStatus: "not_run", parametersJson: "{}", environmentJson: "{}",
    runDir: "C:/runs/x", revision: "abc", revisionKind: "content_hash", dirty: false,
    exitCode: null, error: null, createdAt: 1, startedAt: 2, finishedAt: null,
  };
}

function makeState(overrides: Record<string, unknown> = {}) {
  return {
    projectRoot: "C:/project", tab: "run", error: null, configState: "ready",
    config: { experimentId: "demo", runnerKind: "executable", parameters: [], outputs: [] },
    configError: null, environment: null, environmentPhase: "checked", environmentError: null,
    environmentDirty: false, submitting: false, canceling: false, validation: { valid: true },
    draft: {}, inputLabels: {}, selectingInput: null, historyLoading: false, detailLoading: false,
    detailErrors: {}, runs: [makeRun("running"), makeRun("succeeded")], run: makeRun("running"),
    events: [], artifacts: [], metrics: [], stdout: "", stderr: "", preview: null,
    previewLoading: false, exportedPath: null,
    ...overrides,
  };
}

vi.mock("../../composables/useExperiments", () => ({
  experimentDurationLabel: () => "1 秒",
  useExperiments: () => {
    const s = holder.current;
    const noop = vi.fn();
    return {
      state: s,
      parameters: computed(() => []),
      activeRun: computed(() => true),
      runningRun: computed(() => (s.runs as { status: string }[])[0]),
      canRun: computed(() => false),
      runDisabledReason: computed(() => "已有运行正在进行（run-active），请等待结束或取消"),
      interfaceMissing: computed(() => []),
      checkEnvironment: noop, configureInterpreter: noop, markInterpreterDraft: noop,
      pickInterpreter: noop, start: noop, dispose: noop, setTab: noop, updateDraft: noop,
      selectInput: noop, submit: noop, cancel: noop, selectRun: noop, retryDetails: noop,
      refresh: noop, previewArtifact: noop, closePreview: noop, exportArtifact: noop,
      clearError: noop,
    };
  },
}));

const { default: ExperimentsPanel } = await import("../../panels/ExperimentsPanel.vue");
const { WorkspaceKey } = await import("../../composables/useWorkspace");

function mountPanel(overrides: Record<string, unknown> = {}) {
  holder.current = reactive(makeState(overrides));
  const workspace = reactive({
    state: { project: { root: "C:/project" }, experimentPaths: [], experimentPath: null, experimentLoading: false, experimentError: null },
  });
  return mount(ExperimentsPanel, {
    props: { workspace: workspace as never },
    global: { provide: { [WorkspaceKey as symbol]: workspace } },
  });
}

it("running run shows progress copy instead of the terminal empty copy", () => {
  const text = mountPanel().text();
  expect(text).not.toContain("本次运行没有登记指标。");
  expect(text).not.toContain("本次运行没有登记产物。");
  expect(text).toContain("运行结束后生成");
});

it("offers quick image previews for the selected run and keeps other artifacts for export", () => {
  const wrapper = mountPanel({
    run: { ...makeRun("succeeded"), validationStatus: "passed" },
    artifacts: [
      { name: "fig", path: "plots/fig.png", format: "png", size: 5 },
      { name: "data", path: "metrics.json", format: "json", size: 5 },
    ],
  });
  expect(wrapper.get(".exp-sticky-controls").text()).toContain("查看结果");
  expect(wrapper.findAll(".exp-image-choice").map(button => button.text())).toEqual(["fig"]);
  expect(wrapper.get(".exp-run-head").text()).not.toContain("验证 验证");
  expect(wrapper.findAll(".exp-artifact")).toHaveLength(2);
});

it("retry button only appears when detail errors are present", () => {
  const clean = mountPanel();
  expect(clean.findAll("button").some((item) => item.text() === "重新读取详情")).toBe(false);
  const broken = mountPanel({ detailErrors: { metrics: "read failed" } });
  expect(broken.findAll("button").some((item) => item.text() === "重新读取详情")).toBe(true);
});
