import { describe, expect, it, vi } from "vitest";
import { useCloseDialog } from "../useCloseDialog";
import type { Bridge, CloseStateInfo } from "../../lib/types";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const idleState: CloseStateInfo = { pending: false, phase: null, message: null };

function bridge(overrides: Partial<Bridge> = {}): Bridge {
  return {
    mode: "unavailable",
    getCloseState: async () => idleState,
    confirmClose: async () => idleState,
    cancelClose: async () => {},
    onCloseRequested: async () => () => {},
    onCloseCancelled: async () => () => {},
    onCloseFailed: async () => () => {},
    ...overrides,
  } as Bridge;
}

const confirmState: CloseStateInfo = {
  pending: true,
  phase: "confirm",
  message: "实验仍在运行。",
};

describe("useCloseDialog", () => {
  it("recovers a pending close state and clears on cancel", async () => {
    const cancelClose = vi.fn(async () => {});
    const dialog = useCloseDialog(
      bridge({
        getCloseState: async () => confirmState,
        cancelClose,
      }),
    );
    await dialog.start();
    expect(dialog.info.value).toEqual(confirmState);
    expect(dialog.phase.value).toBe("confirm");
    await dialog.cancel();
    expect(cancelClose).toHaveBeenCalledOnce();
    expect(dialog.info.value).toBeNull();
    dialog.stop();
  });

  it("recovers the canceling phase from getCloseState", async () => {
    const dialog = useCloseDialog(
      bridge({
        getCloseState: async () => ({ pending: true, phase: "canceling", message: null }),
      }),
    );
    await dialog.start();
    expect(dialog.phase.value).toBe("canceling");
    expect(dialog.info.value?.phase).toBe("canceling");
    dialog.stop();
  });

  it("does not start a second cleanup on double confirm", async () => {
    const pending = deferred<CloseStateInfo>();
    const confirmClose = vi.fn(() => pending.promise);
    const dialog = useCloseDialog(
      bridge({
        getCloseState: async () => confirmState,
        confirmClose,
      }),
    );
    await dialog.start();
    const first = dialog.confirm();
    const second = dialog.confirm();
    expect(confirmClose).toHaveBeenCalledOnce();
    expect(dialog.phase.value).toBe("canceling");
    pending.resolve({ pending: true, phase: "canceling", message: null });
    await Promise.all([first, second]);
    expect(dialog.phase.value).toBe("canceling");
    dialog.stop();
  });

  it("exits canceling when a second X arrives before confirm resolves", async () => {
    const pending = deferred<CloseStateInfo>();
    let cancelled: () => void = () => {};
    const dialog = useCloseDialog(
      bridge({
        getCloseState: async () => confirmState,
        confirmClose: () => pending.promise,
        onCloseCancelled: async (handler) => {
          cancelled = handler;
          return () => {};
        },
      }),
    );
    await dialog.start();
    const confirming = dialog.confirm();
    expect(dialog.phase.value).toBe("canceling");
    cancelled();
    expect(dialog.info.value).toBeNull();
    expect(dialog.phase.value).toBe("confirm");
    pending.resolve(idleState);
    await confirming;
    expect(dialog.info.value).toBeNull();
    dialog.stop();
  });

  it("recovers a persisted close error when the event was missed", async () => {
    const dialog = useCloseDialog(
      bridge({
        getCloseState: async () => ({
          pending: false,
          phase: null,
          message: null,
          error: "等待实验清理超时。",
        }),
      }),
    );
    await dialog.start();
    expect(dialog.phase.value).toBe("failed");
    expect(dialog.error.value).toContain("清理超时");
    dialog.stop();
  });

  it("does not let the recovered state overwrite a newer close event", async () => {
    const pending = deferred<CloseStateInfo>();
    let requested: (state: CloseStateInfo) => void = () => {};
    const dialog = useCloseDialog(
      bridge({
        getCloseState: () => pending.promise,
        onCloseRequested: async (handler) => {
          requested = handler;
          return () => {};
        },
      }),
    );
    const starting = dialog.start();
    await Promise.resolve();
    requested(confirmState);
    pending.resolve({ pending: false, phase: null, message: null, error: "旧错误" });
    await starting;
    expect(dialog.phase.value).toBe("confirm");
    expect(dialog.info.value).toEqual(confirmState);
    expect(dialog.error.value).toBe("");
    dialog.stop();
  });

  it("ignores a stale confirm result after a newer close event", async () => {
    const pending = deferred<CloseStateInfo>();
    let requested: (state: CloseStateInfo) => void = () => {};
    const dialog = useCloseDialog(
      bridge({
        getCloseState: async () => confirmState,
        confirmClose: () => pending.promise,
        onCloseRequested: async (handler) => {
          requested = handler;
          return () => {};
        },
      }),
    );
    await dialog.start();
    const confirming = dialog.confirm();
    const newer: CloseStateInfo = { pending: true, phase: "confirm", message: "Agent 仍在运行。" };
    requested(newer);
    pending.resolve(idleState);
    await confirming;
    expect(dialog.info.value).toEqual(newer);
    expect(dialog.phase.value).toBe("confirm");
    dialog.stop();
  });

  it("retries cleanup through the confirm path only when the backend is idle", async () => {
    const getCloseState = vi
      .fn()
      .mockResolvedValueOnce({ pending: false, phase: null, message: null, error: "等待实验清理超时。" })
      .mockResolvedValueOnce({ pending: true, phase: "canceling", message: null, error: null });
    const confirmClose = vi.fn(async () => idleState);
    const pendingRetry = useCloseDialog(bridge({ getCloseState, confirmClose }));
    await pendingRetry.start();
    expect(pendingRetry.phase.value).toBe("failed");
    await pendingRetry.retry();
    expect(confirmClose).not.toHaveBeenCalled();
    expect(pendingRetry.phase.value).toBe("canceling");
    pendingRetry.stop();

    const idleConfirm = vi.fn(async () => idleState);
    const idleRetry = useCloseDialog(
      bridge({
        getCloseState: async () => ({ pending: false, phase: null, message: null, error: "等待实验清理超时。" }),
        confirmClose: idleConfirm,
      }),
    );
    await idleRetry.start();
    expect(idleRetry.phase.value).toBe("failed");
    await idleRetry.retry();
    expect(idleConfirm).toHaveBeenCalledOnce();
    expect(idleRetry.info.value).toBeNull();
    idleRetry.stop();
  });

  it("disables retry while a retry is in flight", async () => {
    const pendingState = deferred<CloseStateInfo>();
    const dialog = useCloseDialog(
      bridge({
        getCloseState: vi
          .fn()
          .mockResolvedValueOnce({ pending: false, phase: null, message: null, error: "旧错误" })
          .mockImplementationOnce(() => pendingState.promise),
      }),
    );
    await dialog.start();
    const retrying = dialog.retry();
    expect(dialog.retrying.value).toBe(true);
    await dialog.retry();
    pendingState.resolve(idleState);
    await retrying;
    expect(dialog.retrying.value).toBe(false);
    dialog.stop();
  });

  it("ignores a late close-failed after a newer prompt opened", async () => {
    let requested: (state: CloseStateInfo) => void = () => {};
    let failed: (message: string) => void = () => {};
    const dialog = useCloseDialog(
      bridge({
        getCloseState: async () => confirmState,
        confirmClose: () => new Promise<CloseStateInfo>(() => {}),
        onCloseRequested: async (handler) => {
          requested = handler;
          return () => {};
        },
        onCloseFailed: async (handler) => {
          failed = handler;
          return () => {};
        },
      }),
    );
    await dialog.start();
    void dialog.confirm();
    const newer: CloseStateInfo = { pending: true, phase: "confirm", message: "新的提示。", error: null };
    requested(newer);
    failed("旧的失败事件");
    expect(dialog.info.value).toEqual(newer);
    expect(dialog.phase.value).toBe("confirm");
    expect(dialog.error.value).toBe("");
    dialog.stop();
  });

  it("shows the Rust error and allows dismissing it", async () => {
    const dialog = useCloseDialog(
      bridge({
        getCloseState: async () => confirmState,
        confirmClose: async () => {
          throw new Error("等待实验清理超时。");
        },
      }),
    );
    await dialog.start();
    await dialog.confirm();
    expect(dialog.phase.value).toBe("failed");
    expect(dialog.error.value).toContain("清理超时");
    await dialog.cancel();
    expect(dialog.info.value).toBeNull();
    expect(dialog.error.value).toBe("");
    dialog.stop();
  });

  it("shows close-failed as the shared dialog failure", async () => {
    let failed: (message: string) => void = () => {};
    const dialog = useCloseDialog(
      bridge({
        getCloseState: async () => idleState,
        onCloseFailed: async (handler) => {
          failed = handler;
          return () => {};
        },
      }),
    );
    await dialog.start();
    failed("关闭任务失败：后台任务崩溃");
    expect(dialog.info.value?.pending).toBe(true);
    expect(dialog.phase.value).toBe("failed");
    expect(dialog.error.value).toContain("后台任务崩溃");
    dialog.stop();
  });

  it("applies close-requested and close-cancelled events, including after a failure", async () => {
    let requested: (state: CloseStateInfo) => void = () => {
      throw new Error("close-requested was not subscribed");
    };
    let cancelled: () => void = () => {};
    const dialog = useCloseDialog(
      bridge({
        onCloseRequested: async (handler) => {
          requested = handler;
          return () => {};
        },
        onCloseCancelled: async (handler) => {
          cancelled = handler;
          return () => {};
        },
        getCloseState: async () => confirmState,
        confirmClose: async () => {
          throw new Error("等待实验清理超时。");
        },
      }),
    );
    await dialog.start();
    await dialog.confirm();
    expect(dialog.phase.value).toBe("failed");
    requested(confirmState);
    expect(dialog.phase.value).toBe("confirm");
    expect(dialog.info.value).toEqual(confirmState);
    cancelled();
    expect(dialog.info.value).toBeNull();

    requested({ pending: true, phase: "canceling", message: null });
    expect(dialog.phase.value).toBe("canceling");
    cancelled();
    expect(dialog.info.value).toBeNull();
    dialog.stop();
  });
});
