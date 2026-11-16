export function slugify(value: string): string {
  let result = "";
  for (const character of value.trim().toLowerCase()) {
    if (/[\p{L}\p{N}_-]/u.test(character)) {
      result += character;
    } else if (/\s/u.test(character)) {
      result += "-";
    }
  }
  return result;
}

export function headingSlugs(markdown: string): Set<string> {
  const slugs = new Set<string>();
  for (const line of markdown.split(/\r?\n/)) {
    const heading = line.trimStart();
    let hashes = 0;
    while (hashes < heading.length && heading[hashes] === "#") {
      hashes += 1;
    }
    if (hashes > 0 && heading[hashes] === " ") {
      slugs.add(slugify(heading.slice(hashes)));
    }
  }
  return slugs;
}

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
