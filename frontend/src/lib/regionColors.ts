export const REGION_TONE_COUNT = 8;

/** Stable tone per region id: same color in theory and code across reloads. */
export function regionTone(id: string): number {
  let hash = 0;
  for (let index = 0; index < id.length; index += 1) {
    hash = (hash * 31 + id.charCodeAt(index)) | 0;
  }
  return Math.abs(hash) % REGION_TONE_COUNT;
}
