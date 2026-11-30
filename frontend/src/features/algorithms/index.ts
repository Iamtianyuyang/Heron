import { isCodePath } from "../../lib/codeRoots";
import { errorMessage } from "../../lib/errors";
import { isTextPath } from "../../lib/files";
import type { ProjectEntry } from "../../lib/types";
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
  read: ProjectFileReader,
): Promise<AlgorithmInterface> {
  const [theory, validation] = await Promise.all([
    Promise.all(
      parsed.theory.map((reference) => resolveTheoryReference(reference, read)),
    ),
    Promise.all(
      parsed.validation.map((reference) =>
        resolveValidationReference(reference, read),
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

  const cache = new Map<string, Promise<FileReadResult>>();
  const read: ProjectFileReader = (path) => {
    let pending = cache.get(path);
    if (!pending) {
      pending = source.readFile(path).then(
        (text): FileReadResult => ({ ok: true, text, error: null }),
        (cause): FileReadResult => ({
          ok: false,
          text: "",
          error: errorMessage(cause),
        }),
      );
      cache.set(path, pending);
    }
    return pending;
  };

  const modules: AlgorithmModule[] = [];
  for (const entry of indexed) {
    const result = await read(entry.path);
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
    const interfaces = await Promise.all(
      parsed.interfaces.map((parsedInterface) =>
        buildInterface(parsedInterface, read),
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
