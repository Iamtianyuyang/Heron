import { ref } from "vue";
import { errorMessage } from "../lib/errors";
import type { Bridge, CloseStateInfo } from "../lib/types";

export type CloseDialogPhase = "confirm" | "canceling" | "failed";

export function useCloseDialog(bridge: Bridge) {
  const info = ref<CloseStateInfo | null>(null);
  const phase = ref<CloseDialogPhase>("confirm");
  const error = ref("");
  let unlistenRequested: (() => void) | null = null;
  let unlistenCancelled: (() => void) | null = null;
  let unlistenFailed: (() => void) | null = null;
  // Every dialog event starts a new request epoch. A pending confirm result
  // may only settle the request it started.
  let requestEpoch = 0;
  // Epoch of the confirm attempt a close-failed would belong to; null when no
  // confirm was started from this dialog (an OS-driven cleanup).
  let failureEpoch: number | null = null;

  function clear() {
    requestEpoch += 1;
    info.value = null;
    phase.value = "confirm";
    error.value = "";
  }

  function show(state: CloseStateInfo) {
    requestEpoch += 1;
    info.value = state;
    phase.value = state.phase === "canceling" ? "canceling" : "confirm";
    error.value = "";
  }

  function showFailure(message: string) {
    requestEpoch += 1;
    info.value = { pending: true, phase: "canceling", message: null };
    phase.value = "failed";
    error.value = message;
  }

  function onRequested(state: CloseStateInfo) {
    show(state);
  }

  function onCancelled() {
    // A second title-bar X wins over an in-flight confirm IPC. Clear the
    // progress state; confirm() ignores its late result after this.
    clear();
  }

  function onFailed(message: string) {
    // A late close-failed must not replace a newer prompt: it only applies to
    // the confirm attempt still current. The persisted error remains
    // recoverable through get_close_state.
    if (failureEpoch !== null && failureEpoch !== requestEpoch) {
      return;
    }
    showFailure(message);
  }

  async function start() {
    const epoch = requestEpoch;
    unlistenRequested = await bridge.onCloseRequested(onRequested);
    unlistenCancelled = await bridge.onCloseCancelled(onCancelled);
    unlistenFailed = await bridge.onCloseFailed(onFailed);
    const recovered = await bridge.getCloseState();
    // A close event that arrived while listeners were being attached or the
    // state was being read is newer.
    if (epoch !== requestEpoch) {
      return;
    }
    if (recovered.pending) {
      show(recovered);
    } else if (recovered.error) {
      // The close-failed event may have been missed; the persisted error is
      // still recoverable from the backend state.
      showFailure(recovered.error);
    }
  }

  function stop() {
    unlistenRequested?.();
    unlistenCancelled?.();
    unlistenFailed?.();
    unlistenRequested = null;
    unlistenCancelled = null;
    unlistenFailed = null;
  }

  async function confirm() {
    if (phase.value !== "confirm") return;
    const epoch = requestEpoch;
    failureEpoch = epoch;
    phase.value = "canceling";
    error.value = "";
    try {
      const result = await bridge.confirmClose();
      if (epoch !== requestEpoch) {
        // A newer close event (or a cancel) owns the dialog now.
        return;
      }
      if (info.value === null) {
        // close-cancelled arrived while the IPC was in flight.
        return;
      }
      if (!result.pending) {
        clear();
      } else if (result.phase === "confirm") {
        phase.value = "confirm";
      } else {
        phase.value = "canceling";
      }
    } catch (cause) {
      if (epoch === requestEpoch && info.value !== null) {
        error.value = errorMessage(cause);
        phase.value = "failed";
      }
    }
  }

  const retrying = ref(false);

  /// Retry cleanup after a failure. The backend phase is read first: only an
  /// idle phase may go through the same confirm command path again.
  async function retry(): Promise<void> {
    if (phase.value !== "failed" || retrying.value) return;
    retrying.value = true;
    try {
      const current = await bridge.getCloseState();
      if (current.pending) {
        info.value = current;
        phase.value = current.phase === "canceling" ? "canceling" : "confirm";
        return;
      }
      error.value = "";
      info.value = { pending: true, phase: "confirm", message: null, error: null };
      phase.value = "confirm";
      await confirm();
    } catch (cause) {
      error.value = errorMessage(cause);
      phase.value = "failed";
    } finally {
      retrying.value = false;
    }
  }

  async function cancel() {
    if (phase.value === "confirm") {
      try {
        await bridge.cancelClose();
      } catch {
        // Dismissal is local; the backend ignores cancel outside Closing.
      } finally {
        clear();
      }
    } else if (phase.value === "failed") {
      clear();
    }
  }

  return { info, phase, error, retrying, start, stop, confirm, retry, cancel };
}
