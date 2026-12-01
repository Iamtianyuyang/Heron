import type { TheoryLinksFile } from "./types";

export const THEORY_REGISTRY_SAVE = "heron:theory-registry-save";
export interface RegistrySaveRequest {
  file: TheoryLinksFile;
  handled: boolean;
  resolve: (ok: boolean) => void;
}

/** Keep all interactive writes on TheoryPanel's root, generation and undo path. */
export function saveTheoryRegistry(file: TheoryLinksFile): Promise<boolean> {
  return new Promise(resolve => {
    const request: RegistrySaveRequest = { file, handled: false, resolve };
    window.dispatchEvent(new CustomEvent<RegistrySaveRequest>(THEORY_REGISTRY_SAVE, { detail: request }));
    if (!request.handled) resolve(false);
  });
}
