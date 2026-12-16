import type { TheoryRegion, TheoryLink } from "./types";

function relative(path: string) {
  return "../" + path.split("/").map(part => encodeURIComponent(part).replaceAll("(", "%28").replaceAll(")", "%29")).join("/");
}

export function cardDocument(title: string, cards: TheoryRegion[], links: TheoryLink[]) {
  const name = title.trim().replace(/\.md$/i, "").trim();
  if (!name || name.startsWith(".") || /[\\/:*?"<>|\x00-\x1f]/.test(name) ||
    name.endsWith(".") || new TextEncoder().encode(name).length > 180) {
    throw new Error("请输入简短的文档标题，避开路径符号和特殊字符。");
  }
  if (!cards.length) throw new Error("至少选择一张卡片。");
  const lines = ["# " + name, ""];
  for (const card of cards) {
    const { start, end, path } = card.theory;
    const quote = start.text === end.text ? start.text : start.text + " … " + end.text;
    lines.push("## " + card.label.replace(/[\r\n]+/g, " "), "");
    if (card.summary.trim()) lines.push(card.summary.trim(), "");
    lines.push(...quote.split(/\r?\n/).map(line => "> " + line), "",
      "[回到原文](" + relative(path) + "#heron-card-" + encodeURIComponent(card.id) + ") · " + path, "");
    for (const { code, regionId, muted } of links) {
      if (!muted && regionId === card.id) {
        const range = "#L" + code.start + "-L" + code.end;
        lines.push("- [`" + code.path + ":L" + code.start + "–" + code.end + "`](" + relative(code.path) + range + ")" +
          (code.symbol ? " · " + code.symbol : ""));
      }
    }
    lines.push("");
  }
  return { path: "theory/" + name + ".md", text: lines.join("\n").trimEnd() + "\n" };
}
