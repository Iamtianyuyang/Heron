import { afterEach, expect, it, vi } from "vitest";
import { createBridge } from "../bridge";
import { errorMessage } from "../errors";
import sample from "./fixtures/theory-links.contract.json";

afterEach(() => vi.unstubAllGlobals());

it("uses a null expected hash for the first write to an absent registry", async () => {
  const invoke = vi.fn().mockResolvedValueOnce(sample.empty)
    .mockResolvedValueOnce({ ...sample.empty, exists: true, hash: "sha256:first" });
  vi.stubGlobal("__TAURI_INTERNALS__", { invoke });
  const bridge = createBridge();
  const view = await bridge.loadTheoryLinks!();
  expect(view).toMatchObject({ exists: false, file: sample.empty.file, skippedRecords: 0 });
  await bridge.saveTheoryLinks!(view.file, null, "project");
  expect(invoke.mock.calls[1][1]).toStrictEqual({
    projectRoot: "project", file: sample.empty.file, expectedHash: null,
  });
});

it("round-trips the Rust links contract through the real bridge and generated commands", async () => {
  // Only replace the window transport. The Rust test exercises load/save on disk.
  const root = "projects/噪声 模型";
  const loaded = { ...sample.empty, file: sample.file, hash: "sha256:original", exists: true };
  const saved = { ...loaded, hash: "sha256:new" };
  const invoke = vi.fn().mockResolvedValueOnce(loaded).mockResolvedValueOnce(saved)
    .mockRejectedValueOnce(sample.conflict);
  vi.stubGlobal("__TAURI_INTERNALS__", { invoke });
  const bridge = createBridge();
  const current = await bridge.loadTheoryLinks!();
  expect(invoke.mock.calls[0][0]).toBe("load_links");
  expect(current.file.regions[0]).toMatchObject({ id: "reg_noise", parentId: null, color: 0 });
  expect(current.file.links[0]).toMatchObject({
    regionId: "reg_noise", code: { startColumn: 5, endColumn: 15, path: "src/train.py" },
  });
  expect(current.file.evidence?.[0]).toMatchObject({ linkId: "lnk_noise", regionId: null });

  const result = await bridge.saveTheoryLinks!(current.file, current.hash, root);
  const [command, args] = invoke.mock.calls[1];
  expect(command).toBe("save_links");
  expect(JSON.parse(JSON.stringify(args))).toStrictEqual({
    projectRoot: root, file: sample.file, expectedHash: loaded.hash,
  });
  expect(result.hash).toBe(saved.hash);
  const conflict = bridge.saveTheoryLinks!(current.file, current.hash, root);
  await expect(conflict).rejects.toEqual(sample.conflict);
  expect(await conflict.catch(errorMessage)).toBe(sample.conflict.message);
  expect(invoke).toHaveBeenCalledTimes(3);
});
