import { reactive, readonly } from "vue";
import type {
  ExperimentArtifact,
  ExperimentEvent,
  ExperimentRun,
  RunStatus,
} from "../lib/projectRun";

export type FeedStatus = "unavailable" | "idle" | RunStatus;

export interface ExperimentFeedState {
  projectRoot: string | null;
  runId: string | null;
  status: FeedStatus;
  validationStatus: string | null;
  message: string | null;
  events: ExperimentEvent[];
  // Increments whenever the event list is dropped without a run change, so
  // mirroring consumers can drop the event logs they already rendered.
  eventsEpoch: number;
  stdout: string;
  stderr: string;
  stdoutError: string | null;
  stderrError: string | null;
  artifacts: ExperimentArtifact[];
  parametersJson: string | null;
  environmentJson: string | null;
  updatedAt: number | null;
  // Epoch milliseconds from the run record; never inferred from the visible
  // event window or from updatedAt (which is a completion time).
  startedAt: number | null;
}

const state = reactive<ExperimentFeedState>(emptyFeed(null));

// The experiments page writes here and the output drawer reads here.
// A single project is open at a time, so one feed is enough.
export const experimentFeed = readonly(state);

export function resetExperimentFeed(
  projectRoot: string | null,
  status: FeedStatus,
  message: string | null,
): void {
  Object.assign(state, emptyFeed(projectRoot));
  state.status = status;
  state.message = message;
  state.updatedAt = Date.now();
}

export function publishFeedRun(
  run: ExperimentRun,
  artifacts: ExperimentArtifact[] = [],
): void {
  state.runId = run.id;
  state.status = run.status;
  state.validationStatus = run.validationStatus;
  state.parametersJson = run.parametersJson;
  state.environmentJson = run.environmentJson;
  state.startedAt = run.startedAt;
  state.artifacts = artifacts;
  state.message = run.error;
  state.updatedAt = Date.now();
}

export function publishFeedMessage(message: string | null): void {
  state.message = message;
  state.updatedAt = Date.now();
}

export function appendFeedEvent(event: ExperimentEvent): void {
  if (state.events.some((existing) => existing.seq === event.seq)) {
    return;
  }
  state.events = [...state.events, event].sort((left, right) => left.seq - right.seq);
  state.updatedAt = Date.now();
}

export function clearFeedEvents(): void {
  state.events = [];
  state.eventsEpoch += 1;
  state.updatedAt = Date.now();
}

export function publishFeedEvents(events: ExperimentEvent[]): void {
  for (const event of events) {
    appendFeedEvent(event);
  }
}

export function publishFeedLogs(
  stdout: string,
  stderr: string,
  errors: { stdout: string | null; stderr: string | null } = {
    stdout: null,
    stderr: null,
  },
): void {
  state.stdout = stdout;
  state.stderr = stderr;
  state.stdoutError = errors.stdout;
  state.stderrError = errors.stderr;
  state.updatedAt = Date.now();
}

export function publishFeedArtifacts(artifacts: ExperimentArtifact[]): void {
  state.artifacts = artifacts;
  state.updatedAt = Date.now();
}

function emptyFeed(projectRoot: string | null): ExperimentFeedState {
  return {
    projectRoot,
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
    artifacts: [],
    parametersJson: null,
    environmentJson: null,
    updatedAt: null,
    startedAt: null,
  };
}
