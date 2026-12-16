import test from "node:test";
import assert from "node:assert/strict";
import {
  applyExperimentFeed,
  createExperimentFeedCursor,
} from "../src/composables/experimentFeedBridge.ts";
import type { ExperimentFeedState } from "../src/composables/experimentFeed.ts";
import {
  createOutputStore,
  formatLogTime,
  formatRunDuration,
} from "../src/composables/useOutput.ts";

// The protocol carries epoch seconds while the output store keeps epoch
// milliseconds. Pin the zone so the rendered local clock is deterministic.
process.env.TZ = "Asia/Shanghai";

function feed(
  overrides: Partial<ExperimentFeedState> = {},
): ExperimentFeedState {
  return {
    projectRoot: "C:/projects/ddpm",
    runId: null,
    status: "idle",
    validationStatus: null,
    message: null,
    events: [],
    eventsEpoch: 0,
    stdout: "",
    stderr: "",
    stdoutError: null,
    stderrError: null,
    startedAt: null,
    eventsTruncated: false,
    eventsDropped: 0,
    artifacts: [],
    parametersJson: null,
    environmentJson: null,
    updatedAt: 1_000,
    ...overrides,
  };
}

function makeStore() {
  return createOutputStore("C:/projects/ddpm", "DDPM", {
    storage: null,
    now: () => 1_000,
  });
}

test("mirrors a live run, streamed logs, events, and artifacts", () => {
  const store = makeStore();
  const cursor = createExperimentFeedCursor();
  const state = feed({
    status: "running",
    runId: "run-1",
    message: "training",
    events: [
      {
        seq: 1,
        ts: 1_000,
        type: "progress",
        progress: 0.5,
        message: "step 50",
      },
    ],
    stdout: "hello\n",
    stderr: "bad\n",
    artifacts: [
      {
        name: "preview.png",
        path: "artifacts/preview.png",
        size: 2048,
        sha256: "abc",
      },
    ],
    updatedAt: 1_100,
  });

  applyExperimentFeed(store, state, cursor);
  store.flushNow();

  assert.equal(store.state.run?.id, "run-1");
  assert.equal(store.state.run?.status, "running");
  assert.equal(store.state.executor.status, "ready");
  assert.deepEqual(
    store.state.logs.map((entry) => [entry.level, entry.source, entry.text]),
    [
      ["info", "实验 · progress", "step 50"],
      ["info", "stdout", "hello"],
      ["error", "stderr", "bad"],
    ],
  );
  assert.deepEqual(store.state.artifacts.map((item) => item.name), [
    "preview.png",
  ]);
  assert.equal(store.state.artifacts[0].runId, "run-1");
});

test("applies new chunks once and finishes the same run", () => {
  const store = makeStore();
  const cursor = createExperimentFeedCursor();
  const state = feed({
    status: "running",
    runId: "run-2",
    stdout: "first\n",
    updatedAt: 1_000,
  });

  applyExperimentFeed(store, state, cursor);
  applyExperimentFeed(store, state, cursor);
  store.flushNow();
  assert.deepEqual(
    store.state.logs.filter((entry) => entry.source === "stdout").map((e) => e.text),
    ["first"],
  );

  state.stdout = "first\nsecond\n";
  state.updatedAt = 1_500;
  applyExperimentFeed(store, state, cursor);
  store.flushNow();
  assert.deepEqual(
    store.state.logs.filter((entry) => entry.source === "stdout").map((e) => e.text),
    ["first", "second"],
  );

  state.status = "succeeded";
  state.message = null;
  state.updatedAt = 2_000;
  applyExperimentFeed(store, state, cursor);
  store.flushNow();
  assert.equal(store.state.run?.status, "succeeded");
  assert.equal(store.state.run?.finishedAt, 2_000);
});

test("retrying either log stream keeps the existing output and appends only new lines", () => {
  for (const stream of ["stdout", "stderr"] as const) {
    const store = makeStore();
    const cursor = createExperimentFeedCursor();
    const state = feed({ status: "succeeded", runId: "retry" });
    const publish = (text: string, error: string | null) => {
      state[stream] = text;
      state[`${stream}Error`] = error;
      applyExperimentFeed(store, state, cursor);
      store.flushNow();
      return store.state.logs.filter((line) => line.source === stream).map((line) => line.text);
    };
    assert.deepEqual(publish("first\n", null), ["first"]);
    assert.deepEqual(publish("", "read failed"), ["first"]);
    assert.deepEqual(publish("first\nsecond\n", null), ["first", "second"], stream);
  }
});

