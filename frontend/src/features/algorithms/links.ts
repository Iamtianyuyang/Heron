import { extensionOf } from "../../lib/files";
import { headingSlugs, markdownTitle, slugify } from "./markdown";
import type { TheoryReference, ValidationReference } from "./model";
import { functionDefinitionLine } from "./python";

export interface FileReadResult {
  ok: boolean;
  text: string;
  error: string | null;
}

/**
 * A project-relative file source. `exists` answers from the project tree so a
 * PDF theory document, and a path the tree does not list, never becomes a text
 * read.
 */
export interface ProjectFileReader {
  read(path: string): Promise<FileReadResult>;
  exists(path: string): boolean;
}

export function normalizeProjectPath(value: string): string | null {
  // Docstring references use `/` separators only. A backslash is rejected
  // rather than normalized so both the plugin indexer and this view agree.
  const trimmed = value.trim();
  if (
    trimmed.includes("\\") ||
    trimmed === "" ||
    trimmed.startsWith("/") ||
    /^[A-Za-z]:/.test(trimmed) ||
    trimmed.includes("\0")
  ) {
    return null;
  }
  const segments = trimmed
    .split("/")
    .filter((segment) => segment !== "" && segment !== ".");
  if (segments.some((segment) => segment === "..")) {
    return null;
  }
  return segments.length > 0 ? segments.join("/") : null;
}

function isPdfPath(path: string): boolean {
  return extensionOf(path) === "pdf";
}

function splitOnce(
  value: string,
  separator: string,
): { before: string; after: string | null } {
  const index = value.indexOf(separator);
  if (index === -1) {
    return { before: value, after: null };
  }
  return {
    before: value.slice(0, index),
    after: value.slice(index + separator.length),
  };
}

export async function resolveTheoryReference(
  reference: string,
  reader: ProjectFileReader,
): Promise<TheoryReference> {
  const trimmed = reference.trim();
  const split = splitOnce(trimmed, "#");
  const path = normalizeProjectPath(split.before);
  const anchor =
    split.after !== null && split.after.trim() !== "" ? split.after : null;
  if (!path) {
    return {
      reference: trimmed,
      path: split.before,
      anchor,
      state: "unsafe",
      detail: "理论路径必须是项目内的相对路径",
      title: null,
    };
  }
  if (isPdfPath(path)) {
    // A PDF theory document is linked by existence only: it is never decoded
    // as text, and an anchor is not checked.
    if (!reader.exists(path)) {
      return {
        reference: trimmed,
        path,
        anchor,
        state: "missing-file",
        detail: `未找到理论文档 ${path}`,
        title: null,
      };
    }
    return {
      reference: trimmed,
      path,
      anchor,
      state: "resolved",
      detail: null,
      title: null,
    };
  }
  const result = await reader.read(path);
  if (!result.ok) {
    return {
      reference: trimmed,
      path,
      anchor,
      state: "missing-file",
      detail: result.error ?? `未找到理论文档 ${path}`,
      title: null,
    };
  }
  if (
    anchor !== null &&
    !headingSlugs(result.text).has(slugify(anchor)) &&
    !headingSlugs(result.text).has(anchor)
  ) {
    return {
      reference: trimmed,
      path,
      anchor,
      state: "missing-anchor",
      detail: `未找到标题 #${anchor}`,
      title: markdownTitle(result.text),
    };
  }
  return {
    reference: trimmed,
    path,
    anchor,
    state: "resolved",
    detail: null,
    title: markdownTitle(result.text),
  };
}

export async function resolveValidationReference(
  reference: string,
  reader: ProjectFileReader,
): Promise<ValidationReference> {
  const trimmed = reference.trim();
  const split = splitOnce(trimmed, "::");
  const path = normalizeProjectPath(split.before);
  // The function name is used verbatim, matching the indexer: a leading or
  // trailing space makes the name miss the definition instead of being
  // silently trimmed.
  const test = split.after !== null && split.after !== "" ? split.after : null;
  if (!path) {
    return {
      reference: trimmed,
      path: split.before,
      test,
      state: "unsafe",
      detail: "测试路径必须是项目内的相对路径",
      line: null,
    };
  }
  const result = await reader.read(path);
  if (!result.ok) {
    return {
      reference: trimmed,
      path,
      test,
      state: "missing-file",
      detail: result.error ?? `未找到测试文件 ${path}`,
      line: null,
    };
  }
  if (test !== null) {
    const line = functionDefinitionLine(result.text, test);
    if (line === null) {
      return {
        reference: trimmed,
        path,
        test,
        state: "missing-test",
        detail: `测试文件中未找到 ${test}()`,
        line: null,
      };
    }
    return {
      reference: trimmed,
      path,
      test,
      state: "resolved",
      detail: null,
      line,
    };
  }
  return {
    reference: trimmed,
    path,
    test,
    state: "resolved",
    detail: null,
    line: null,
  };
}
