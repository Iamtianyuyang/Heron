import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import {
  classifyLink,
  codeAssociations,
  isExternalHref,
  lineRangeLabel,
  parseLineAnchor,
  renderDocument,
  renderMarkdown,
  slugifyHeading,
} from "../src/lib/markdown.ts";

const fixtureRoot = path.join(import.meta.dirname, "fixtures/docs-project");

function read(relative) {
  return readFileSync(path.join(fixtureRoot, relative), "utf8");
}

const knownPaths = [
  "project.yaml",
  "code/demo.py",
  "theory/long-form.md",
  "theory/zh.md",
  "theory/broken-math.md",
  "theory/security.md",
  "theory/missing-links.md",
  "experiments/README.md",
  "papers/README.md",
  "research/README.md",
];
const knownSet = new Set(knownPaths);

test("heading slugs match the backend rules", () => {
  assert.equal(slugifyHeading("Spatial Discretization"), "spatial-discretization");
  assert.equal(slugifyHeading("A, B & C"), "a-b--c");
  assert.equal(slugifyHeading("训练目标"), "训练目标");
  assert.equal(slugifyHeading("  Mixed_Case-2  "), "mixed_case-2");
});

test("line anchors parse GitHub-style ranges", () => {
  assert.deepEqual(parseLineAnchor("L10"), { startLine: 10, endLine: 10 });
  assert.deepEqual(parseLineAnchor("L10-L20"), { startLine: 10, endLine: 20 });
  assert.deepEqual(parseLineAnchor("L10-20"), { startLine: 10, endLine: 20 });
  assert.deepEqual(parseLineAnchor("L10C2-L12C4"), {
    startLine: 10,
    endLine: 12,
  });
  assert.deepEqual(parseLineAnchor("L20-L10"), {
    startLine: 20,
    endLine: 20,
  });
  assert.equal(parseLineAnchor("L0"), null);
  assert.equal(parseLineAnchor("10"), null);
  assert.equal(parseLineAnchor("main"), null);
});

test("line range labels stay readable", () => {
  assert.equal(lineRangeLabel({ startLine: null, endLine: null }), null);
  assert.equal(lineRangeLabel({ startLine: 3, endLine: 3 }), "L3");
  assert.equal(lineRangeLabel({ startLine: 3, endLine: 5 }), "L3–L5");
});

test("links resolve to docs, code, project files, and missing targets", () => {
  const code = classifyLink("../code/demo.py#L3-L5", "theory/demo.md", knownSet);
  assert.equal(code.kind, "code");
  assert.equal(code.path, "code/demo.py");
  assert.equal(code.startLine, 3);
  assert.equal(code.endLine, 5);
  assert.equal(code.missing, false);

  const rootRelative = classifyLink(
    "code/demo.py#L2",
    "theory/demo.md",
    knownSet,
  );
  assert.equal(rootRelative.kind, "code");
  assert.equal(rootRelative.path, "code/demo.py");

  const absolute = classifyLink("/code/demo.py#L2", "theory/demo.md", knownSet);
  assert.equal(absolute.kind, "code");
  assert.equal(absolute.path, "code/demo.py");

  const doc = classifyLink(
    "zh.md#%E8%AE%AD%E7%BB%83%E7%9B%AE%E6%A0%87",
    "theory/long-form.md",
    knownSet,
  );
  assert.equal(doc.kind, "doc");
  assert.equal(doc.path, "theory/zh.md");
  assert.equal(doc.anchor, "训练目标");

  const project = classifyLink("project.yaml", "theory/demo.md", knownSet);
  assert.equal(project.kind, "project");
  assert.equal(project.missing, false);

  const anchor = classifyLink("#forward-process", "theory/long-form.md", knownSet);
  assert.equal(anchor.kind, "anchor");
  assert.equal(anchor.anchor, "forward-process");

  const external = classifyLink(
    "https://example.com/paper",
    "theory/long-form.md",
    knownSet,
  );
  assert.equal(external.kind, "external");

  const missingDoc = classifyLink("absent.md#x", "theory/demo.md", knownSet);
  assert.equal(missingDoc.kind, "doc");
  assert.equal(missingDoc.path, "theory/absent.md");
  assert.equal(missingDoc.missing, true);

  const missingCode = classifyLink(
    "../code/absent.py#L4-L6",
    "theory/demo.md",
    knownSet,
  );
  assert.equal(missingCode.kind, "code");
  assert.equal(missingCode.missing, true);

  const escape = classifyLink("../../outside.md", "theory/demo.md", knownSet);
  assert.equal(escape.kind, "missing");
  assert.equal(escape.path, null);
  assert.equal(escape.missing, true);

  const javascript = classifyLink(
    "javascript:alert(1)",
    "theory/demo.md",
    knownSet,
  );
  assert.equal(javascript.kind, "missing");
  assert.equal(javascript.missing, true);

  const ftp = classifyLink("ftp://example.com/data", "theory/demo.md", knownSet);
  assert.equal(ftp.kind, "missing");
  assert.equal(ftp.missing, true);
});

