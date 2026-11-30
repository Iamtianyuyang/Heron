import type { TheoryLink, TheoryLinksFile } from "./types";

export interface ReviewBuckets {
  muted: TheoryLink[];
  loose: TheoryLink[];
}

/**
 * Project-wide hygiene lists that do not need the document rendered: links the
 * user muted, and non-muted links whose region is missing or muted.
 */
export function reviewBuckets(file: TheoryLinksFile): ReviewBuckets {
  const regionIds = new Set(
    file.regions.filter((region) => !region.muted).map((region) => region.id),
  );
  return {
    muted: file.links.filter((link) => link.muted),
    loose: file.links.filter(
      (link) => !link.muted && (!link.regionId || !regionIds.has(link.regionId)),
    ),
  };
}