test("maps the backend cancel spelling and failure message", () => {
  const store = makeStore();
  const cursor = createExperimentFeedCursor();
  const state = feed({
    status: "running",
    runId: "run-3",
    updatedAt: 1_000,
  });
  applyExperimentFeed(store, state, cursor);

  state.status = "canceled";
  state.message = "用户取消";
  state.updatedAt = 1_800;
  applyExperimentFeed(store, state, cursor);
  store.flushNow();

  assert.equal(store.state.run?.status, "cancelled");
  assert.equal(store.state.run?.error, "用户取消");
  assert.ok(
    store.state.logs.some((entry) => entry.text === "用户取消"),
  );
});

test("drops mirrored event logs when the feed clears its events", () => {
  const store = makeStore();
  const cursor = createExperimentFeedCursor();
  const state = feed({
    status: "running",
    runId: "run-4",
    events: [
      {
        seq: 1,
        ts: 1_000,
        type: "progress",
        progress: 0.5,
        message: "start",
      },
    ],
    stdout: "out\n",
    updatedAt: 1_200,
  });

  applyExperimentFeed(store, state, cursor);
  store.flushNow();
  assert.deepEqual(
    store.state.logs.map((entry) => [entry.source, entry.text]),
    [
      ["实验 · progress", "start"],
      ["stdout", "out"],
    ],
  );

  state.events = [];
  state.eventsEpoch = 1;
  state.updatedAt = 1_300;
  applyExperimentFeed(store, state, cursor);
  store.flushNow();
  assert.deepEqual(
    store.state.logs.map((entry) => [entry.source, entry.text]),
    [["stdout", "out"]],
  );

  // The same sequence may be published again after the clear.
  state.events = [
    {
      seq: 1,
      ts: 1_400,
      type: "progress",
      progress: 1,
      message: "start again",
    },
  ];
  state.updatedAt = 1_400;
  applyExperimentFeed(store, state, cursor);
  store.flushNow();
  assert.deepEqual(
    store.state.logs.map((entry) => [entry.source, entry.text]),
    [
      ["stdout", "out"],
      ["实验 · progress", "start again"],
    ],
  );
});

test("drops queued event logs when the feed clears before the drawer flushes", () => {
  const store = makeStore();
  const cursor = createExperimentFeedCursor();
  const state = feed({
    status: "running",
    runId: "run-5",
    events: [
      {
        seq: 2,
        ts: 1_000,
        type: "progress",
        progress: 0.5,
        message: "queued-start",
      },
    ],
    stdout: "out\n",
    updatedAt: 1_200,
  });

  applyExperimentFeed(store, state, cursor);
  state.events = [];
  state.eventsEpoch = 1;
  state.updatedAt = 1_300;
  applyExperimentFeed(store, state, cursor);
  store.flushNow();

  assert.deepEqual(
    store.state.logs.map((entry) => [entry.source, entry.text]),
    [["stdout", "out"]],
  );
});

test("ignores another project's feed and reports an unavailable executor", () => {
  const store = makeStore();
  const cursor = createExperimentFeedCursor();

  applyExperimentFeed(
    store,
    feed({
      projectRoot: "C:/projects/other",
      status: "running",
      runId: "other-run",
    }),
    cursor,
  );
  assert.equal(store.state.run, null);

  applyExperimentFeed(
    store,
    feed({ status: "unavailable", message: "没有执行器" }),
    cursor,
  );
  assert.equal(store.state.executor.status, "unavailable");
  assert.equal(store.state.executor.detail, "没有执行器");
});

test("converts protocol event seconds to output-store milliseconds", () => {
  const store = makeStore();
  const cursor = createExperimentFeedCursor();
  const state = feed({
    status: "running",
    runId: "run-seconds",
    events: [
      {
        seq: 1,
        ts: 1796940752.752,
        type: "progress",
        progress: 0.5,
        message: "clock check",
      },
    ],
    updatedAt: 1796940753000,
  });

  applyExperimentFeed(store, state, cursor);
  store.flushNow();

  const entry = store.state.logs.find(
    (item) => item.source === "实验 · progress",
  );
  assert.equal(entry?.time, 1796940752752);
  assert.equal(formatLogTime(entry!.time), "06:12:32.752");
  assert.ok(store.toText().includes("[06:12:32.752]"));
});

