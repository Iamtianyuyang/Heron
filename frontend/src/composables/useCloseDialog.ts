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

  function clear() {
    info.value = null;
    error.value = "";
  }

  function onRequested(state: CloseStateInfo) {
    info.value = state;
    phase.value = state.phase === "canceling" ? "canceling" : "confirm";
    error.value = "";
  }

  function onCancelled() {
    if (phase.value === "canceling") return;
    clear();
  }

  async function start() {
    unlistenRequested = await bridge.onCloseRequested(onRequested);
    unlistenCancelled = await bridge.onCloseCancelled(onCancelled);
    const recovered = await bridge.getCloseState();
    if (recovered.pending) {
      info.value = recovered;
      phase.value = recovered.phase === "canceling" ? "canceling" : "confirm";
    }
  }

  function stop() {
    unlistenRequested?.();
    unlistenCancelled?.();
    unlistenRequested = null;
    unlistenCancelled = null;
  }

  async function confirm() {
    if (phase.value !== "confirm") return;
    phase.value = "canceling";
    error.value = "";
    try {
      await bridge.confirmClose();
    } catch (cause) {
      error.value = errorMessage(cause);
      phase.value = "failed";
    }
  }

  async function cancel() {
    if (phase.value === "confirm") {
      try {
        await bridge.cancelClose();
      } finally {
        clear();
      }
    } else if (phase.value === "failed") {
      clear();
    }
  }

  return { info, phase, error, start, stop, confirm, cancel };
}
