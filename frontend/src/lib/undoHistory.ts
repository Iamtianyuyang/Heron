/** Append an undo snapshot, keeping the newest `limit` entries. */
export function pushUndo<T>(stack: readonly T[], entry: T, limit = 50): T[] {
  return [...stack.slice(Math.max(0, stack.length - limit + 1)), entry];
}