test("falls back to the millisecond feed stamp when an event has no timestamp", () => {
  const store = makeStore();
  const cursor = createExperimentFeedCursor();
  const state = feed({
    status: "running",
    runId: "run-no-ts",
    events: [
      {
        seq: 1,
        ts: null,
        type: "progress",
        progress: 0.5,
        message: "no ts",
      },
    ],
    updatedAt: 1796940753000,
  });

  applyExperimentFeed(store, state, cursor);
  store.flushNow();

  const entry = store.state.logs.find(
    (item) => item.source === "实验 · progress",
  );
  assert.equal(entry?.time, 1796940753000);
});

test("beginRun uses the run record start time", () => {
  const store = makeStore();
  const cursor = createExperimentFeedCursor();
  const state = feed({
    status: "running",
    runId: "run-start-ms",
    events: [
      {
        seq: 0,
        ts: 1796940752.752,
        type: "progress",
        progress: 0,
        message: "start",
      },
    ],
    startedAt: 1796940752752,
    updatedAt: 1796940753000,
  });

  applyExperimentFeed(store, state, cursor);
  assert.equal(store.state.run?.startedAt, 1796940752752);

  state.status = "succeeded";
  state.updatedAt = 1796940754152;
  applyExperimentFeed(store, state, cursor);
  store.flushNow();
  assert.equal(store.state.run?.finishedAt, 1796940754152);
  assert.equal(formatRunDuration(store.state.run!), "1.4 秒");
});

test("duration uses the run record start, not tail events or updatedAt", () => {
  for (const events of [[], [
    { seq: 3, ts: 1796940758.738, type: "progress", progress: 0.5, message: "tail" },
  ]]) {
    const store = makeStore();
    const cursor = createExperimentFeedCursor();
    const state = feed({
      status: "succeeded",
      runId: "project-start",
      events: events as ExperimentFeedState["events"],
      startedAt: 1796940756904,
      updatedAt: 1796940759204,
    });
    applyExperimentFeed(store, state, cursor);
    store.flushNow();
    assert.equal(store.state.run?.startedAt, 1796940756904);
    assert.equal(store.state.run?.finishedAt, 1796940759204);
    assert.equal(formatRunDuration(store.state.run!), "2.3 秒");
  }
});

test("unknown run start shows a placeholder instead of a guessed duration", () => {
  const store = makeStore();
  const cursor = createExperimentFeedCursor();
  const state = feed({
    status: "succeeded",
    runId: "project-unknown-start",
    events: [],
    startedAt: null,
    updatedAt: 1796940759204,
  });
  applyExperimentFeed(store, state, cursor);
  store.flushNow();
  assert.equal(formatRunDuration(store.state.run!), "—");
});
test("the feed event list is bounded and the drawer shows a truncation entry", async () => {
  const { experimentFeed, appendFeedEvent, resetExperimentFeed, publishFeedRun } = await import("../src/composables/experimentFeed.ts");
  resetExperimentFeed("C:/projects/ddpm", "running", null);
  publishFeedRun({ id: "feed-run", status: "running", validationStatus: "not_run", parametersJson: "{}", environmentJson: "{}", error: null, startedAt: 1000 } as never);
  for (let seq = 0; seq < 300; seq += 1) {
    appendFeedEvent({ seq, ts: 1000 + seq, type: "message", progress: null, message: "event " + seq });
  }
  assert.equal(experimentFeed.events.length, 256);
  assert.equal(experimentFeed.eventsTruncated, true);
  assert.equal(experimentFeed.eventsDropped, 44);
  const store = makeStore();
  const cursor = createExperimentFeedCursor();
  applyExperimentFeed(store, experimentFeed, cursor);
  store.flushNow();
  const truncation = store.state.logs.find((entry) => entry.source.includes("截断"));
  assert.ok(truncation, "no visible truncation entry");
  assert.match(truncation.text, /44/);
});
