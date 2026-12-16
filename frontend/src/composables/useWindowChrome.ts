import { inject, onBeforeUnmount, onMounted, ref } from "vue";
import { BridgeKey } from "../lib/bridge";
import type { Bridge } from "../lib/types";

export function useWindowChrome() {
  const bridge = inject<Bridge | null>(BridgeKey, null);
  const controls = bridge?.windowControls;
  const maximized = ref(false);
  let unlisten: (() => void) | undefined;
  let alive = true;

  async function sync() {
    try {
      maximized.value = (await controls?.isMaximized()) ?? false;
    } catch {
      // Window controls are inert outside the desktop shell.
    }
  }

  async function minimize() {
    try {
      await controls?.minimize();
    } catch {
      // Ignore unavailable window APIs in browser tests.
    }
  }

  async function toggle() {
    try {
      await controls?.toggleMaximize();
      await sync();
    } catch {
      // Ignore unavailable window APIs in browser tests.
    }
  }

  async function close() {
    try {
      await controls?.close();
    } catch {
      // Ignore unavailable window APIs in browser tests.
    }
  }

  onMounted(() => {
    if (!controls) return;
    void sync();
    void controls
      .onResized(() => void sync())
      .then((stop) => {
        if (alive) unlisten = stop;
        else stop();
      })
      .catch(() => {});
  });

  onBeforeUnmount(() => {
    alive = false;
    unlisten?.();
  });

  return { maximized, minimize, toggle, close };
}
