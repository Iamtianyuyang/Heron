import { isCodePath } from "../../lib/codeRoots";
import { errorMessage } from "../../lib/errors";
import { isTextPath } from "../../lib/files";
import type { ProjectEntry } from "../../lib/types";
import {
  FILE_READ_CONCURRENCY,
  MAX_REFERENCES_PER_MODULE,
  MAX_REFERENCES_PER_SYMBOL,
} from "./limits";
import {
  resolveTheoryReference,
  resolveValidationReference,
  type FileReadResult,
  type ProjectFileReader,
} from "./links";
import type {
  AlgorithmCounts,
  AlgorithmIndex,
  AlgorithmInterface,
  AlgorithmModule,
  ModuleStatus,
  TheoryReference,
  ValidationReference,
} from "./model";
import { parsePythonModule } from "./python";

export const DEFAULT_FILE_LIMIT = 150;
const UNREGISTERED_PREVIEW = 20;

export interface AlgorithmIndexSource {
  entries: ProjectEntry[];
  readFile: (path: string) => Promise<string>;
}

export interface AlgorithmIndexOptions {
  maxFiles?: number;
  codeRoots?: string[];
}

function depth(path: string): number {
  return path.split("/").length;
}

function isTestPath(path: string): boolean {
  const segments = path.split("/");
  if (segments.includes("tests") || segments.includes("__pycache__")) {
    return true;
  }
  const name = segments[segments.length - 1] ?? "";
  return /^test_.*\.py$/i.test(name) || /.*_test\.py$/i.test(name);
}

function isPython(path: string): boolean {
  return path.toLowerCase().endsWith(".py");
}

function dedupeTheory(references: TheoryReference[]): TheoryReference[] {
  const seen = new Set<string>();
  return references.filter((reference) => {
    if (seen.has(reference.reference)) {
      return false;
    }
    seen.add(reference.reference);
    return true;
  });
}

function dedupeValidation(
  references: ValidationReference[],
): ValidationReference[] {
  const seen = new Set<string>();
  return references.filter((reference) => {
    if (seen.has(reference.reference)) {
      return false;
    }
    seen.add(reference.reference);
    return true;
  });
}

function moduleStatus(
  theory: TheoryReference[],
  validation: ValidationReference[],
): { status: ModuleStatus; missing: string[] } {
  const missing: string[] = [];
  const resolvedTheory = theory.some((item) => item.state === "resolved");
  const resolvedValidation = validation.some(
    (item) => item.state === "resolved",
  );
  const broken = [...theory, ...validation].some(
    (item) => item.state !== "resolved",
  );
  if (theory.length === 0) {
    missing.push("缺少理论引用");
  }
  if (validation.length === 0) {
    missing.push("缺少验证入口");
  }
  if (theory.length > 0 && !resolvedTheory) {
    missing.push("理论引用均未解析");
  }
  if (validation.length > 0 && !resolvedValidation) {
    missing.push("验证入口均未解析");
  }
  if (broken) {
    missing.push("存在失效引用");
  }
  if (theory.length === 0 && validation.length === 0) {
    return { status: "pending", missing };
  }
  if (resolvedTheory && resolvedValidation && !broken) {
    return { status: "linked", missing };
  }
  return { status: "partial", missing };
}

async function buildInterface(
  parsed: ReturnType<typeof parsePythonModule>["interfaces"][number],
  reader: ProjectFileReader,
): Promise<AlgorithmInterface> {
  const [theory, validation] = await Promise.all([
    Promise.all(
      parsed.theory.map((reference) =>
        resolveTheoryReference(reference, reader),
      ),
    ),
    Promise.all(
      parsed.validation.map((reference) =>
        resolveValidationReference(reference, reader),
      ),
    ),
  ]);
  return {
    name: parsed.name,
    line: parsed.line,
    endLine: parsed.endLine,
    signature: parsed.signature,
    parameters: parsed.parameters,
    returns: parsed.returns,
    summary: parsed.summary,
    doc: parsed.doc,
    theory,
    validation,
    isPublic: parsed.isPublic,
    isMethod: parsed.isMethod,
  };
}

type ParsedInterface = ReturnType<
  typeof parsePythonModule
