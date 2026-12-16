import { describe, expect, it } from "vitest";
import { isImagePath, isTextPath } from "../files";
import { editableText } from "../projectText";
import { languageFor } from "../codeDisplay";

describe("editor text file recognition", () => {
  it("treats unknown, extensionless and dot-prefixed files as text", () => {
    for (const path of [
      "code/Dockerfile",
      "code/Makefile",
      ".gitignore",
      ".github/workflows/ci.yml",
      "code/legacy.in",
      "code/Table.def",
      "code/attention.cu",
      "code/notes.md",
      "README",
    ]) {
      expect(isTextPath(path), path).toBe(true);
    }
  });

  it("keeps common binary formats out of the text editor", () => {
    for (const path of [
      "code/image.png",
      "papers/paper.pdf",
      "data/weights.bin",
      "data/archive.zip",
      "code/model.pt",
      "build/app.exe",
    ]) {
      expect(isTextPath(path), path).toBe(false);
    }
    expect(isImagePath("code/plot.png")).toBe(true);
    expect(isImagePath("code/model.pt")).toBe(false);
  });

  it("allows editing ordinary dotfiles while protecting app and project metadata", () => {
    for (const path of [
      "code/.gitignore",
      ".gitignore",
      ".github/workflows/ci.yml",
      "code/.clang-format",
      "code/Dockerfile",
      "docs/random.xyz",
    ]) {
      expect(editableText(path), path).toBe(true);
    }
    for (const path of [
      ".git/config",
      ".heron/agent/pi/session.json",
      ".heron-ref/0123/secret.py",
      ".heron.lock",
      "project.yaml",
      "code/project.yaml",
      "theory/links.yaml",
      "experiments/runner.py",
      "code/image.png",
    ]) {
      expect(editableText(path), path).toBe(false);
    }
  });

  it("maps common languages and filenames to Monaco's built-in modes", () => {
    expect(languageFor("code/Dockerfile")).toBe("dockerfile");
    expect(languageFor("code/containerfile.prod")).toBe("dockerfile");
    expect(languageFor("code/kernel.cu")).toBe("cpp");
    expect(languageFor("src/Main.java")).toBe("java");
    expect(languageFor("src/app.mjs")).toBe("javascript");
    expect(languageFor("src/App.vue")).toBe("html");
    expect(languageFor("package.json")).toBe("json");
    expect(languageFor("config/.env")).toBe("ini");
    expect(languageFor("code/linalg.jl")).toBe("julia");
    expect(languageFor("code/Makefile")).toBe("plaintext");
    expect(languageFor("code/.gitignore")).toBe("plaintext");
  });
});
