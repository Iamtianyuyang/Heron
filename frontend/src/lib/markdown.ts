import MarkdownIt from "markdown-it";
import katex from "katex";
import "katex/dist/katex.min.css";

function createMarkdown(breaks: boolean) {
  const md = new MarkdownIt({
    html: false,
    linkify: true,
    breaks,
    typographer: false,
  });

  md.inline.ruler.before("escape", "math_inline", (state, silent) => {
    if (state.src.charCodeAt(state.pos) !== 0x24) {
      return false;
    }
    if (state.src.charCodeAt(state.pos + 1) === 0x24) {
      // The block rule owns `$$`.
      return false;
    }
    let end = state.pos + 1;
    while (end < state.posMax) {
      if (
        state.src.charCodeAt(end) === 0x24 &&
        state.src.charCodeAt(end - 1) !== 0x5c
      ) {
        break;
      }
      end += 1;
    }
    if (end >= state.posMax) {
      return false;
    }
    if (!silent) {
      const token = state.push("math_inline", "math", 0);
      token.content = state.src.slice(state.pos + 1, end);
      token.markup = "$";
    }
    state.pos = end + 1;
    return true;
  });

  md.block.ruler.before(
    "fence",
    "math_block",
    (state, startLine, endLine, silent) => {
      const lineStart = state.bMarks[startLine] + state.tShift[startLine];
      const lineEnd = state.eMarks[startLine];
      const line = state.src.slice(lineStart, lineEnd).trim();
      if (!line.startsWith("$$")) {
        return false;
      }
      if (line.length > 4 && line.endsWith("$$")) {
        if (!silent) {
          const token = state.push("math_block", "math", 0);
          token.content = line.slice(2, -2);
          token.markup = "$$";
          token.map = [startLine, startLine + 1];
        }
        state.line = startLine + 1;
        return true;
      }
      const body: string[] = [];
      const first = line.slice(2).trim();
      if (first) {
        body.push(first);
      }
      for (let next = startLine + 1; next < endLine; next += 1) {
        const nextStart = state.bMarks[next] + state.tShift[next];
        const nextEnd = state.eMarks[next];
        const nextLine = state.src.slice(nextStart, nextEnd);
        if (nextLine.trim() === "$$") {
          if (!silent) {
            const token = state.push("math_block", "math", 0);
            token.content = body.join("\n");
            token.markup = "$$";
            token.map = [startLine, next + 1];
          }
          state.line = next + 1;
          return true;
        }
        body.push(nextLine);
      }
      return false;
    },
  );

  md.renderer.rules.math_inline = (tokens, index) =>
    `<span class="math-inline">${katex.renderToString(tokens[index].content, {
      displayMode: false,
      throwOnError: false,
      strict: "ignore",
      trust: false,
      errorColor: "#8a3b32",
    })}</span>`;

  md.renderer.rules.math_block = (tokens, index) =>
    `<div class="math-block">${katex.renderToString(tokens[index].content, {
      displayMode: true,
      throwOnError: false,
      strict: "ignore",
      trust: false,
      errorColor: "#8a3b32",
    })}</div>\n`;

  const defaultLinkOpen =
    md.renderer.rules.link_open ??
    ((tokens, index, options, _env, self) =>
      self.renderToken(tokens, index, options));

  md.renderer.rules.link_open = (tokens, index, options, env, self) => {
    tokens[index].attrSet("target", "_blank");
    tokens[index].attrSet("rel", "noreferrer");
    return defaultLinkOpen(tokens, index, options, env, self);
  };

  return md;
}

const documentMarkdown = createMarkdown(false);
const agentMarkdown = createMarkdown(true);

export function renderMarkdown(source: string): string {
  return documentMarkdown.render(source);
}

export function renderAgentMarkdown(source: string): string {
  return agentMarkdown.render(source);
}
