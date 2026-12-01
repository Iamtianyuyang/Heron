import { describe, expect, it } from "vitest";
import { workspaceLayoutKeys, readWorkspaceLayout, clearWorkspaceLayout } from "../workspaceLayoutStorage";

describe("workspace layout storage", () => {
  it("keeps a project ending in :responsive separate from another project's metadata", () => {
    const a = workspaceLayoutKeys("/work/a");
    const b = workspaceLayoutKeys("/work/a:responsive");
    expect(new Set([a.layout, a.responsive, b.layout, b.responsive]).size).toBe(4);
    const storage = new Map<string, string>([
      [a.layout, '{"name":"A"}'],
      [a.responsive, '{"autoClosed":{"agent":true}}'],
      [b.layout, '{"name":"B"}'],
      [b.responsive, '{"autoClosed":{"agent":false}}'],
    ]);
    const getItem = (key: string) => storage.get(key) ?? null;
    expect(readWorkspaceLayout({ getItem }, "/work/a").layout).toBe('{"name":"A"}');
    expect(readWorkspaceLayout({ getItem }, "/work/a:responsive").layout).toBe('{"name":"B"}');
    expect(readWorkspaceLayout({ getItem }, "/work/a").responsive).toBe('{"autoClosed":{"agent":true}}');
  });

  it("never reads a colliding legacy project layout as responsive metadata", () => {
    const colliding = "/work/a:responsive";
    const storage = new Map<string, string>([
      [`heron.workspace.layout.v5:${colliding}`, '{"name":"B"}'],
    ]);
    expect(readWorkspaceLayout({ getItem: (key) => storage.get(key) ?? null }, colliding).responsive).toBeNull();
  });

  it("reset tombstones current keys and preserves a colliding project's legacy data", () => {
    const keys = workspaceLayoutKeys("/work/a");
    const collidingLegacyKey = "heron.workspace.layout.v5:/work/a:responsive";
    const data = new Map<string, string>([
      ["heron.workspace.layout.v5:/work/a:responsive", "legacy-b"],
    ]);
    const storage = { getItem: (key: string) => data.get(key) ?? null, setItem: (key: string, value: string) => data.set(key, value) };
    clearWorkspaceLayout(storage, "/work/a");
    expect(readWorkspaceLayout(storage, "/work/a:responsive").layout).toBe("legacy-b");
    expect(readWorkspaceLayout(storage, "/work/a")).toEqual({ layout: null, responsive: null });
    storage.setItem(keys.layout, "saved-new");
    expect(readWorkspaceLayout(storage, "/work/a").layout).toBe("saved-new");
    expect(data.get(collidingLegacyKey)).toBe("legacy-b");
  });

  it("reads old project layout and responsive values when new keys are absent", () => {
    const storage = new Map<string, string>([
      ["heron.workspace.layout.v5:/work/a", '{"grid":{}}'],
      ["heron.workspace.layout.v5:/work/a:responsive", '{"autoClosed":{"agent":true}}'],
    ]);
    expect(readWorkspaceLayout({ getItem: (key) => storage.get(key) ?? null }, "/work/a")).toEqual({
      layout: '{"grid":{}}', responsive: '{"autoClosed":{"agent":true}}',
    });
  });
});
