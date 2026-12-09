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

  function clear() {
    info.value = null;
    phase.value = "confirm";
    error.value = "";
  }

  function show(state: CloseStateInfo) {
    info.value = state;
    phase.value = state.phase === "canceling" ? "canceling" : "confirm";
    error.value = "";
  }

  function showFailure(message: string) {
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
    showFailure(message);
  }

  async function start() {
    unlistenRequested = await bridge.onCloseRequested(onRequested);
    unlistenCancelled = await bridge.onCloseCancelled(onCancelled);
    unlistenFailed = await bridge.onCloseFailed(onFailed);
    const recovered = await bridge.getCloseState();
    if (recovered.pending) {
      show(recovered);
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
    phase.value = "canceling";
    error.value = "";
    try {
      const result = await bridge.confirmClose();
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
      if (info.value !== null) {
        error.value = errorMessage(cause);
        phase.value = "failed";
      }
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

  return { info, phase, error, start, stop, confirm, cancel };
}
