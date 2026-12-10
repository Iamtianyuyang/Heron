export function errorMessage(error: unknown): string {
  if (error instanceof Error) {
    return error.message;
  }
  if (typeof error === "string") {
    return error;
  }
  if (error && typeof error === "object") {
    const record = error as Record<string, unknown>;
    if (typeof record.message === "string") {
      return record.message;
    }
    if (typeof record.error === "string") {
      return record.error;
    }
  }
  return "操作没有完成，请稍后重试";
}

export class WorkspaceRefreshError extends Error {
  readonly phase: "project" | "tree" | "file";
  readonly cause: unknown;

  constructor(message: string, phase: "project" | "tree" | "file", cause?: unknown) {
    super(message);
    this.name = "WorkspaceRefreshError";
    this.phase = phase;
    this.cause = cause;
  }
}

/** The file was written, but the workspace could not be refreshed afterwards. */
export class ApplyRefreshError extends Error {
  readonly path: string;
  readonly created: boolean;
  readonly phase: "project" | "tree" | "file";
  readonly retryable: boolean;
  readonly cause: unknown;

  constructor(
    message: string,
    details: {
      path: string;
      created: boolean;
      phase: "project" | "tree" | "file";
      retryable: boolean;
      cause?: unknown;
    },
  ) {
    super(message);
    this.name = "ApplyRefreshError";
    this.path = details.path;
    this.created = details.created;
    this.phase = details.phase;
    this.retryable = details.retryable;
    this.cause = details.cause;
  }
}
