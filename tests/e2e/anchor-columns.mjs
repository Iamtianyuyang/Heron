import assert from "node:assert/strict";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

// Issues #17/#23 in the real desktop window: a selection that ends at the next
// line's column 1 and a selection that stops part way through its last line must
// be stored with their columns and stay `exact` immediately after the save and
// after a reload. Real mouse/keyboard input drives Monaco and the Shift+F10 menu;
// the check only reads theory/links.yaml from disk, never a backend command.
//
// The isolated project needs saved theory regions. With HERON_SEED_LINKS=1 the
// scenario writes them into the disposable project under tmp/dev before opening
// it; without that flag it only verifies the links that are already there.

const regions = [
  { id: "reg_check_schedule", label: "check schedule monotonic", quote: "Tests check schedule monotonicity" },
  { id: "reg_sampling", label: "sampling loop", quote: "At every step the sampler computes the posterior mean" },
  { id: "reg_forward", label: "forward process", quote: "The forward process is fixed" },
];

function projectRoot() {
  const explicit = process.env.HERON_ANCHOR_PROJECT;
  if (explicit) return explicit;
  const data = process.env.HERON_DATA_DIR;
  assert.ok(data, "HERON_ANCHOR_PROJECT or HERON_DATA_DIR is required");
  const config = JSON.parse(readFileSync(path.join(data, "config.json"), "utf8"));
  return config.recent_projects[0].root;
}

function quoteAnchor(text) {
  return {
    text,
    prefix: "",
    suffix: "",
    ordinal: 1,
    hash: `sha256:${"0".repeat(64)}`,
  };
}

function seedRegions(root) {
  const resolved = path.resolve(root);
  assert.ok(path.relative(path.resolve("tmp", "dev"), resolved).startsWith("..") === false, `refusing to seed ${resolved}`);
  mkdirSync(path.join(resolved, "theory"), { recursive: true });
  const blocks = regions.map(region => [
    `  - id: ${region.id}`,
    "    parent_id: null",
    "    theory:",
    "      path: theory/ddpm.md",
    "      heading: []",
    "      start:",
    `        text: "${region.quote}"`,
    "        prefix: \"\"",
    "        suffix: \"\"",
    "        ordinal: 1",
    `        hash: "${quoteAnchor(region.quote).hash}"`,
    "      end:",
    `        text: "${region.quote}"`,
    "        prefix: \"\"",
    "        suffix: \"\"",
    "        ordinal: 1",
    `        hash: "${quoteAnchor(region.quote).hash}"`,
    "    kind: other",
    `    label: "${region.label}"`,
    "    summary: \"\"",
    "    source: user",
    "    review: confirmed",
    "    muted: false",
  ].join("\n"));
  writeFileSync(path.join(resolved, "theory", "links.yaml"), `schema: 2\nregions:\n${blocks.join("\n")}\nlinks: []\n`, "utf8");
}

function parseLinks(root) {
  const file = path.join(root, "theory", "links.yaml");
  assert.ok(existsSync(file), `${file} was not written`);
  const text = readFileSync(file, "utf8");
  const blocks = (text.split(/\nlinks:\n/)[1] ?? "")
    .split(/\n(?=- id: )/)
    .filter(block => block.trimStart().startsWith("- id: "));
  const links = blocks.map(block => {
    const code = block.split(/\n  code:\n/)[1] ?? "";
    const field = (source, name) => source.match(new RegExp(`^\\s+${name}: (.*)$`, "m"))?.[1]?.trim();
    const number = name => (field(code, name) === undefined ? null : Number(field(code, name)));
    const lines = code.split(/\r?\n/);
    const snippetAt = lines.findIndex(line => /^\s+snippet:/.test(line));
    let snippet = "";
    if (snippetAt >= 0) {
      const inline = lines[snippetAt].replace(/^\s+snippet:\s*/, "");
      if (inline && !/^[|>]/.test(inline)) {
        snippet = JSON.parse(inline);
      } else {
        const indent = (lines[snippetAt].match(/^\s*/)?.[0].length ?? 0) + 2;
        const body = [];
        for (const line of lines.slice(snippetAt + 1)) {
          if (!line.trim()) { body.push(""); continue; }
          if ((line.match(/^\s*/)?.[0].length ?? 0) < indent) break;
          body.push(line.slice(indent));
        }
        snippet = body.join("\n");
      }
    }
    return {
      id: field(block, "id")?.replace(/^"|"$/g, ""),
      path: field(code, "path"),
      start: number("start"),
      end: number("end"),
      startColumn: number("start_column"),
      endColumn: number("end_column"),
      snippet,
    };
  });
  return { text, links };
}

