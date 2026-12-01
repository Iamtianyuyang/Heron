import { describe, expect, it } from "vitest";
import {
  capturePartitionScope,
  locatePartitionDraft,
  resolvePartitionScope,
  type PartitionScope,
} from "../partitionScope";
import { captureRegionAnchorsAt, visibleText } from "../theoryAnchors";

const SCOPE_NAME = "选段";

function twoChapterDocument(): HTMLElement {
  const root = document.createElement("div");
  root.className = "doc-markdown";
  root.innerHTML = [
    "<h2>第一章</h2>",
    "<p>重复的起始句。第一章独有的内容。</p>",
    "<p>第一章的结束句。</p>",
    "<h2>第二章</h2>",
    "<p>重复的起始句。第二章独有的内容。</p>",
    "<p>第二章的结束句。</p>",
  ].join("");
  return root;
}

function secondChapterScope(root: HTMLElement, path = "theory/ddpm.md"): PartitionScope {
  const text = visibleText(root);
  const from = text.indexOf("第二章");
  const anchors = captureRegionAnchorsAt(root, from, text.length);
  if (!anchors) {
    throw new Error("fixture anchors did not resolve");
  }
  return {
    path,
    from,
    to: text.length,
    start: anchors.start,
    end: anchors.end,
    scoped: true,
    truncated: false,
    snapshot: text.slice(from),
  };
}

describe("locatePartitionDraft", () => {
  it("resolves repeated start and end quotes to the second chapter", () => {
    const root = twoChapterDocument();
    const text = visibleText(root);
    const scope = secondChapterScope(root);
    const result = locatePartitionDraft(
      text,
      scope.from,
      scope.to,
      "重复的起始句。",
      "第二章的结束句。",
      SCOPE_NAME,
    );
    expect(result.reason).toBeNull();
    expect(result.location).toEqual({
      start: text.indexOf("重复的起始句。", text.indexOf("重复的起始句。") + 1),
      end: text.indexOf("第二章的结束句。") + "第二章的结束句。".length,
    });
    expect(result.location!.start).toBeGreaterThan(scope.from);
  });

  it("rejects a start quote that only exists in another chapter", () => {
    const root = twoChapterDocument();
    const text = visibleText(root);
    const scope = secondChapterScope(root);
    const result = locatePartitionDraft(
      text,
      scope.from,
      scope.to,
      "第一章独有的内容。",
      "第二章的结束句。",
      SCOPE_NAME,
    );
    expect(result.location).toBeNull();
    expect(result.reason).toBe("起始引文不在本次分区的选段内。");
  });

  it("rejects an end quote that falls outside the scope", () => {
    const root = twoChapterDocument();
    const text = visibleText(root);
    const scope = secondChapterScope(root);
    const result = locatePartitionDraft(
      text,
      scope.from,
      scope.to,
      "重复的起始句。",
      "第一章的结束句。",
      SCOPE_NAME,
    );
    expect(result.location).toBeNull();
    expect(result.reason).toBe("结束引文不在本次分区的选段内。");
  });

  it("rejects reversed start and end quotes", () => {
    const root = twoChapterDocument();
    const text = visibleText(root);
    const scope = secondChapterScope(root);
    const result = locatePartitionDraft(
      text,
      scope.from,
      scope.to,
      "第二章的结束句。",
      "重复的起始句。",
      SCOPE_NAME,
    );
    expect(result.location).toBeNull();
    expect(result.reason).toBe("起始引文位于结束引文之后。");
  });

  it("rejects a start quote that repeats inside the scope", () => {
    const text = "甲 A 乙 A 丙";
    const result = locatePartitionDraft(text, 0, text.length, "A", "丙");
    expect(result.location).toBeNull();
    expect(result.reason).toBe("起始引文在本次分区的文档内出现 2 次，无法唯一确定。");
  });

  it("rejects an end quote that repeats inside the scope", () => {
    const text = "甲 A 乙 A 丙";
    const result = locatePartitionDraft(text, 0, text.length, "甲", "A");
    expect(result.location).toBeNull();
    expect(result.reason).toBe("结束引文在本次分区的文档内出现 2 次，无法唯一确定。");
  });

  it("rejects identical start and end quotes at one place", () => {
    const text = "唯一的句子。";
    const result = locatePartitionDraft(text, 0, text.length, "唯一的句子。", "唯一的句子。");
    expect(result.location).toBeNull();
    expect(result.reason).toBe("起始引文与结束引文指向同一处，无法形成区域。");
  });

  it("resolves ordinary unique quotes", () => {
    const text = "开头。普通唯一起始句。中间内容。普通唯一结束句。结尾。";
    const result = locatePartitionDraft(
      text,
      0,
      text.length,
      "普通唯一起始句。",
      "普通唯一结束句。",
    );
    expect(result).toEqual({
      location: {
        start: text.indexOf("普通唯一起始句。"),
        end: text.indexOf("普通唯一结束句。") + "普通唯一结束句。".length,
      },
      reason: null,
    });
  });

  it("tolerates whitespace differences from the rendered text", () => {
    const text = "第一行 起始文本\n跨行结束文本 尾行";
    const result = locatePartitionDraft(
      text,
      0,
      text.length,
      "起始文本跨行",
      "结束文本",
    );
    expect(result.reason).toBeNull();
    expect(result.location).toEqual({
      start: text.indexOf("起始文本"),
      end: text.indexOf("结束文本") + "结束文本".length,
    });
  });

  it("reports a missing quote instead of falling back to the document", () => {
    const text = "无关内容。";
    const result = locatePartitionDraft(text, 0, text.length, "消失的引文", "无关内容");
    expect(result.location).toBeNull();
    expect(result.reason).toBe("起始引文无法在正文中定位。");
  });
});

