import type { TheoryLinksFile, TheoryRegion } from "./types";

type RegionTheory = TheoryRegion["theory"];

export interface SplitAnchors {
  left: Pick<RegionTheory, "start" | "end">;
  right: Pick<RegionTheory, "start" | "end">;
}

/**
 * Split `regionId` at captured anchors: the original keeps its identity,
 * links, and summary with the left range; a new region takes the right range.
 */
export function splitRegion(
  file: TheoryLinksFile,
  regionId: string,
  newId: string,
  label: string,
  color: number,
  anchors: SplitAnchors,
): { file: TheoryLinksFile; newRegionId: string } | null {
  const region = file.regions.find((item) => item.id === regionId);
  if (!region) {
    return null;
  }
  const now = new Date().toISOString();
  const right: TheoryRegion = {
    ...region,
    id: newId,
    label,
    summary: "",
    color,
    source: "user",
    review: "confirmed",
    muted: false,
    theory: {
      path: region.theory.path,
      heading: region.theory.heading,
      start: anchors.right.start,
      end: anchors.right.end,
    },
    createdAt: now,
    updatedAt: now,
  };
  return {
    file: {
      ...file,
      regions: [
        ...file.regions.map((item) =>
          item.id === regionId
            ? {
                ...item,
                theory: {
                  path: region.theory.path,
                  heading: region.theory.heading,
                  start: anchors.left.start,
                  end: anchors.left.end,
                },
                updatedAt: now,
              }
            : item,
        ),
        right,
      ],
    },
    newRegionId: newId,
  };
}