>["interfaces"][number];

interface CappedInterfaces {
  interfaces: ParsedInterface[];
  surplus: number;
}

/**
 * Apply the per-module reference budget. Symbol-level references are capped in
 * `parseReferences`; this keeps one module from resolving far more than one
 * symbol's worth even when many symbols contribute a few references each.
 */
function capModuleReferences(interfaces: ParsedInterface[]): CappedInterfaces {
  let remaining = MAX_REFERENCES_PER_MODULE;
  let surplus = 0;
  const capped = interfaces.map((item) => {
    const theory = item.theory.slice(0, Math.max(remaining, 0));
    remaining -= theory.length;
    const validation = item.validation.slice(0, Math.max(remaining, 0));
    remaining -= validation.length;
    surplus +=
      item.referenceSurplus +
      item.theory.length -
      theory.length +
      item.validation.length -
      validation.length;
    if (
      theory.length === item.theory.length &&
      validation.length === item.validation.length
    ) {
      return item;
    }
    return { ...item, theory, validation };
  });
  return { interfaces: capped, surplus };
}

/**
 * Build a cached project-file reader that only reads paths present in the
 * project tree and keeps at most `FILE_READ_CONCURRENCY` reads in flight.
 * `read_project_file` is a synchronous command on the desktop main thread, so
 * a missing reference must not become an IPC call, and a reference-heavy
 * module must not queue thousands of reads at once.
 */
function createProjectReader(
  entries: ProjectEntry[],
  readFile: (path: string) => Promise<string>,
): ProjectFileReader {
  const treeFiles = new Set(
    entries.filter((entry) => entry.kind === "file").map((entry) => entry.path),
  );
  const cache = new Map<string, Promise<FileReadResult>>();
  let active = 0;
  const waiting: Array<() => void> = [];

  function acquire(): Promise<void> {
    if (active < FILE_READ_CONCURRENCY) {
      active += 1;
      return Promise.resolve();
    }
    return new Promise((resolve) => waiting.push(resolve));
  }

  function release() {
    const next = waiting.shift();
    if (next) {
      // Hand the slot to the next waiter instead of releasing it.
      next();
      return;
    }
    active -= 1;
  }

  function read(path: string): Promise<FileReadResult> {
    const cached = cache.get(path);
    if (cached) {
      return cached;
    }
    let pending: Promise<FileReadResult>;
    if (!treeFiles.has(path)) {
      // The project tree is also the module source. A reference the tree does
      // not list is reported missing without an IPC call; a path beyond the
      // tree's entry cap is reported the same way rather than read blindly.
      pending = Promise.resolve({
        ok: false,
        text: "",
        error: `文件不存在: ${path}`,
      });
    } else {
      pending = acquire()
        .then(() => readFile(path))
        .then(
          (text): FileReadResult => ({ ok: true, text, error: null }),
          (cause): FileReadResult => ({
            ok: false,
            text: "",
            error: errorMessage(cause),
          }),
        )
        .finally(release);
    }
    cache.set(path, pending);
    return pending;
  }

  return {
    exists: (path) => treeFiles.has(path),
    read,
  };
}

function countsOf(
  modules: AlgorithmModule[],
  unregisteredTotal: number,
): AlgorithmCounts {
  return {
    modules: modules.length,
    linked: modules.filter((module) => module.status === "linked").length,
    partial: modules.filter((module) => module.status === "partial").length,
    pending: modules.filter((module) => module.status === "pending").length,
    unreadable: modules.filter((module) => module.status === "unreadable").length,
    unregistered: unregisteredTotal,
  };
}

