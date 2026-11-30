import type { TheoryLinksFile } from "./types";

export interface OverviewRegion {
  id: string;
  label: string;
  color: number | null;
  /** Non-muted links attached to this region. */
  links: number;
  /** Evidence entries on the region itself or on its links. */
  evidence: number;
}

export interface OverviewDoc {
  path: string;
  regions: OverviewRegion[];
  unbound: number;
  /** Non-muted links whose region is missing or muted. */
  loose: number;
  /** Non-muted links bound to one of this document's regions. */
  links: number;
}

export interface AlignmentOverview {
  docs: OverviewDoc[];
  regions: number;
  unbound: number;
  links: number;
  loose: number;
  evidence: number;
}

/**
 * Project-wide alignment summary grouped by theory document. Documents come
 * from the project tree in its order; documents still referenced by regions or
 * links are appended so orphaned content stays visible. Muted regions and
 * links are excluded from every count.
 */
export function buildAlignmentOverview(
  file: TheoryLinksFile,
  paths: string[],
): AlignmentOverview {
  const regions = file.regions.filter((region) => !region.muted);
  const links = file.links.filter((link) => !link.muted);
  const evidence = file.evidence ?? [];
  const regionIds = new Set(regions.map((region) => region.id));
  const ordered: string[] = [];
  for (const path of [
    ...paths,
    ...regions.map((region) => region.theory.path),
    ...links.map((link) => link.theory.path),
  ]) {
    if (!ordered.includes(path)) {
      ordered.push(path);
    }
  }
  const docs = ordered.map((path): OverviewDoc => {
    const own = regions.filter((region) => region.theory.path === path);
    const docLinks = links.filter((link) => link.theory.path === path);
    const rows = own.map((region): OverviewRegion => {
      const attached = links.filter((link) => link.regionId === region.id);
      const linkIds = new Set(attached.map((link) => link.id));
      const count = evidence.filter(
        (item) =>
          item.regionId === region.id ||
          (item.linkId !== null && linkIds.has(item.linkId)),
      ).length;
      return {
        id: region.id,
        label: region.label,
        color: region.color,
        links: attached.length,
        evidence: count,
      };
    });
    const loose = docLinks.filter(
      (link) => !link.regionId || !regionIds.has(link.regionId),
    ).length;
    return {
      path,
      regions: rows,
      unbound: rows.filter((row) => row.links === 0).length,
      loose,
      links: docLinks.length - loose,
    };
  });
  return {
    docs,
    regions: regions.length,
    unbound: docs.reduce((sum, doc) => sum + doc.unbound, 0),
    links: links.length,
    loose: docs.reduce((sum, doc) => sum + doc.loose, 0),
    evidence: evidence.length,
  };
}