test("the agent and document renderers share the external-scheme rule", () => {
  assert.equal(isExternalHref("https://example.com/a"), true);
  assert.equal(isExternalHref(" mailto:dev@example.com "), true);
  assert.equal(isExternalHref("//example.com/a"), true);
  assert.equal(isExternalHref("ftp://example.com/data"), false);
  assert.equal(isExternalHref("javascript:alert(1)"), false);
  assert.equal(isExternalHref("docs/x.md"), false);
});

test("code associations deduplicate ranges and keep missing targets", () => {
  const links = [
    {
      href: "",
      kind: "code",
      path: "code/demo.py",
      anchor: null,
      startLine: 3,
      endLine: 5,
      missing: false,
    },
    {
      href: "",
      kind: "doc",
      path: "theory/zh.md",
      anchor: null,
      startLine: null,
      endLine: null,
      missing: false,
    },
    {
      href: "",
      kind: "code",
      path: "code/demo.py",
      anchor: null,
      startLine: 3,
      endLine: 5,
      missing: false,
    },
    {
      href: "",
      kind: "code",
      path: "code/absent.py",
      anchor: null,
      startLine: 10,
      endLine: 10,
      missing: true,
    },
  ];
  const associations = codeAssociations(links);
  assert.equal(associations.length, 2);
  assert.equal(associations[0].path, "code/demo.py");
  assert.equal(associations[0].count, 2);
  assert.equal(associations[1].path, "code/absent.py");
  assert.equal(associations[1].missing, true);
});

