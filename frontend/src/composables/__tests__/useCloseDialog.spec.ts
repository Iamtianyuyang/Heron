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

function bridge(overrides: Partial<Bridge> = {}): Bridge {
  return {
    mode: "unavailable",
    getCloseState: async () => ({ pending: false, phase: null, message: null }),
    confirmClose: async () => {},
    cancelClose: async () => {},
    onCloseRequested: async () => () => {},
    onCloseCancelled: async () => () => {},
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
    const pending = deferred<void>();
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
    pending.resolve();
    await Promise.all([first, second]);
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
    expect(dialog.info.value?.phase).toBe("canceling");
    dialog.stop();
  });
});
