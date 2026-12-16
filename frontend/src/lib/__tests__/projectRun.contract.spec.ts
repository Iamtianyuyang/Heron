import { afterEach, expect, expectTypeOf, it, vi } from "vitest";
import { commands } from "../bindings";
import {
  createProjectRunAdapter,
  PROJECT_RUN_COMMANDS,
  projectRunCommandName,
  type CommandRegistry,
} from "../projectRun";

afterEach(() => vi.unstubAllGlobals());

it("normalizes absent progress and message in a live event, preserving a later zero", async () => {
  vi.stubGlobal("__TAURI_INTERNALS__", { transformCallback: () => 1 });
  const event = { seq: 1, ts: 2, event_type: "progress", synthetic: false };
  const adapter = createProjectRunAdapter({
    ...commands,
    async startProjectRun(_, channel) {
      channel.onmessage(event);
      channel.onmessage({ ...event, seq: 2, progress: 0, message: "" });
      throw new Error("runner stopped");
    },
  });
  const onEvent = vi.fn();
  await expect(adapter.startRun({ parameters: {}, onEvent })).rejects.toThrow("runner stopped");
  expect(onEvent).toHaveBeenNthCalledWith(1, {
    seq: 1, ts: 2, type: "progress", progress: null, message: null, synthetic: false,
  });
  expect(onEvent).toHaveBeenNthCalledWith(2, {
    seq: 2, ts: 2, type: "progress", progress: 0, message: "", synthetic: false,
  });
});

it("checks project run signatures against the generated commands, even for substitutes", () => {
  expectTypeOf<Required<CommandRegistry>>().toEqualTypeOf<
    Pick<typeof commands, (typeof PROJECT_RUN_COMMANDS)[number]>
  >();
});

it("refuses an incomplete run adapter before making any desktop calls", async () => {
  const adapter = createProjectRunAdapter({ ...commands, getProjectRunMetrics: undefined });
  expect(adapter.kind).toBe("unavailable");
  expect(adapter.missing).toEqual(["getProjectRunMetrics"]);
  // The panel renders missing names separately from the general error.
  expect(adapter.missing.map(projectRunCommandName)).toEqual(["get_project_run_metrics"]);
  await expect(adapter.getMetrics("run-1")).rejects.toThrow(adapter.reason!);
});