function assertAnchor(link, expected, label, saved) {
  assert.ok(link, `${label}: no link for ${expected.path}; saved: ${JSON.stringify(saved.links.map(item => [item.start, item.end]))}`);
  const snippetLines = link.snippet.split("\n");
  assert.equal(link.path, expected.path, `${label}: code path`);
  assert.equal(link.start, expected.start, `${label}: start line`);
  assert.equal(link.end, link.start + snippetLines.length - 1, `${label}: end must equal start + snippet lines - 1`);
  assert.equal(link.end, expected.end, `${label}: end line`);
  if (expected.endColumn !== undefined) {
    assert.equal(link.startColumn, 1, `${label}: start column`);
    assert.equal(link.endColumn, expected.endColumn, `${label}: end column`);
  }
}

function associationTitles(page) {
  return page.$$eval(".doc-association", nodes => nodes.map(node => node.getAttribute("title") ?? ""));
}

async function openProject(page, sleep) {
  await page.reload();
  await sleep(1200);
  const recent = page.locator(".start-screen .recent-row").first();
  const workspace = page.locator(".unified-workspace");
  await recent.or(workspace).waitFor({ timeout: 30000 });
  if (await recent.isVisible()) await recent.click();
  await workspace.waitFor({ timeout: 30000 });
  await sleep(1500);
  const codeFile = page.locator(".explorer-row", { hasText: "ddpm.py" }).first();
  await codeFile.click();
  await sleep(800);
  await page.locator("#unified-code-pane .monaco-editor").first().click({ position: { x: 40, y: 60 } });
}

async function activeLine(page) {
  const text = await page.locator("#unified-code-pane").innerText();
  return Number(text.match(/\nL(\d+)\n/)?.[1] ?? 0);
}

/** Real keyboard navigation: Ctrl+Home, then ArrowDown in batches until the header reports the line. */
async function gotoLine(page, line) {
  await page.locator("#unified-code-pane .monaco-editor").first().click({ position: { x: 40, y: 40 } });
  await page.keyboard.press("Control+Home");
  let current = await activeLine(page);
  assert.equal(current, 1, "Ctrl+Home did not reach line 1");
  while (current < line) {
    const step = Math.min(20, line - current);
    for (let press = 0; press < step; press += 1) await page.keyboard.press("ArrowDown");
    current = await activeLine(page);
  }
  while (current > line) {
    await page.keyboard.press("ArrowUp");
    current = await activeLine(page);
  }
  assert.equal(current, line, `the cursor is on line ${current}, not ${line}`);
}

async function selectLines(page, startLine, endLine, endColumn) {
  await gotoLine(page, startLine);
  // Ctrl+Left reaches column 1; Home stops at the first non-blank column in Monaco.
  await page.keyboard.press("Control+ArrowLeft");
  await page.keyboard.press("Control+ArrowLeft");
  for (let line = startLine; line < endLine; line += 1) await page.keyboard.press("Shift+ArrowDown");
  for (let column = 1; column < endColumn; column += 1) await page.keyboard.press("Shift+ArrowRight");
}

async function linkSelection(page, sleep, regionLabel) {
  await page.keyboard.press("Shift+F10");
  const item = page.locator(".context-menu-item", { hasText: "关联理论 / 检索候选" });
  await item.waitFor({ timeout: 10000 });
  await item.click();
  const candidates = page.locator(".source-theory-candidates");
  await candidates.waitFor({ timeout: 10000 });
  const select = candidates.locator("select");
  const options = await select.locator("option").evaluateAll(nodes => nodes.map(node => ({ value: node.value, label: node.textContent?.trim() ?? "" })));
  const option = options.find(candidate => candidate.value && candidate.label.includes(regionLabel));
  assert.ok(option, `region ${regionLabel} was not offered: ${options.map(candidate => candidate.label).join(" | ")}`);
  await select.selectOption(option.value);
  await candidates.getByRole("button", { name: "关联所选区域" }).click();
  const notice = page.locator(".source-context-notice");
  await notice.waitFor({ timeout: 15000 });
  const noticeText = await notice.innerText();
  if (!/关联已保存/.test(noticeText)) {
    const panel = await page.evaluate(() => ({
      errors: [...document.querySelectorAll(".inline-error")].map(node => node.textContent),
      footer: document.querySelector("#unified-theory-pane")?.innerText?.slice(-200) ?? "",
    }));
    assert.fail(`link ${regionLabel} was not saved: ${noticeText} | ${JSON.stringify(panel)}`);
  }
  await sleep(800);
}

