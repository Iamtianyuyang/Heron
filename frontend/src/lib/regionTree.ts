import type { TheoryRegion } from "./types";

export interface RegionEntry {
  region: TheoryRegion;
  depth: number;
}

/**
 * Parents before children. Roots keep document order; a missing or cyclic
 * parent is treated as a root so malformed data still renders once per region.
 */
export function regionEntries(regions: TheoryRegion[]): RegionEntry[] {
  const byId = new Map(regions.map((region) => [region.id, region]));
  const roots: TheoryRegion[] = [];
  const children = new Map<string, TheoryRegion[]>();
  for (const region of regions) {
    const parent =
      region.parentId && region.parentId !== region.id && byId.has(region.parentId)
        ? region.parentId
        : null;
    if (parent) {
      children.set(parent, [...(children.get(parent) ?? []), region]);
    } else {
      roots.push(region);
    }
  }
  const out: RegionEntry[] = [];
  const seen = new Set<string>();
  const visit = (region: TheoryRegion, depth: number) => {
    if (seen.has(region.id)) {
      return;
    }
    seen.add(region.id);
    out.push({ region, depth });
    for (const child of children.get(region.id) ?? []) {
      visit(child, depth + 1);
    }
  };
  for (const root of roots) visit(root, 0);
  for (const region of regions) visit(region, 0);
  return out;
}

/** Ids below `id` in the parent chain, excluding `id` itself. */
export function descendantIds(regions: TheoryRegion[], id: string): Set<string> {
  const ids = new Set<string>();
  let grew = true;
  while (grew) {
    grew = false;
    for (const region of regions) {
      if (
        region.id !== id &&
        region.parentId &&
        (region.parentId === id || ids.has(region.parentId)) &&
        !ids.has(region.id)
      ) {
        ids.add(region.id);
        grew = true;
      }
    }
  }
  return ids;
}
