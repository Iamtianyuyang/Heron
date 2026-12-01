export interface LayoutStorage {
  getItem(key: string): string | null;
}

/** Encode the project identity and the entry kind separately; raw path suffixes must not collide. */
export function workspaceLayoutKeys(root: string): { layout: string; responsive: string } {
  const project = encodeURIComponent(root);
  return {
    layout: `heron.workspace.layout.v5:project:${project}:layout`,
    responsive: `heron.workspace.layout.v5:project:${project}:responsive`,
  };
}

/** Read legacy values for compatibility; the caller writes only the new keys. */
export function readWorkspaceLayout(storage: LayoutStorage, root: string) {
  const keys = workspaceLayoutKeys(root);
  const legacy = `heron.workspace.layout.v5:${root}`;
  return {
    layout: storage.getItem(keys.layout) ?? storage.getItem(legacy),
    // That suffix can be another project's legacy layout, never another project's metadata.
    responsive: storage.getItem(keys.responsive) ?? (root.endsWith(":responsive") ? null : storage.getItem(`${legacy}:responsive`)),
  };
}

export function clearWorkspaceLayout(storage: LayoutStorage & { removeItem(key: string): void }, root: string): void {
  const keys = workspaceLayoutKeys(root);
  // Legacy keys remain read-only: a path suffix may be another project's layout.
  storage.removeItem(keys.layout);
  storage.removeItem(keys.responsive);
}
