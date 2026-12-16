import type { DeepReadonly } from "vue";
import type { ExperimentFeedState, FeedStatus } from "./experimentFeed";
import type { OutputLevel, OutputStore } from "./useOutput";

const EVENT_LOG_SOURCE_PREFIX = "实验 · ";

export interface ExperimentFeedCursor {
  runId: string | null;
  stdout: number;
  stderr: number;
  seen: Set<number>;
  eventsEpoch: number;
  feedDropped: number;
  status: FeedStatus;
  finished: boolean;
}

export function createExperimentFeedCursor(): ExperimentFeedCursor {
  return {
    runId: null,
    stdout: 0,
    stderr: 0,
    seen: new Set(),
    eventsEpoch: 0,
    feedDropped: 0,
    status: "idle",
    finished: false,
  };
}

function eventLevel(type: string): OutputLevel {
  const value = type.toLowerCase();
  if (value.includes("error") || value.includes("fail")) {
    return "error";
  }
  if (value.includes("warn")) {
    return "warn";
  }
  return "info";
}

function terminalStatus(
  status: FeedStatus,
): "succeeded" | "failed" | "cancelled" | "interrupted" | null {
  switch (status) {
    case "succeeded":
      return "succeeded";
    case "failed":
      return "failed";
    case "canceled":
      return "cancelled";
    case "interrupted":
    case "unknown":
      return "interrupted";
    default:
      return null;
  }
}

function isTerminal(status: FeedStatus): boolean {
  return terminalStatus(status) !== null;
}

// Protocol events carry epoch seconds (EventView.ts in src-tauri, matching
// events.jsonl) while the output store keeps epoch milliseconds. Convert once
// here so every consumer of the store sees a single unit.
export function eventTimeMs(
  event: { ts: number | null } | undefined,
): number | null {
  if (!event || event.ts == null) {
    return null;
  }
  return Math.round(event.ts * 1000);
}

// Mirrors the experiments page feed into the shared output store. The feed is
// the producer; the store only keeps the newest run so the drawer and status
// bar read one consistent snapshot.
export function applyExperimentFeed(
  store: OutputStore,
  feed: DeepReadonly<ExperimentFeedState>,
  cursor: ExperimentFeedCursor,
): void {
  if (!feed.projectRoot || feed.projectRoot !== store.state.projectRoot) {
    return;
  }

  if (feed.status === "unavailable") {
    store.setExecutor(
      "unavailable",
      feed.message ??
        "项目实验执行器尚未接入；运行日志与产物不可用。",
    );
    return;
  }

  if (feed.status === "idle" && !feed.runId) {
    store.setExecutor("ready", "项目实验运行器已连接。");
    return;
  }

  if (!feed.runId) {
    return;
  }

  if (feed.runId !== cursor.runId) {
    store.beginRun({
      id: feed.runId,
      label: null,
      projectName: store.state.projectName,
      startedAt: feed.startedAt ?? 0,
    });
    store.setExecutor("ready", "项目实验运行器已连接。");
    cursor.runId = feed.runId;
    cursor.stdout = 0;
    cursor.stderr = 0;
    cursor.seen.clear();
    cursor.finished = false;
  }

  if (feed.status === "queued" || feed.status === "running") {
    store.setRunStatus(feed.status);
  }

  // A cleared event list means the previous events are no longer valid, so
  // drop the event logs mirrored earlier and let the next events append again.
  if (feed.eventsEpoch !== cursor.eventsEpoch) {
    store.removeLogs((entry) => entry.source.startsWith(EVENT_LOG_SOURCE_PREFIX));
    cursor.seen.clear();
    cursor.eventsEpoch = feed.eventsEpoch;
  }

  const stamp = feed.updatedAt ?? Date.now();
  if (feed.eventsDropped > cursor.feedDropped) {
    const dropped = feed.eventsDropped - cursor.feedDropped;
    cursor.feedDropped = feed.eventsDropped;
    store.append({
      level: "warn",
      source: `${EVENT_LOG_SOURCE_PREFIX}截断`,
      text: `实时事件超过上限，已省略较早的 ${dropped} 条；完整记录以存储事件为准。`,
      time: stamp,
    });
  } else if (feed.eventsDropped < cursor.feedDropped) {
    cursor.feedDropped = feed.eventsDropped;
  }
  for (const event of feed.events) {
    if (cursor.seen.has(event.seq)) {
      continue;
    }
    cursor.seen.add(event.seq);
    store.append({
      level: eventLevel(event.type),
      source: `${EVENT_LOG_SOURCE_PREFIX}${event.type}`,
      text: event.message ?? event.type,
      time: eventTimeMs(event) ?? stamp,
    });
  }

  for (const stream of ["stdout", "stderr"] as const) {
    // A failed read publishes empty text. Keep the last successful offset so
    // a retry does not replay lines that are still visible in the drawer.
    if (feed[`${stream}Error`] != null) continue;
    const text = feed[stream];
    const start = text.length < cursor[stream] ? 0 : cursor[stream];
    if (text.length > start) {
      store.appendStream(stream, text.slice(start), stamp);
    }
    cursor[stream] = text.length;
  }

  if (feed.artifacts.length > 0 || store.state.artifacts.length > 0) {
    store.setArtifacts(
      feed.artifacts.map((artifact) => ({
        name: artifact.name,
        path: artifact.path,
        size: artifact.size,
        sha256: artifact.sha256,
        runId: feed.runId ?? undefined,
        projectRoot: feed.projectRoot ?? undefined,
      })),
    );
  }

  if (isTerminal(feed.status) && !cursor.finished) {
    cursor.finished = true;
    const status = terminalStatus(feed.status);
    if (status) {
      store.finishRun({
        status,
        exitCode: null,
        error: feed.message,
        finishedAt: feed.updatedAt ?? stamp,
      });
    }
  }

  cursor.status = feed.status;
}
