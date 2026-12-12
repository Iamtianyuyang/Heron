export {
  headingSlugs,
  slugifyHeading as slugify,
} from "../../lib/headingSlugs";

export function markdownTitle(markdown: string): string | null {
  let fallback: string | null = null;
  for (const line of markdown.split(/\r?\n/)) {
    const match = /^\s{0,3}(#{1,6})\s+(.*?)\s*#*\s*$/.exec(line);
    if (!match) {
      continue;
    }
    const text = match[2]
      .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
      .replace(/[*_`~]/g, "")
      .trim();
    if (!text) {
      continue;
    }
    if (match[1].length === 1) {
      return text;
    }
    if (fallback === null) {
      fallback = text;
    }
  }
  return fallback;
}
