import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import type { Plugin } from "vite";

const PINNED_VERSION = "3.5.1";
const VENDORED_IMPORT = "./dompurify/dompurify.js";
const sanitizerSource = fileURLToPath(
  new URL("../node_modules/monaco-editor/esm/vs/base/browser/domSanitize.js", import.meta.url),
);
const vendoredSource = fileURLToPath(
  new URL(
    "../node_modules/monaco-editor/esm/vs/base/browser/dompurify/dompurify.js",
    import.meta.url,
  ),
);
const packageSource = fileURLToPath(
  new URL("../node_modules/dompurify/dist/purify.es.mjs", import.meta.url),
);

function versionBanners(code: string): string[] {
  return [...code.matchAll(/DOMPurify (\d+\.\d+\.\d+)/g)].map((match) => match[1]);
}

function readSource(source: string, name: string): string {
  try {
    return readFileSync(source, "utf8");
  } catch {
    throw new Error(`${name} is missing; not bundling an unverified sanitizer`);
  }
}

function readSources() {
  return {
    monacoSource: readSource(sanitizerSource, "Monaco domSanitize.js"),
    pinnedSource: readSource(packageSource, "DOMPurify package"),
    vendoredSource: readSource(vendoredSource, "Monaco vendored DOMPurify"),
  };
}

export function validateMonacoSanitizerSources(
  monacoSource: string,
  pinnedSource: string,
  vendored: string,
): void {
  const imports = [...monacoSource.matchAll(/from\s+["']([^"']*dompurify[^"']*)["']/g)].map(
    (match) => match[1],
  );
  if (imports.length !== 1 || imports[0] !== VENDORED_IMPORT) {
    throw new Error(
      `Monaco sanitizer import changed (${imports.join(", ") || "none"}); update the DOMPurify redirect`,
    );
  }

  if (!versionBanners(pinnedSource).includes(PINNED_VERSION)) {
    throw new Error(`DOMPurify package does not contain the pinned ${PINNED_VERSION} build`);
  }
  if (!versionBanners(vendored).includes("3.4.8")) {
    throw new Error("Monaco vendored DOMPurify changed; update the guarded replacement");
  }
}

export function monacoSanitizerPlugin(
  sources: ReturnType<typeof readSources> = readSources(),
): Plugin {
  const { monacoSource, pinnedSource, vendoredSource: vendored } = sources;
  return {
    name: "heron:monaco-dompurify",
    enforce: "pre",
    buildStart() {
      validateMonacoSanitizerSources(monacoSource, pinnedSource, vendored);
    },
    resolveId(source, importer) {
      const importerPath = importer?.replaceAll("\\", "/").split("?")[0];
      if (
        source === VENDORED_IMPORT &&
        importerPath === sanitizerSource.replaceAll("\\", "/")
      ) {
        return packageSource;
      }
    },
    generateBundle(_options, bundle) {
      const modules = Object.values(bundle)
        .filter((item) => item.type === "chunk")
        .flatMap((item) => Object.keys(item.modules ?? {}))
        .map((id) => resolve(id));
      const sanitizerModules = modules.filter(
        (id) => id === resolve(sanitizerSource),
      );
      const pinnedModules = modules.filter((id) => id === resolve(packageSource));
      const vendoredModules = modules.filter((id) =>
        id.replaceAll("\\", "/").endsWith("/dompurify/dompurify.js"),
      );
      if (
        sanitizerModules.length !== 1 ||
        pinnedModules.length !== 1 ||
        vendoredModules.length !== 0
      ) {
        throw new Error(
          `Production editor must contain only DOMPurify ${PINNED_VERSION}; found sanitizer=${sanitizerModules.length} pinned=${pinnedModules.length} vendored=${vendoredModules.length}`,
        );
      }
    },
  };
}
