import { describe, expect, it } from "vitest";
import {
  codeLanguageLabel,
  extractCodeSymbols,
  filterSymbols,
  hasCbmSourceExtension,
  outlineReportFromMemory,
} from "../codeSymbols";

describe("local code structure", () => {
  it("lists Python classes, methods and free functions with accurate line spans", () => {
    const report = extractCodeSymbols(
      "vllm/attention/layer.py",
      [
        "class Attention(nn.Module):",
        "    def __init__(self, heads: int):",
        "        self.heads = heads",
        "",
        "    def forward(self, hidden):",
        "        return hidden",
        "",
        "def build_attention(scale: float):",
        "    return Attention(scale)",
      ].join("\n"),
    );
    expect(report.language).toBe("python");
    expect(report.symbols.map(({ name, kind, line, endLine, depth }) => ({
      name, kind, line, endLine, depth,
    }))).toEqual([
      { name: "Attention", kind: "class", line: 1, endLine: 7, depth: 0 },
      { name: "__init__", kind: "method", line: 2, endLine: 4, depth: 1 },
      { name: "forward", kind: "method", line: 5, endLine: 7, depth: 1 },
      { name: "build_attention", kind: "function", line: 8, endLine: 9, depth: 0 },
    ]);
  });

  it("understands TypeScript functions, interfaces and class methods", () => {
    const symbols = extractCodeSymbols(
      "src/server.ts",
      [
        "export interface CacheOptions {",
        "  limit: number;",
        "}",
        "export async function warmCache(options: CacheOptions) {",
        "  return options.limit;",
        "}",
        "export class Cache {",
        "  constructor(private limit: number) {}",
        "  async get(key: string): Promise<string> {",
        "    return key;",
        "  }",
        "}",
      ].join("\n"),
    ).symbols.map(({ name, kind }) => ({ name, kind }));
    expect(symbols).toEqual([
      { name: "CacheOptions", kind: "interface" },
      { name: "warmCache", kind: "function" },
      { name: "Cache", kind: "class" },
      { name: "constructor", kind: "method" },
      { name: "get", kind: "method" },
    ]);
  });

  it("supports Rust impl methods and Go receiver methods", () => {
    expect(
      extractCodeSymbols(
        "src/cache.rs",
        "pub struct Cache<T> { value: T }\nimpl<T> Cache<T> {\n    pub async fn get(&self) -> T {\n        self.value\n    }\n}\npub fn open() {}",
      ).symbols.map((symbol) => `${symbol.kind}:${symbol.name}`),
    ).toContain("method:get");
    expect(
      extractCodeSymbols(
        "cache.go",
        "package cache\ntype Cache struct { n int }\nfunc (c *Cache) Get() int {\n return c.n\n}\nfunc Open() *Cache { return nil }",
      ).symbols.map((symbol) => `${symbol.kind}:${symbol.name}`),
    ).toEqual(["struct:Cache", "method:Get", "function:Open"]);
  });

  it("filters by declaration or parent while keeping enclosing classes", () => {
    const symbols = extractCodeSymbols(
      "cache.py",
      "class Cache:\n    def get(self):\n        return 1\n    def clear(self):\n        return 2\n\ndef open(): pass\n",
    ).symbols;
    expect(filterSymbols(symbols, "get").map((symbol) => symbol.name)).toEqual(["Cache", "get"]);
    expect(filterSymbols(symbols, "Cache.get").map((symbol) => symbol.name)).toEqual(["Cache", "get"]);
    expect(filterSymbols(symbols, "").length).toBe(4);
  });

  it("converts codebase-memory-mcp outlines including C++ fields and macros", () => {
    const content = [
      "struct BlockInfo {",
      "  int d;",
      "};",
      "#define CHECK(x) x",
      "void run() {}",
    ].join("\n");
    const report = outlineReportFromMemory("csrc/block.cu", content, {
      truncated: true,
      symbols: [
        { name: "BlockInfo", kind: "struct", line: 1, endLine: 3, depth: 0, parent: null },
        { name: "d", kind: "variable", line: 2, endLine: 2, depth: 1, parent: "BlockInfo" },
        { name: "CHECK", kind: "macro", line: 4, endLine: 4, depth: 0, parent: null },
        { name: "run", kind: "function", line: 5, endLine: 5, depth: 0, parent: null },
        { name: "Unknown", kind: "mystery", line: 5, endLine: 5, depth: 0, parent: null },
      ],
    });
    expect(report.truncated).toBe(true);
    expect(report.language).toBe("plain");
    expect(
      report.symbols.map(({ name, kind, line, endLine, depth, parent, detail }) => ({
        name, kind, line, endLine, depth, parent, detail,
      })),
    ).toEqual([
      { name: "BlockInfo", kind: "struct", line: 1, endLine: 3, depth: 0, parent: undefined, detail: "struct BlockInfo {" },
      { name: "d", kind: "variable", line: 2, endLine: 2, depth: 1, parent: "BlockInfo", detail: "int d;" },
      { name: "CHECK", kind: "macro", line: 4, endLine: 4, depth: 0, parent: undefined, detail: "#define CHECK(x) x" },
      { name: "run", kind: "function", line: 5, endLine: 5, depth: 0, parent: undefined, detail: "void run() {}" },
    ]);
    expect(filterSymbols(report.symbols, "BlockInfo.d").map((symbol) => symbol.name)).toEqual([
      "BlockInfo",
      "d",
    ]);
    expect(codeLanguageLabel("csrc/block.cu", "plain")).toBe("CUDA");
    expect(codeLanguageLabel("include/block.h", "plain")).toBe("C / C++");
    expect(codeLanguageLabel("src/cache.rs", "rust")).toBe("Rust");
    expect(hasCbmSourceExtension("code/mha.py")).toBe(true);
    expect(hasCbmSourceExtension("README.md")).toBe(false);
  });
});
