import { linkRoleLabel } from "./linkRoles";
import type { TheoryLink, TheoryLinksFile } from "./types";
import type { CodeResolution } from "./codeAnchors";

/**
 * Deterministic Markdown summary of the current document's alignment: every
 * non-muted region with its quote and its non-muted code links, plus links that
 * are not attached to a region. Muted items are omitted.
 */
export function buildAlignmentMarkdown(
  file: TheoryLinksFile,
  theoryPath: string,
  resolutions?: Record<string, CodeResolution>,
): string {
  function codeLocation(link: TheoryLink): string {
    const result = resolutions?.[link.id];
    if (!resolutions) return `L${link.code.start}–L${link.code.end}`;
    if (result?.status === "exact" || result?.status === "moved") {
      return `L${result.start}–L${result.end}${result.status === "moved" ? "（已移动）" : ""}`;
    }
    const label = result?.status === "missing" ? "文件缺失" : result?.status === "stale" ? "片段失效或有歧义" : "无法读取";
    return `原 L${link.code.start}–L${link.code.end}（${label}，未定位）`;
  }
  const regions = file.regions.filter(
    (region) => region.theory.path === theoryPath && !region.muted,
  );
  const links = file.links.filter(
    (link) => link.theory.path === theoryPath && !link.muted,
  );
  const regionIds = new Set(regions.map((region) => region.id));
  const loose = links.filter(
    (link) => !link.regionId || !regionIds.has(link.regionId),
  );
  const lines: string[] = [`# 对齐摘要：${theoryPath}`, ""];
  if (regions.length === 0 && loose.length === 0) {
    lines.push("（尚无区域或关联）", "");
    return lines.join("\n");
  }
  for (const region of regions) {
    lines.push(`## ${region.label}`, "");
    if (region.summary) {
      lines.push(region.summary, "");
    }
    lines.push(`> ${region.theory.start.text.replace(/\s+/g, " ").trim()}`, "");
    for (const item of file.evidence ?? []) {
      if (item.regionId === region.id) {
        lines.push(`- 证据：\`${item.path}\``);
      }
    }
    const own = links.filter((link) => link.regionId === region.id);
    if (own.length === 0) {
      lines.push("- 未绑定代码", "");
      continue;
    }
    for (const link of own) {
      lines.push(
        `- \`${link.code.path}\` ${codeLocation(link)} · ${linkRoleLabel(link.role)}`,
      );
      const note = link.note.replace(/\s+/g, " ").trim();
      if (note) {
        lines.push(`  - ${note}`);
      }
      for (const item of file.evidence ?? []) {
        if (item.linkId === link.id) {
          lines.push(`  - 证据：\`${item.path}\``);
        }
      }
    }
    lines.push("");
  }
  if (loose.length) {
    lines.push("## 未归入区域的关联", "");
    for (const link of loose) {
      lines.push(
        `- ${link.theory.quote.text.replace(/\s+/g, " ").trim()} → \`${link.code.path}\` ${codeLocation(link)} · ${linkRoleLabel(link.role)}`,
      );
    }
    lines.push("");
  }
  return lines.join("\n");
}
