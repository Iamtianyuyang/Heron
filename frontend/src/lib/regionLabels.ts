export const REGION_LABEL_MAX_BYTES = 200;

export function labelByteLength(value: string): number {
  return new TextEncoder().encode(value).length;
}

/** Keep the entire selection or use a name that cannot split a formula. */
export function defaultRegionLabel(text: string): string {
  const label = text.replace(/\s+/gu, " ").trim();
  return label && labelByteLength(label) <= REGION_LABEL_MAX_BYTES
    ? label
    : "原理选区";
}
