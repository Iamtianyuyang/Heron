export interface Token {
  text: string;
  className?: string;
}

const PY_KEYWORDS = new Set([
  "and",
  "as",
  "assert",
  "async",
  "await",
  "break",
  "class",
  "continue",
  "def",
  "del",
  "elif",
  "else",
  "except",
  "finally",
  "for",
  "from",
  "global",
  "if",
  "import",
  "in",
  "is",
  "lambda",
  "nonlocal",
  "not",
  "or",
  "pass",
  "raise",
  "return",
  "try",
  "while",
  "with",
  "yield",
]);

const PY_CONSTANTS = new Set(["True", "False", "None"]);
const PY_BUILTINS = new Set([
  "abs",
  "all",
  "any",
  "dict",
  "enumerate",
  "float",
  "int",
  "len",
  "list",
  "max",
  "min",
  "print",
  "range",
  "set",
  "sorted",
  "str",
  "sum",
  "tuple",
  "zip",
]);

function tokenizePython(content: string): Token[][] {
  let block: string | null = null;
  let expectName = false;
  return content.split("\n").map((line) => {
    const tokens: Token[] = [];
    const push = (text: string, className?: string) => {
      if (text) {
        tokens.push({ text, className });
      }
    };
    let index = 0;
    while (index < line.length) {
      if (block) {
        const end = line.indexOf(block, index);
        if (end === -1) {
          push(line.slice(index), "tok-string");
          break;
        }
        push(line.slice(index, end + block.length), "tok-string");
        index = end + block.length;
        block = null;
        continue;
      }
      const rest = line.slice(index);
      const triple = rest.match(/^[rRuUbBfF]{0,2}("""|''')/);
      if (triple) {
        const quote = triple[1];
        const contentStart = index + triple[0].length;
        const end = line.indexOf(quote, contentStart);
        if (end === -1) {
          push(line.slice(index), "tok-string");
          block = quote;
          break;
        }
        push(line.slice(index, end + quote.length), "tok-string");
        index = end + quote.length;
        continue;
      }
      const comment = rest.match(/^#.*/);
      if (comment) {
        push(comment[0], "tok-comment");
        break;
      }
      const string = rest.match(/^[rRuUbBfF]{0,2}("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')/);
      if (string) {
        push(string[0], "tok-string");
        index += string[0].length;
        continue;
      }
      const decorator = rest.match(/^@[\w.]+/);
      if (decorator) {
        push(decorator[0], "tok-decorator");
        index += decorator[0].length;
        continue;
      }
      const number = rest.match(
        /^(?:0[xX][0-9a-fA-F_]+|0[bB][01_]+|0[oO][0-7_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?)/,
      );
      if (number) {
        push(number[0], "tok-number");
        index += number[0].length;
        continue;
      }
      const word = rest.match(/^[A-Za-z_]\w*/);
      if (word) {
        const value = word[0];
        let className: string | undefined;
        if (PY_KEYWORDS.has(value)) {
          className = "tok-keyword";
          if (value === "def" || value === "class") {
            expectName = true;
          }
        } else if (PY_CONSTANTS.has(value)) {
          className = "tok-constant";
        } else if (expectName) {
          className = "tok-def";
          expectName = false;
        } else if (PY_BUILTINS.has(value)) {
          className = "tok-builtin";
        } else if (rest[value.length] === "(") {
          className = "tok-call";
        }
        push(value, className);
        index += value.length;
        continue;
      }
      expectName = false;
      push(rest[0]);
      index += 1;
    }
    expectName = false;
    return tokens;
  });
}

function tokenizeMarkdown(content: string): Token[][] {
  let fence = false;
  return content.split("\n").map((line) => {
    if (line.trim().startsWith("```")) {
      fence = !fence;
      return [{ text: line, className: "tok-comment" }];
    }
    if (fence) {
      return [{ text: line, className: "tok-string" }];
    }
    if (/^#{1,6}\s/.test(line)) {
      return [{ text: line, className: "tok-heading" }];
    }
    if (/^\s*([-*]|\d+\.)\s/.test(line)) {
      return [{ text: line, className: "tok-list" }];
    }
    return [{ text: line }];
  });
}

export function highlightLines(path: string, content: string): Token[][] {
  const extension = path.split(".").pop()?.toLowerCase() ?? "";
  if (extension === "py" || extension === "pyi") {
    return tokenizePython(content);
  }
  if (extension === "md" || extension === "markdown") {
    return tokenizeMarkdown(content);
  }
  return content.split("\n").map((line) => [{ text: line }]);
}
