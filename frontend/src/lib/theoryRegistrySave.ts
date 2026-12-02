import type { TheoryLinksFile } from "./types";

export const THEORY_REGISTRY_SAVE = "heron:theory-registry-save";
export interface RegistrySaveRequest {
  file: TheoryLinksFile;
  /** Project root captured with the file snapshot. */
  projectRoot: string;
  /** Registry hash observed with the file snapshot. */
  baseHash: string | null;
  /** Claimed synchronously by the first ready panel for this project. */
  handled: boolean;
  resolve: (ok: boolean) => void;
}

/** Keep all interactive writes on the one ready TheoryPanel for this project. */
export function saveTheoryRegistry(
  file: TheoryLinksFile,
  projectRoot: string,
  baseHash: string | null,
): Promise<boolean> {
  return new Promise(resolve => {
    const request: RegistrySaveRequest = { file, projectRoot, baseHash, handled: false, resolve };
    window.dispatchEvent(new CustomEvent<RegistrySaveRequest>(THEORY_REGISTRY_SAVE, { detail: request }));
    if (!request.handled) resolve(false);
  });
}
