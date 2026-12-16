import type { TheoryLinksFile, TheoryLinksView } from "./types";

export const THEORY_REGISTRY_SAVE = "heron:theory-registry-save";
export interface RegistrySaveRequest {
  file: TheoryLinksFile;
  /** Project root captured with the file snapshot. */
  projectRoot: string;
  /** Registry snapshot used to construct the edit, guard the write, and undo it. */
  base: TheoryLinksView;
  /** Claimed synchronously by the first ready panel for this project. */
  handled: boolean;
  resolve: (ok: boolean) => void;
}

/** Keep all interactive writes on the one ready TheoryPanel for this project. */
export function saveTheoryRegistry(
  file: TheoryLinksFile,
  projectRoot: string,
  base: TheoryLinksView,
  waitForPanel = false,
): Promise<boolean> {
  return new Promise(resolve => {
    const request: RegistrySaveRequest = { file, projectRoot, base, handled: false, resolve };
    // Opening an existing project from the library can mount the reader after
    // its tree is already visible. Only wait for a receiver, never retry a write.
    function dispatch() {
      window.dispatchEvent(new CustomEvent<RegistrySaveRequest>(THEORY_REGISTRY_SAVE, { detail: request }));
    }
    dispatch();
    if (request.handled) return;
    if (!waitForPanel) return resolve(false);
    const timeout = window.setTimeout(() => {
      window.removeEventListener("heron:registry-ready", ready);
      resolve(false);
    }, 8000);
    function ready() {
      dispatch();
      if (request.handled) {
        window.clearTimeout(timeout);
        window.removeEventListener("heron:registry-ready", ready);
      }
    }
    window.addEventListener("heron:registry-ready", ready);
  });
}
