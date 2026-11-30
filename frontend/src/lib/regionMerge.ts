import type { TheoryLinksFile, TheoryRegion } from "./types";

type RegionTheory = TheoryRegion["theory"];

/**
 * Fold `sourceId` into `targetId`: links and evidence move to the target, child
 * regions reparent to it, the target keeps the union anchors, and the source is
 * removed. Different documents or missing regions leave the file unchanged.
 */
export function mergeRegions(
  file: TheoryLinksFile,
  sourceId: string,
  targetId: string,
  anchors: Pick<RegionTheory, "start" | "end">,
): TheoryLinksFile {
  const source = file.regions.find((region) => region.id === sourceId);
  const target = file.regions.find((region) => region.id === targetId);
  if (
    !source ||
    !target ||
    source.id === target.id ||
    source.theory.path !== target.theory.path
  ) {
    return file;
  }
  const now = new Date().toISOString();
  return {
    ...file,
    regions: file.regions
      .filter((region) => region.id !== sourceId)
      .map((region) => {
        if (region.id === targetId) {
          return {
            ...region,
            theory: {
              path: target.theory.path,
              heading: target.theory.heading,
              start: anchors.start,
              end: anchors.end,
            },
            updatedAt: now,
          };
        }
        if (region.parentId === sourceId) {
          return { ...region, parentId: targetId, updatedAt: now };
        }
        return region;
      }),
    links: file.links.map((link) =>
      link.regionId === sourceId
        ? { ...link, regionId: targetId, updatedAt: now }
        : link,
    ),
    evidence: (file.evidence ?? []).map((item) =>
      item.regionId === sourceId ? { ...item, regionId: targetId } : item,
    ),
  };
}
