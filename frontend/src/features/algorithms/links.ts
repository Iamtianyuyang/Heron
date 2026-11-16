import { headingSlugs, markdownTitle, slugify } from "./markdown";
import type { TheoryReference, ValidationReference } from "./model";

export interface FileReadResult {
  ok: boolean;
  text: string;
  error: string | null;
}

export type ProjectFileReader = (path: string) => Promise<FileReadResult>;

export function normalizeProjectPath(value: string): string | null {
  const unified = value.replace(/\\/g, "/").trim();
  if (
    unified === "" ||
    unified.startsWith("/") ||
    /^[A-Za-z]:/.test(unified) ||
    unified.includes("\0")
  ) {
    return null;
  }
  const segments = unified
    .split("/")
    .filter((segment) => segment !== "" && segment !== ".");
  if (segments.some((segment) => segment === "..")) {
    return null;
  }
  return segments.length > 0 ? segments.join("/") : null;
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
  read: ProjectFileReader,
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
  const result = await read(path);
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

function functionLine(source: string, name: string): number | null {
  const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const pattern = new RegExp(
    `^[\\t ]*(?:async[\\t ]+)?def[\\t ]+${escaped}[\\t ]*\\(`,
    "m",
  );
  const match = pattern.exec(source);
  if (!match) {
    return null;
  }
  return source.slice(0, match.index).split("\n").length;
}

export async function resolveValidationReference(
  reference: string,
  read: ProjectFileReader,
): Promise<ValidationReference> {
  const trimmed = reference.trim();
  const split = splitOnce(trimmed, "::");
  const path = normalizeProjectPath(split.before);
  const test =
    split.after !== null && split.after.trim() !== "" ? split.after.trim() : null;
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
  const result = await read(path);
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
    const line = functionLine(result.text, test);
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