describe("resolvePartitionScope", () => {
  it("captures and resolves a selection whose boundaries repeat in another chapter", () => {
    const root = document.createElement("div");
    root.className = "doc-markdown";
    const chapter =
      "<h2>同样的章节</h2><p>" +
      "重复的起始句。" +
      "正文内容".repeat(30) +
      "重复的结束句。</p>";
    root.innerHTML = chapter + chapter;
    const text = visibleText(root);
    const from = text.lastIndexOf("重复的起始句。");
    const anchors = captureRegionAnchorsAt(root, from, text.length)!;
    const scope = capturePartitionScope("theory/dup.md", root, anchors, {
      text: text.slice(from),
      scoped: true,
      truncated: false,
    });
    expect(scope.from).toBe(from);
    expect(scope.start?.ordinal).toBe(2);
    const resolved = resolvePartitionScope(root, scope, "theory/dup.md").resolved!;
    expect(resolved.from).toBe(from);
    expect(resolved.to).toBe(text.length);
  });

  it("requires review if an indistinguishable duplicate is removed", () => {
    const root = document.createElement("div");
    const selected = "unique-start-" + "x".repeat(200) + "-unique-end";
    const chapter = "same context ".repeat(20) + selected + "same context ".repeat(20);
    root.textContent = chapter + chapter;
    const from = chapter.indexOf(selected);
    const anchors = captureRegionAnchorsAt(root, from, from + selected.length)!;
    const scope = capturePartitionScope("theory/dup.md", root, anchors, {
      text: selected, scoped: true, truncated: false,
    });
    root.textContent = chapter;
    expect(resolvePartitionScope(root, scope, "theory/dup.md").resolved).toBeNull();
  });

  it("re-resolves the captured selection to the second chapter", () => {
    const root = twoChapterDocument();
    const scope = secondChapterScope(root);
    const result = resolvePartitionScope(root, scope, "theory/ddpm.md");
    expect(result.reason).toBeNull();
    expect(result.resolved).toEqual({
      text: visibleText(root),
      from: scope.from,
      to: scope.to,
      scoped: true,
    });
  });

  it("requires review when adjacent selection context changes", () => {
    const root = twoChapterDocument();
    const scope = secondChapterScope(root);
    root.querySelector("p")!.textContent = "第一章改写后的内容。";
    const result = resolvePartitionScope(root, scope, "theory/ddpm.md");
    expect(result.resolved).toBeNull();
    expect(result.reason).toBe("选段文字已变化或不再唯一，无法重新确定分区范围。");
  });

  it("refuses to adopt when the selected chapter was edited", () => {
    const root = twoChapterDocument();
    const scope = secondChapterScope(root);
    const paragraph = root.querySelectorAll("p")[3];
    paragraph.textContent = "第二章改写后的结束句。";
    const result = resolvePartitionScope(root, scope, "theory/ddpm.md");
    expect(result.resolved).toBeNull();
    expect(result.reason).toBe("选段文字已变化或不再唯一，无法重新确定分区范围。");
  });

  it("uses context to distinguish a duplicated chapter", () => {
    const root = twoChapterDocument();
    const scope = secondChapterScope(root);
    const chapter = root.innerHTML.slice(root.innerHTML.indexOf("<h2>第二章</h2>"));
    root.innerHTML += chapter;
    const result = resolvePartitionScope(root, scope, "theory/ddpm.md");
    expect(result.resolved?.from).toBe(scope.from);
    expect(result.resolved?.to).toBe(scope.to);
  });

  it("does not relocate a deleted selection into an identical earlier chapter", () => {
    const root = document.createElement("div");
    const chapter = "重复起始句。" + "正文内容".repeat(30) + "重复结束句。";
    root.textContent = `第一章 ${chapter} 第二章 ${chapter} 尾部`;
    const text = visibleText(root);
    const from = text.lastIndexOf(chapter);
    const anchors = captureRegionAnchorsAt(root, from, from + chapter.length)!;
    const scope = capturePartitionScope("theory/a.md", root, anchors, {
      text: chapter, scoped: true, truncated: false,
    });
    root.textContent = `第一章 ${chapter} 第二章 尾部`;
    expect(resolvePartitionScope(root, scope, "theory/a.md").resolved).toBeNull();
  });

  it("resolves a selected text-PDF layer across spans", () => {
    const root = document.createElement("div");
    root.className = "pdf-pages";
    root.innerHTML = '<div class="textLayer"><span>第一章 起始句。结束句。</span></div>' +
      '<div class="textLayer"><span>第二章 起始句。</span><span>中间内容。</span><span>结束句。</span></div>';
    const text = visibleText(root);
    const from = text.indexOf("第二章");
    const anchors = captureRegionAnchorsAt(root, from, text.length)!;
    const scope = capturePartitionScope("papers/a.pdf", root, anchors, {
      text: text.slice(from), scoped: true, truncated: false,
    });
    const resolved = resolvePartitionScope(root, scope, "papers/a.pdf").resolved!;
    const result = locatePartitionDraft(resolved.text, resolved.from, resolved.to, "起始句。", "结束句。");
    expect(result.location?.start).toBe(text.lastIndexOf("起始句。"));
    expect(result.location?.end).toBe(text.length);
  });

  it("refuses a scope captured for another document", () => {
    const root = twoChapterDocument();
    const scope = secondChapterScope(root);
    const result = resolvePartitionScope(root, scope, "theory/other.md");
    expect(result.resolved).toBeNull();
    expect(result.reason).toBe("文档已切换，草稿不再对应当前正文。");
  });

  it("captures a whole-document scope and keeps its effective range after appending", () => {
    const root = twoChapterDocument();
    const text = visibleText(root);
    const scope = capturePartitionScope(
      "theory/ddpm.md",
      root,
      null,
      { text, scoped: false, truncated: false },
    );
    expect(scope.start).not.toBeNull();
    expect(scope.end).not.toBeNull();
    const before = visibleText(root).length;
    root.insertAdjacentHTML("beforeend", "<p>后来追加的内容。</p>");
    const result = resolvePartitionScope(root, scope, "theory/ddpm.md");
    expect(result.reason).toBeNull();
    expect(result.resolved?.to).toBe(before);
  });
});
