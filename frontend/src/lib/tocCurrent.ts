export interface TocEntry {
  id: string;
  /** Top offset within the scroll container, in the same unit as `line`. */
  top: number;
}

/**
 * Id of the last heading whose top has reached `line` (the reading line), or
 * null when the reader is above the first heading.
 */
export function currentHeadingId(entries: TocEntry[], line: number): string | null {
  let id: string | null = null;
  for (const entry of entries) {
    if (entry.top > line) {
      break;
    }
    id = entry.id;
  }
  return id;
}
