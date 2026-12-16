import assert from "node:assert/strict";
import { globSync, readFileSync, readdirSync } from "node:fs";
import path, { posix } from "node:path";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import ts from "typescript";
import { parse } from "vue/compiler-sfc";

const src = fileURLToPath(new URL("../src/", import.meta.url));
const topLevelDirs = new Set(["components", "composables", "features", "lib", "panels", "styles"]);
const topLevelFiles = new Set(["App.vue", "main.ts", "monaco-internals.d.ts"]);
const standard = "docs/code-standards.md#project-layout-and-code-placement";

function importsOf(file, source) {
  const found = [];
  function checkScript(text) {
    const tree = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, false, ts.ScriptKind.TS);
    function visit(node) {
      if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) {
        const specifier = node.moduleSpecifier;
        if (specifier && ts.isStringLiteralLike(specifier)) {
          const typeOnly = ts.isImportDeclaration(node)
            ? Boolean(node.importClause?.isTypeOnly)
            : node.isTypeOnly;
          found.push({ specifier: specifier.text, typeOnly });
        }
      } else if (ts.isCallExpression(node) &&
        (node.expression.kind === ts.SyntaxKind.ImportKeyword ||
          (ts.isIdentifier(node.expression) && node.expression.text === "require"))) {
        const first = node.arguments[0];
        if (first && ts.isStringLiteralLike(first)) found.push({ specifier: first.text, typeOnly: false });
      } else if (ts.isImportEqualsDeclaration(node) &&
        ts.isExternalModuleReference(node.moduleReference) &&
        ts.isStringLiteralLike(node.moduleReference.expression)) {
        found.push({ specifier: node.moduleReference.expression.text, typeOnly: false });
      }
      ts.forEachChild(node, visit);
    }
    visit(tree);
  }
  if (file.endsWith(".vue")) {
    const parsed = parse(source, { filename: file });
    assert.equal(parsed.errors.length, 0, `${file}: ${parsed.errors.join("; ")}`);
    for (const block of [parsed.descriptor.script, parsed.descriptor.scriptSetup]) {
      if (!block) continue;
      assert.ok(!block.src, `${file}: keep Vue scripts inline so placement can be checked`);
      checkScript(block.content);
    }
  } else {
    checkScript(source);
  }
  return found;
}

function targetOf(file, specifier) {
  if (!specifier.startsWith(".")) return null;
  const clean = specifier.split(/[?#]/, 1)[0].replaceAll("\\", "/");
  return posix.normalize(posix.join(posix.dirname(file), clean));
}

test("production source follows the code placement standard", () => {
  for (const entry of readdirSync(src)) {
    assert.ok(topLevelDirs.has(entry) || topLevelFiles.has(entry),
      `src/${entry}: unexpected top-level entry; add new layers to ${standard} and this test.`);
  }
  const files = globSync("**/*.{vue,ts,tsx,mts,cts,js,jsx,mjs,cjs}", { cwd: src })
    .map((name) => name.replaceAll("\\", "/"))
    .sort();
  for (const file of files) {
    if (file.split("/").includes("__tests__") || /\.(spec|test)\.[^.]+$/.test(file)) continue;
    const absolute = path.join(src, file);
    const source = readFileSync(absolute, "utf8");
    const fail = (message) => assert.fail(`${file}: ${message}; see ${standard}`);
    const parts = file.split("/");
    if (file.endsWith(".vue") && file !== "App.vue") {
      if (!["components", "panels", "features"].includes(parts[0])) {
        fail("Vue components belong in components/, panels/ or features/<name>/");
      }
      if (!/^[A-Z][A-Za-z0-9]*\.vue$/.test(parts.at(-1))) {
        fail("Vue component files use PascalCase names");
      }
    }
    if (parts[0] === "styles" && !file.endsWith(".css")) fail("styles/ contains only stylesheets");
    for (const { specifier, typeOnly } of importsOf(file, source)) {
      const target = targetOf(file, specifier);
      if (!target) continue;
      if (parts[0] === "lib") {
        if (/^(components|panels|features|composables)\//.test(target) || target.endsWith(".vue")) {
          fail(`lib must stay free of UI and feature imports (${specifier})`);
        }
      }
      if (parts[0] === "composables" && !typeOnly) {
        if (/^(components|panels|features)\//.test(target) || target.endsWith(".vue")) {
          fail(`composables may import only types from UI/features at runtime (${specifier})`);
        }
      }
      if (parts[0] === "features") {
        if (target.startsWith("panels/")) fail(`features must not depend on top-level panels (${specifier})`);
        const other = /^features\/([^/]+)\/.*\.vue$/.exec(target);
        if (other && other[1] !== parts[1]) {
          fail(`features must not import another feature's Vue screen (${specifier}); compose them in components/ or panels/`);
        }
      }
    }
  }
});
