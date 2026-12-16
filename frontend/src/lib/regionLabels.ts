export const REGION_LABEL_MAX_BYTES = 200;
/** Same UTF-8 limit as MAX_SUMMARY in heron-domain. */
export const REGION_SUMMARY_MAX_BYTES = 2000;

export function labelByteLength(value: string): number {
  return new TextEncoder().encode(value).length;
}

/** A PDF text layer can run the end of one row into the next number.
 * Only use measured, aligned, consecutive row numbers in a generated title.
 * The selected quotation and its hash are independent of this display text. */
export function paperBlockLabel(text: string, page: number, rows: string[]): string {
  const line = text.replace(/\p{Cc}/gu, " ").replace(/\s+/gu, " ").trim();
  if (!line) return `第 ${page} 页 · 图形区域`;
  const numbers = rows.map(row => Number(/^(\d{1,4})[:：]/u.exec(row)?.[1]));
  const first = numbers[0];
  if (numbers.length > 1 && numbers.every((n, index) => n === first + index)) {
    const range = `步骤 ${first}–${numbers[numbers.length - 1]}`;
    const detail = line.replace(/^\d+\s*[:：]\s*/u, "");
    return detail && [...detail].length <= 24 ? range + " · " + detail : range;
  }
  const glyphs = [...line];
  return glyphs.length > 36 ? glyphs.slice(0,35).join("").trimEnd() + "…" : line;
}

/** Keep the entire selection or use a name that cannot split a formula. */
export function defaultRegionLabel(text: string): string {
  const label = text.replace(/\s+/gu, " ").trim();
  return label && labelByteLength(label) <= REGION_LABEL_MAX_BYTES
    ? label
    : "原理选区";
}