test("document rendering adds heading ids and heading anchors", () => {
  const rendered = renderDocument(
    "## Overview\n\n## Overview\n\n## Training objective",
    "theory/demo.md",
    knownSet,
  );
  assert.deepEqual(
    rendered.headings.map((heading) => heading.id),
    ["overview", "overview-1", "training-objective"],
  );
  assert.match(rendered.html, /id="overview"/);
  assert.match(rendered.html, /id="overview-1"/);
  assert.match(rendered.html, /class="doc-heading-anchor"/);
  assert.match(rendered.html, /aria-label="本节链接：Overview"/);
  assert.match(rendered.html, /<svg[^>]*aria-hidden="true"/);
  assert.doesNotMatch(rendered.html, />#<\/a>/);
});

test("document rendering keeps internal links in place and external links safe", () => {
  const internal = renderDocument(
    "[code](../code/demo.py#L3-L5)",
    "theory/demo.md",
    knownPaths,
  );
  assert.match(internal.html, /data-doc-kind="code"/);
  assert.match(internal.html, /data-doc-path="code\/demo.py"/);
  assert.match(internal.html, /data-doc-start="3"/);
  assert.match(internal.html, /data-doc-end="5"/);
  assert.ok(!internal.html.includes('target="_blank"'));

  const external = renderDocument(
    "[paper](https://example.com)",
    "theory/demo.md",
    knownPaths,
  );
  assert.match(external.html, /data-doc-kind="external"/);
  assert.match(external.html, /target="_blank"/);
  assert.match(external.html, /rel="noreferrer"/);
});

test("missing links are marked and stay non-navigable", () => {
  const rendered = renderDocument(
    "[absent](../code/absent.py#L4-L6)",
    "theory/demo.md",
    knownPaths,
  );
  assert.match(rendered.html, /data-doc-kind="code"/);
  assert.match(rendered.html, /data-doc-missing="true"/);
});

test("default markdown rendering keeps the experiments behavior", () => {
  const html = renderMarkdown("# Title\n\n[paper](https://example.com)");
  assert.match(html, /<h1>Title<\/h1>/);
  assert.ok(!html.includes('id="title"'));
  assert.match(html, /target="_blank"/);
});

test("raw HTML and dangerous links never become executable markup", () => {
  const source = read("theory/security.md");
  const rendered = renderDocument(source, "theory/security.md", knownPaths);
  assert.ok(!rendered.html.includes("<script"));
  assert.match(rendered.html, /&lt;script&gt;/);
  assert.ok(!/<img[^>]*onerror/i.test(rendered.html));
  assert.ok(!/<iframe/i.test(rendered.html));
  assert.ok(!/href="javascript:/i.test(rendered.html));
  assert.ok(!/href="data:/i.test(rendered.html));
  assert.match(rendered.html, /href="https:\/\/example.com"/);
});

test("broken formulas render an inline error without throwing", () => {
  const source = read("theory/broken-math.md");
  let rendered;
  assert.doesNotThrow(() => {
    rendered = renderDocument(source, "theory/broken-math.md", knownPaths);
  });
  assert.match(rendered.html, /katex-error/);
  assert.match(rendered.html, /notacommand/);
  assert.match(rendered.html, /a\^2 \+ b\^2 = c\^2|katex-display/);
});

test("the long English fixture exposes headings, math, and associations", () => {
  const source = read("theory/long-form.md");
  const rendered = renderDocument(source, "theory/long-form.md", knownPaths);
  const ids = rendered.headings.map((heading) => heading.id);
  assert.ok(ids.includes("forward-process"));
  assert.ok(ids.includes("noise-schedule"));
  assert.ok(ids.includes("training-objective"));
  assert.ok(ids.includes("sampling"));
  assert.ok(ids.includes("implementation-notes"));
  assert.ok(ids.includes("references"));

  assert.match(rendered.html, /class="math-block"/);
  assert.match(rendered.html, /class="math-inline"/);
  assert.match(rendered.html, /class="table-scroll"/);
  assert.match(rendered.html, /<blockquote>/);
  assert.match(rendered.html, /<pre><code/);

  const associations = codeAssociations(rendered.links);
  assert.deepEqual(
    associations.map((association) => [
      association.path,
      association.startLine,
      association.endLine,
      association.missing,
    ]),
    [
      ["code/demo.py", 6, 7, false],
      ["code/demo.py", 10, 12, false],
      ["code/absent.py", 4, 6, true],
    ],
  );

  const chinese = rendered.links.find(
    (link) => link.kind === "doc" && link.path === "theory/zh.md",
  );
  assert.equal(chinese?.anchor, "训练目标");

  const missingDoc = rendered.links.find(
    (link) => link.kind === "doc" && link.path === "theory/missing.md",
  );
  assert.equal(missingDoc?.missing, true);
});

test("the Chinese fixture keeps Chinese anchors and explicit code links", () => {
  const source = read("theory/zh.md");
  const rendered = renderDocument(source, "theory/zh.md", knownPaths);
  const ids = rendered.headings.map((heading) => heading.id);
  assert.ok(ids.includes("前向过程"));
  assert.ok(ids.includes("训练目标"));
  assert.ok(ids.includes("实现约束"));
  assert.ok(ids.includes("采样"));

  const associations = codeAssociations(rendered.links);
  assert.deepEqual(
    associations.map((association) => [
      association.path,
      association.startLine,
      association.endLine,
    ]),
    [
      ["code/demo.py", 6, 7],
      ["code/demo.py", 10, 12],
    ],
  );

  const english = rendered.links.find(
    (link) => link.kind === "doc" && link.path === "theory/long-form.md",
  );
  assert.equal(english?.anchor, "training-objective");
  assert.match(rendered.html, /class="math-block"/);
});

test("the missing-links fixture separates usable and broken associations", () => {
  const source = read("theory/missing-links.md");
  const rendered = renderDocument(
    source,
    "theory/missing-links.md",
    knownPaths,
  );
  const associations = codeAssociations(rendered.links);
  assert.deepEqual(
    associations.map((association) => [
      association.path,
      association.missing,
    ]),
    [
      ["code/demo.py", false],
      ["code/absent.py", true],
    ],
  );
  assert.match(rendered.html, /data-doc-missing="true"/);
  const escape = rendered.links.find((link) => link.href === "../../outside.md");
  assert.equal(escape?.kind, "missing");
  assert.equal(escape?.path, null);
});
