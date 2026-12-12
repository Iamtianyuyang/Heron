import { describe, expect, it } from "vitest";
import {
  normalizeProjectPath,
  resolveTheoryReference,
  resolveValidationReference,
  type ProjectFileReader,
} from "../links";
import fixture from "./fixtures/reference-contract.json";

interface ReferenceCase {
  name: string;
  reference: string;
  project_files: string[];
  contents?: Record<string, string>;
  linked: boolean;
  state: string;
  reads?: string[];
  line?: number;
}

function readerFor(testCase: ReferenceCase): {
  reader: ProjectFileReader;
  reads: string[];
} {
  const files = new Set(testCase.project_files);
  const contents = new Map(Object.entries(testCase.contents ?? {}));
  const reads: string[] = [];
  return {
    reads,
    reader: {
      exists: (path) => files.has(path),
      read: async (path) => {
        reads.push(path);
        const text = contents.get(path);
        return text === undefined
          ? { ok: false, text: "", error: `文件不存在: ${path}` }
          : { ok: true, text, error: null };
      },
    },
  };
}

describe("theory reference contract", () => {
  const cases = fixture.theory_references as ReferenceCase[];
  it("has shared cases", () => {
    expect(cases.length).toBeGreaterThan(0);
  });
  for (const testCase of cases) {
    it(testCase.name, async () => {
      const { reader, reads } = readerFor(testCase);
      const link = await resolveTheoryReference(testCase.reference, reader);
      expect(link.state).toBe(testCase.state);
      expect(link.state === "resolved").toBe(testCase.linked);
      if (testCase.reads) {
        expect(reads).toEqual(testCase.reads);
      }
      if (testCase.reference.includes(".pdf")) {
        expect(link.title).toBeNull();
        expect(reads).toEqual([]);
      }
    });
  }
});

describe("validation reference contract", () => {
  const cases = fixture.validation_references as ReferenceCase[];
  it("has shared cases", () => {
    expect(cases.length).toBeGreaterThan(0);
  });
  for (const testCase of cases) {
    it(testCase.name, async () => {
      const { reader, reads } = readerFor(testCase);
      const link = await resolveValidationReference(testCase.reference, reader);
      expect(link.state).toBe(testCase.state);
      expect(link.state === "resolved").toBe(testCase.linked);
      if (testCase.reads) {
        expect(reads).toEqual(testCase.reads);
      }
      if (testCase.line !== undefined) {
        expect(link.line).toBe(testCase.line);
      } else {
        expect(link.line).toBeNull();
      }
    });
  }
});

describe("reference path syntax", () => {
  it("rejects backslashes instead of normalizing them", () => {
    expect(normalizeProjectPath("theory\\notes.md")).toBeNull();
    expect(normalizeProjectPath("theory/notes.md")).toBe("theory/notes.md");
  });

  it("normalizes dot segments and rejects escaping or absolute paths", () => {
    expect(normalizeProjectPath("./theory//notes.md")).toBe("theory/notes.md");
    expect(normalizeProjectPath("../theory/notes.md")).toBeNull();
    expect(normalizeProjectPath("/theory/notes.md")).toBeNull();
    expect(normalizeProjectPath("C:/theory/notes.md")).toBeNull();
  });
});
