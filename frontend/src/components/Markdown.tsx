import katex from "katex";
import "katex/dist/katex.min.css";
import { Fragment, type ReactNode } from "react";

type Block =
  | { kind: "heading"; level: number; text: string }
  | { kind: "paragraph"; text: string }
  | { kind: "list"; ordered: boolean; items: string[] }
  | { kind: "code"; text: string }
  | { kind: "math"; text: string }
  | { kind: "quote"; text: string }
  | { kind: "rule" };

function renderMath(tex: string, display: boolean): string {
  return katex.renderToString(tex, {
    displayMode: display,
    throwOnError: false,
    strict: "ignore",
    trust: false,
    errorColor: "#8a3b32",
  });
}

function parseBlocks(source: string): Block[] {
  const lines = source.replace(/\r\n/g, "\n").split("\n");
  const blocks: Block[] = [];
  let index = 0;
  while (index < lines.length) {
    const line = lines[index];
    const trimmed = line.trim();
    if (!trimmed) {
      index += 1;
      continue;
    }
    if (trimmed.startsWith("```")) {
      const body: string[] = [];
      index += 1;
      while (index < lines.length && !lines[index].trim().startsWith("```")) {
        body.push(lines[index]);
        index += 1;
      }
      if (index < lines.length) {
        index += 1;
      }
      blocks.push({ kind: "code", text: body.join("\n") });
      continue;
    }
    if (trimmed === "$$") {
      const body: string[] = [];
      index += 1;
      while (index < lines.length && lines[index].trim() !== "$$") {
        body.push(lines[index]);
        index += 1;
      }
      if (index < lines.length) {
        index += 1;
      }
      blocks.push({ kind: "math", text: body.join("\n") });
      continue;
    }
    if (trimmed.startsWith("$$") && trimmed.endsWith("$$") && trimmed.length > 4) {
      blocks.push({ kind: "math", text: trimmed.slice(2, -2) });
      index += 1;
      continue;
    }
    const heading = trimmed.match(/^(#{1,6})\s+(.*)$/);
    if (heading) {
      blocks.push({
        kind: "heading",
        level: heading[1].length,
        text: heading[2],
      });
      index += 1;
      continue;
    }
    if (/^---+$/.test(trimmed) || /^\*\*\*+$/.test(trimmed)) {
      blocks.push({ kind: "rule" });
      index += 1;
      continue;
    }
    if (trimmed.startsWith(">")) {
      const body: string[] = [];
      while (index < lines.length && lines[index].trim().startsWith(">")) {
        body.push(lines[index].trim().replace(/^>\s?/, ""));
        index += 1;
      }
      blocks.push({ kind: "quote", text: body.join(" ") });
      continue;
    }
    if (/^([-*]|\d+\.)\s+/.test(trimmed)) {
      const ordered = /^\d+\.\s+/.test(trimmed);
      const items: string[] = [];
      while (index < lines.length) {
        const item = lines[index].trim();
        if (!/^([-*]|\d+\.)\s+/.test(item)) {
          break;
        }
        if (/^\d+\.\s+/.test(item) !== ordered) {
          break;
        }
        items.push(item.replace(/^([-*]|\d+\.)\s+/, ""));
        index += 1;
      }
      blocks.push({ kind: "list", ordered, items });
      continue;
    }
    const paragraph: string[] = [trimmed];
    index += 1;
    while (index < lines.length) {
      const next = lines[index].trim();
      if (
        !next ||
        next.startsWith("#") ||
        next.startsWith("```") ||
        next.startsWith("$$") ||
        next.startsWith(">") ||
        /^([-*]|\d+\.)\s+/.test(next) ||
        /^---+$/.test(next)
      ) {
        break;
      }
      paragraph.push(next);
      index += 1;
    }
    blocks.push({ kind: "paragraph", text: paragraph.join(" ") });
  }
  return blocks;
}

const INLINE_PATTERN =
  /(`[^`\n]+`|\$\$[^$]+\$\$|\$[^$\n]+\$|\*\*[^*\n]+\*\*|\[[^\]\n]+\]\([^)\s]+\)|\*[^*\n]+\*)/g;

function renderInline(text: string): ReactNode[] {
  const pieces = text.split(INLINE_PATTERN).filter((piece) => piece !== "");
  return pieces.map((piece, index) => {
    const key = `${index}-${piece.slice(0, 12)}`;
    if (piece.startsWith("`") && piece.endsWith("`")) {
      return <code key={key}>{piece.slice(1, -1)}</code>;
    }
    if (piece.startsWith("$$") && piece.endsWith("$$")) {
      return (
        <span
          key={key}
          className="math-inline"
          dangerouslySetInnerHTML={{
            __html: renderMath(piece.slice(2, -2), false),
          }}
        />
      );
    }
    if (piece.startsWith("$") && piece.endsWith("$")) {
      return (
        <span
          key={key}
          className="math-inline"
          dangerouslySetInnerHTML={{
            __html: renderMath(piece.slice(1, -1), false),
          }}
        />
      );
    }
    if (piece.startsWith("**") && piece.endsWith("**")) {
      return <strong key={key}>{renderInline(piece.slice(2, -2))}</strong>;
    }
    if (piece.startsWith("*") && piece.endsWith("*")) {
      return <em key={key}>{renderInline(piece.slice(1, -1))}</em>;
    }
    const link = piece.match(/^\[([^\]]+)\]\(([^)]+)\)$/);
    if (link) {
      const url = link[2];
      if (!/^(https?:\/\/|mailto:)/i.test(url)) {
        return <Fragment key={key}>{link[1]}</Fragment>;
      }
      return (
        <a key={key} href={url} target="_blank" rel="noreferrer" title={url}>
          {link[1]}
        </a>
      );
    }
    return <Fragment key={key}>{piece}</Fragment>;
  });
}

function Heading({ level, text }: { level: number; text: string }) {
  const content = renderInline(text);
  if (level === 1) {
    return <h2>{content}</h2>;
  }
  if (level === 2) {
    return <h3>{content}</h3>;
  }
  return <h4>{content}</h4>;
}

export default function Markdown({ source }: { source: string }) {
  const blocks = parseBlocks(source);
  return (
    <div className="markdown">
      {blocks.map((block, index) => {
        switch (block.kind) {
          case "heading":
            return <Heading key={index} level={block.level} text={block.text} />;
          case "paragraph":
            return <p key={index}>{renderInline(block.text)}</p>;
          case "list":
            return block.ordered ? (
              <ol key={index}>
                {block.items.map((item, itemIndex) => (
                  <li key={itemIndex}>{renderInline(item)}</li>
                ))}
              </ol>
            ) : (
              <ul key={index}>
                {block.items.map((item, itemIndex) => (
                  <li key={itemIndex}>{renderInline(item)}</li>
                ))}
              </ul>
            );
          case "code":
            return (
              <pre key={index} className="md-code">
                <code>{block.text}</code>
              </pre>
            );
          case "math":
            return (
              <div
                key={index}
                className="math-block"
                dangerouslySetInnerHTML={{
                  __html: renderMath(block.text, true),
                }}
              />
            );
          case "quote":
            return (
              <blockquote key={index}>{renderInline(block.text)}</blockquote>
            );
          case "rule":
            return <hr key={index} />;
          default:
            return null;
        }
      })}
    </div>
  );
}
