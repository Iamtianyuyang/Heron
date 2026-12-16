import assert from "node:assert/strict";
import { globSync, readFileSync } from "node:fs";
import { posix } from "node:path";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import ts from "typescript";
import { parse } from "vue/compiler-sfc";

const src = fileURLToPath(new URL("../src/", import.meta.url));
const adapters = new Set(["lib/tauriBridge.ts", "lib/projectRun.ts"]);

function permitted(file, specifier, node) {
  const path = specifier.split(/[?#]/, 1)[0].replaceAll("\\", "/");
  const clause = ts.isImportDeclaration(node) ? node.importClause : undefined;
  if (path.startsWith("@tauri-apps/")) {
    // Application commands go through bindings.ts, even inside the adapters.
    const named = clause?.namedBindings;
    if (!adapters.has(file) || clause?.name || !named || !ts.isNamedImports(named)) return false;
    return named.elements.every((item) => {
      const name = (item.propertyName ?? item.name).text;
      return (path === "@tauri-apps/api/core" && name === "Channel") ||
        (path === "@tauri-apps/api/event" && name === "listen" && file === "lib/tauriBridge.ts") ||
        (path === "@tauri-apps/api/window" && name === "getCurrentWindow" && file === "lib/tauriBridge.ts");
    });
  }
  const target = path.startsWith(".")
    ? posix.join("/src", posix.dirname(file), path)
    : posix.normalize(path.replace(/^(?:@|~|src)\//, "/src/"));
  const local = target.toLowerCase().replace(/\.[cm]?[jt]s$/, "");
  if (local === "/src/lib/bindings") {
    return Boolean(clause) && (adapters.has(file) || (file === "lib/experimentParameters.ts" && clause.isTypeOnly));
  }
  if (local === "/src/lib/tauribridge") return file === "lib/bridge.ts" && Boolean(clause);
  return true;
}

function violations(file, source) {
  const errors = [];
  function checkScript(text, firstLine) {
    const tree = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, false,
      /\.[jt]sx$/.test(file) ? ts.ScriptKind.TSX : ts.ScriptKind.TS);
    function visit(node) {
      let specifier;
      if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) {
        specifier = node.moduleSpecifier;
      } else if (ts.isCallExpression(node) && (node.expression.kind === ts.SyntaxKind.ImportKeyword ||
        (ts.isIdentifier(node.expression) && node.expression.text === "require"))) {
        specifier = node.arguments[0];
      } else if (ts.isExternalModuleReference(node)) {
        specifier = node.expression;
      }
      const member = ts.isElementAccessExpression(node) ? node.argumentExpression : node;
      const rawGlobal = (ts.isIdentifier(node) || (member !== node && ts.isStringLiteralLike(member))) &&
        (member.text === "__TAURI_INTERNALS__" || member.text === "__TAURI__");
      if (rawGlobal || (specifier && (!ts.isStringLiteralLike(specifier) || !permitted(file, specifier.text, node)))) {
        const line = firstLine + tree.getLineAndCharacterOfPosition(node.getStart(tree)).line;
        errors.push(`${file}:${line}: ${(specifier ?? member).getText(tree)}: use BridgeKey or the project run adapter; keep desktop imports in lib/tauriBridge.ts or lib/projectRun.ts.`);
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
      assert.ok(!block.src, `${file}: use inline Vue scripts so desktop imports can be checked`);
      checkScript(block.content, block.loc.start.line);
    }
  } else {
    checkScript(source, 1);
  }
  return errors;
}

test("production source uses the desktop adapters", () => {
  const files = globSync("**/*.{vue,ts,tsx,mts,cts,js,jsx,mjs,cjs}", { cwd: src })
    .map((name) => name.replaceAll("\\", "/"))
    .filter((name) => !name.split("/").includes("__tests__") && !/\.(spec|test)\.[^.]+$/.test(name));
  for (const key of ["App.vue", "lib/bindings.ts", ...adapters]) {
    assert.ok(files.includes(key), `Source scan missed ${key}; check the test's source root and globs.`);
  }
  const errors = files.filter((name) => name !== "lib/bindings.ts")
    .flatMap((name) => violations(name, readFileSync(`${src}/${name}`, "utf8")));
  assert.equal(errors.length, 0, errors.join("\n"));
});

test("desktop imports stay in adapters, including imports in a Vue setup block", () => {
  const source = `<script setup lang="ts">
// import { invoke } from '@tauri-apps/api/core';
import { BridgeKey } from '../lib/bridge';
import {
  invoke as send
} from '@tauri-apps/api/core';
</script>`;
  const errors = violations("panels/Example.vue", source);
  assert.equal(errors.length, 1);
  assert.match(errors[0], /panels\/Example.vue:4:.*@tauri-apps\/api\/core.*BridgeKey/);
});

test("new modules cannot bypass the bridge via re-exports, lazy imports or desktop globals", () => {
  for (const example of [
    `export { commands as run } from '../../src/lib/bindings.ts';`,
    `import { commands } from '@/lib/bindings';`,
    `const api = await import('../lib/tauriBridge');`,
    `const api = require('@tauri-apps/api/core');`,
    `window.__TAURI_INTERNALS__.invoke('load_links');`,
    `window['__TAURI__'].core.invoke('load_links');`,
  ]) {
    assert.equal(violations("new/feature.ts", example).length, 1, example);
  }
  assert.deepEqual(violations("new/feature.ts", `const note = 'window.__TAURI__.core';`), []);
  assert.deepEqual(violations("new/feature.ts", `import { data } from './bindings';`), []);
});

test("the adapters themselves cannot silently switch to untyped invoke", () => {
  const legal = `import { Channel as Events } from '@tauri-apps/api/core';`;
  assert.deepEqual(violations("lib/projectRun.ts", legal), []);
  assert.equal(violations("lib/projectRun.ts", legal.replace("Channel", "invoke")).length, 1);
  assert.equal(violations("lib/projectRun.ts", `export { commands } from './bindings';`).length, 1);
  assert.equal(violations("lib/bridge.ts", `export * from './tauriBridge';`).length, 1);
  assert.equal(violations("lib/experimentParameters.ts", `import { commands } from './bindings';`).length, 1);
});