export async function buildAlgorithmIndex(
  source: AlgorithmIndexSource,
  options: AlgorithmIndexOptions = {},
): Promise<AlgorithmIndex> {
  const limit = options.maxFiles ?? DEFAULT_FILE_LIMIT;
  const codeFiles = source.entries
    .filter(
      (entry) =>
        entry.kind === "file" &&
        isCodePath(entry.path, options.codeRoots) &&
        isTextPath(entry.path) &&
        !isTestPath(entry.path),
    )
    .sort((left, right) => {
      const difference = depth(left.path) - depth(right.path);
      return difference !== 0 ? difference : left.path.localeCompare(right.path);
    });
  const moduleFiles = codeFiles.filter(
    (entry) => isPython(entry.path) && !entry.path.endsWith("/__init__.py"),
  );
  const indexed = moduleFiles.slice(0, limit);
  const unregisteredFiles = codeFiles.filter(
    (entry) =>
      !isPython(entry.path) || entry.path.endsWith("/__init__.py"),
  );
  const unregistered = unregisteredFiles.map((entry) => ({
    path: entry.path,
    reason: entry.path.endsWith("/__init__.py")
      ? "包初始化文件，未登记为算法模块"
      : "非 Python 实现文件，尚未登记为算法模块",
    size: entry.size,
  }));

  const reader = createProjectReader(source.entries, source.readFile);
  let surplusReferences = 0;

  const modules: AlgorithmModule[] = [];
  for (const entry of indexed) {
    const result = await reader.read(entry.path);
    if (!result.ok) {
      modules.push({
        id: entry.path,
        name: entry.path.split("/").pop()?.replace(/\.py$/i, "") ?? entry.path,
        path: entry.path,
        doc: "",
        summary: "",
        interfaces: [],
        theory: [],
        validation: [],
        theoryTitle: null,
        status: "unreadable",
        missing: [],
        size: entry.size,
        lineCount: 0,
        error: result.error,
      });
      continue;
    }
    const parsed = parsePythonModule(result.text);
    const capped = capModuleReferences(parsed.interfaces);
    surplusReferences += capped.surplus;
    const interfaces = await Promise.all(
      capped.interfaces.map((parsedInterface) =>
        buildInterface(parsedInterface, reader),
      ),
    );
    const theory = dedupeTheory(interfaces.flatMap((item) => item.theory));
    const validation = dedupeValidation(
      interfaces.flatMap((item) => item.validation),
    );
    const { status, missing } = moduleStatus(theory, validation);
    const summary =
      parsed.summary ||
      interfaces.find((item) => item.isPublic && item.summary)?.summary ||
      interfaces.find((item) => item.summary)?.summary ||
      "";
    const theoryTitle =
      theory.find((item) => item.state === "resolved" && item.title)?.title ??
      null;
    modules.push({
      id: entry.path,
      name: entry.path.split("/").pop()?.replace(/\.py$/i, "") ?? entry.path,
      path: entry.path,
      doc: parsed.doc,
      summary,
      interfaces,
      theory,
      validation,
      theoryTitle,
      status,
      missing,
      size: entry.size,
      lineCount: result.text.split("\n").length,
      error: null,
    });
  }

  return {
    modules,
    unregistered: unregistered.slice(0, UNREGISTERED_PREVIEW),
    unregisteredTotal: unregistered.length,
    truncatedFiles: Math.max(moduleFiles.length - indexed.length, 0),
    counts: countsOf(modules, unregistered.length),
    notices:
      surplusReferences > 0
        ? [
            `共 ${surplusReferences} 条引用超出索引上限，已忽略（每个接口最多 ${MAX_REFERENCES_PER_SYMBOL} 条，每个模块最多 ${MAX_REFERENCES_PER_MODULE} 条）。`,
          ]
        : [],
  };
}

export type AlgorithmStatusFilter = "all" | "linked" | "attention";

export function moduleMatches(module: AlgorithmModule, query: string): boolean {
  const normalized = query.trim().toLowerCase();
  if (normalized === "") {
    return true;
  }
  const haystack = [
    module.name,
    module.path,
    module.summary,
    module.theoryTitle ?? "",
    ...module.interfaces.flatMap((item) => [item.name, item.summary]),
    ...module.theory.map((item) => item.reference),
    ...module.validation.map((item) => item.reference),
  ]
    .join("\n")
    .toLowerCase();
  return haystack.includes(normalized);
}

export function filterModules(
  modules: AlgorithmModule[],
  query: string,
  filter: AlgorithmStatusFilter,
): AlgorithmModule[] {
  return modules.filter((module) => {
    if (filter === "linked" && module.status !== "linked") {
      return false;
    }
    if (filter === "attention" && module.status === "linked") {
      return false;
    }
    return moduleMatches(module, query);
  });
}