export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const root = projectRoot();
  if (process.env.HERON_SEED_LINKS === "1") seedRegions(root);
  const shots = process.env.HERON_E2E_SHOTS ?? path.resolve("tmp", "dev", "evidence-anchors");
  mkdirSync(shots, { recursive: true });
  const measure = {};

  await setViewport(1440, 900);
  await openProject(page, ms => page.waitForTimeout(ms));
  assert.match(await page.locator("#unified-code-pane").innerText(), /code\/ddpm\.py/, "the code pane is not showing code/ddpm.py");

  // #17: 21:1-24:1 counts the next line's first column, so the anchor ends on 23.
  await selectLines(page, 21, 24, 1);
  assert.equal(await page.locator("#unified-code-pane").innerText().then(text => /已选 4 行/.test(text)), true, "line selection was not registered");
  await linkSelection(page, ms => page.waitForTimeout(ms), regions[0].label);
  // #23: 211:1-214:20 stops part way through the last line.
  await selectLines(page, 211, 214, 20);
  assert.equal(await page.locator("#unified-code-pane").innerText().then(text => /已选 4 行/.test(text)), true, "second line selection was not registered");
  await linkSelection(page, ms => page.waitForTimeout(ms), regions[1].label);

  const saved = parseLinks(root);
  const first = saved.links.find(link => link.start === 21);
  const second = saved.links.find(link => link.start === 211);
  assertAnchor(first, { path: "code/ddpm.py", start: 21, end: 23, endColumn: 1 }, "#17", saved);
  assertAnchor(second, { path: "code/ddpm.py", start: 211, end: 214, endColumn: 20 }, "#23", saved);
  assert.equal(first.snippet.split("\n").length, 3, "#17 snippet lines");
  assert.equal(second.snippet.split("\n").length, 4, "#23 snippet lines");
  assert.ok(!first.snippet.includes("\r"), "#17 snippet keeps no CR");
  measure.yaml = { first, second };

  const titles = await associationTitles(page);
  measure.titles1440 = titles;
  assert.ok(titles.length >= 2, `the theory footer did not list the new links: ${titles.join(" | ")}`);
  assert.ok(titles.some(title => title.includes("L21–L23") && !title.includes("已移动")), `#17 link is not exact: ${titles.join(" | ")}`);
  assert.ok(titles.some(title => title.includes("L211–L214") && !title.includes("已移动")), `#23 link is not exact: ${titles.join(" | ")}`);
  await shot(path.join(shots, "anchors-after-link-1440.png"));

  // Reload the project: the stored columns must resolve to the same range.
  await openProject(page, ms => page.waitForTimeout(ms));
  const reloaded = await associationTitles(page);
  measure.titlesAfterReload1440 = reloaded;
  assert.ok(!reloaded.some(title => title.includes("已移动")), `links report 已移动 after reload: ${reloaded.join(" | ")}`);
  assert.ok(reloaded.some(title => title.includes("L21–L23")), `#17 link lost its range after reload: ${reloaded.join(" | ")}`);
  assert.ok(reloaded.some(title => title.includes("L211–L214")), `#23 link lost its range after reload: ${reloaded.join(" | ")}`);
  await shot(path.join(shots, "anchors-reload-1440.png"));

  await setViewport(960, 760);
  await page.waitForTimeout(600);
  const narrow = await associationTitles(page);
  measure.titles960 = narrow;
  assert.ok(!narrow.some(title => title.includes("已移动")), `links report 已移动 at 960: ${narrow.join(" | ")}`);
  assert.ok(narrow.some(title => title.includes("L21–L23")) && narrow.some(title => title.includes("L211–L214")), `ranges missing at 960: ${narrow.join(" | ")}`);
  await shot(path.join(shots, "anchors-reload-960.png"));

  writeFileSync(path.join(shots, "anchor-columns.json"), JSON.stringify(measure, null, 2), "utf8");
  console.log("ANCHOR_COLUMNS_OK", JSON.stringify(measure.yaml));
}
