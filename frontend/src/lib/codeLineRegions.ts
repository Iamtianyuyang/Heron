export interface LineRegion {
  id: string;
  label: string;
  path: string;
  tone: number;
}

export interface RegionMark {
  start: number;
  end: number;
  region: LineRegion | null;
}

/** Distinct regions whose stored code range covers `line`, in link order. */
export function regionsOnLine(marks: RegionMark[], line: number): LineRegion[] {
  const seen = new Set<string>();
  const out: LineRegion[] = [];
  for (const mark of marks) {
    if (
      !mark.region ||
      line < mark.start ||
      line > mark.end ||
      seen.has(mark.region.id)
    ) {
      continue;
    }
    seen.add(mark.region.id);
    out.push(mark.region);
  }
  return out;
}
