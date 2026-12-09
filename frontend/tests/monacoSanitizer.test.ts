import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import test from "node:test";
import { createServer } from "vite";
import {
  monacoSanitizerPlugin,
  validateMonacoSanitizerSources,
} from "../vite.monacoSanitizer.ts";

const workspace = resolve(process.cwd(), "..");
const sanitizer = join(
  workspace,
  "node_modules/monaco-editor/esm/vs/base/browser/domSanitize.js",
);
const vendored = join(
  workspace,
  "node_modules/monaco-editor/esm/vs/base/browser/dompurify/dompurify.js",
);
const pinned = join(workspace, "node_modules/dompurify/dist/purify.es.mjs");

function hook<T>(value: T | { handler: T } | undefined): T {
  assert.ok(value);
  return typeof value === "function" || !("handler" in Object(value)) ? (value as T) : value.handler;
}

test("redirects Monaco's private sanitizer import to the pinned package", () => {
  const plugin = monacoSanitizerPlugin();
  const resolveId = hook(plugin.resolveId) as (
    source: string,
    importer: string,
  ) => string | undefined;
  assert.equal(
    resolveId("./dompurify/dompurify.js", sanitizer),
    join(workspace, "node_modules/dompurify/dist/purify.es.mjs"),
  );
  assert.equal(resolveId("./other/dompurify.js", sanitizer), undefined);
  assert.equal(resolveId("./dompurify/dompurify.js", join(workspace, "src/domSanitize.js")), undefined);
  assert.throws(
    () =>
      validateMonacoSanitizerSources(
        "import purify from './other/dompurify.js';",
        readFileSync(pinned, "utf8"),
        readFileSync(vendored, "utf8"),
      ),
    /import changed/,
  );
  assert.throws(
    () =>
      validateMonacoSanitizerSources(
        readFileSync(sanitizer, "utf8"),
        "",
        readFileSync(vendored, "utf8"),
      ),
    /does not contain the pinned/,
  );
});

test("production guard rejects the old implementation and accepts the pin", () => {
  const plugin = monacoSanitizerPlugin();
  const generateBundle = hook(plugin.generateBundle) as (
    options: object,
    bundle: Record<string, object>,
  ) => void;
  const sanitizerId = sanitizer;
  const pinnedId = pinned;
  const vendoredId = vendored;
  assert.throws(
    () =>
      generateBundle(
        {},
        {
          "editor.js": {
            type: "chunk",
            modules: { [sanitizerId]: {}, [vendoredId]: {} },
            code: "",
          },
        },
      ),
    /pinned=0 vendored=1/,
  );
  assert.throws(
    () =>
      generateBundle(
        {},
        {
          "editor.js": {
            type: "chunk",
            modules: { [sanitizerId]: {}, [pinnedId]: {}, [vendoredId]: {} },
            code: "",
          },
        },
      ),
    /only DOMPurify 3\.5\.1/,
  );
  assert.throws(
    () => generateBundle({}, { "editor.js": { type: "chunk", modules: {}, code: "" } }),
    /only DOMPurify 3\.5\.1/,
  );
  generateBundle(
    {},
    {
      "editor.js": {
        type: "chunk",
        modules: { [sanitizerId]: {}, [pinnedId]: {} },
        code: "",
      },
    },
  );
});

test("development resolves the sanitizer import to the pinned source", async () => {
  const cacheDir = mkdtempSync(join(tmpdir(), "heron-sanitizer-"));
  try {
    const server = await createServer({
      configFile: false,
      root: workspace,
      cacheDir,
      optimizeDeps: { noDiscovery: true },
      plugins: [monacoSanitizerPlugin()],
      server: { middlewareMode: true },
    });
    try {
      await server.pluginContainer.buildStart();
      const transformed = await server.transformRequest(`/${sanitizer.replaceAll("\\", "/")}`);
      assert.ok(transformed);
      assert.match(
        transformed.code,
        /from "\/node_modules\/dompurify\/dist\/purify\.es\.mjs"/,
      );
      const dependency = await server.pluginContainer.resolveId(
        "/node_modules/dompurify/dist/purify.es.mjs",
      );
      assert.ok(dependency);
      assert.match(dependency.id.replaceAll("\\", "/"), /\/node_modules\/dompurify\/dist\/purify\.es\.mjs$/);
      assert.match(readFileSync(dependency.id, "utf8"), /DOMPurify 3\.5\.1/);
    } finally {
      await server.close();
    }
  } finally {
    rmSync(cacheDir, { recursive: true, force: true });
  }
});
