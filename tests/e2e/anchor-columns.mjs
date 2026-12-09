import assert from "node:assert/strict";
import { createHash } from "node:crypto";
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
// it. Otherwise the project must already contain the two regions and no links.

const regions = [
  { id: "reg_check_schedule", label: "check schedule monotonic", quote: "Tests check schedule monotonicity" },
  { id: "reg_sampling", label: "sampling loop", quote: "The final step omits the noise term." },
];

function projectRoot() {
  const explicit = process.env.HERON_ANCHOR_PROJECT;
  if (explicit) return explicit;
  const data = process.env.HERON_DATA_DIR;
  assert.ok(data, "HERON_ANCHOR_PROJECT or HERON_DATA_DIR is required");
  const config = JSON.parse(readFileSync(path.join(data, "config.json"), "utf8"));
  return config.recent_projects[0].root;
}

function quoteHash(text) {
  const normalized = text.replace(/\r\n?/g, "\n").trim().normalize("NFC");
  return `sha256:${createHash("sha256").update(normalized).digest("hex")}`;
}

function seedRegions(root) {
  const resolved = path.resolve(root);
  const relative = path.relative(path.resolve("tmp", "dev"), resolved);
  assert.ok(relative && !relative.startsWith("..") && !path.isAbsolute(relative), `refusing to seed ${resolved}`);
  mkdirSync(path.join(resolved, "theory"), { recursive: true });
  const theory = readFileSync(path.join(resolved, "theory", "ddpm.md"), "utf8");
  for (const region of regions) assert.ok(theory.includes(region.quote), `missing fixture quote: ${region.quote}`);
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
    `        hash: "${quoteHash(region.quote)}"`,
    "      end:",
    `        text: "${region.quote}"`,
    "        prefix: \"\"",
    "        suffix: \"\"",
    "        ordinal: 1",
    `        hash: "${quoteHash(region.quote)}"`,
    "    kind: other",
    `    label: "${region.label}"`,
    "    summary: \"\"",
    "    source: user",
    "    review: confirmed",
    "    muted: false",
  ].join("\n"));
  writeFileSync(path.join(resolved, "theory", "links.yaml"), `schema: 2\nregions:\n${blocks.join("\n")}\nlinks: []\n`, { encoding: "utf8", flag: "wx" });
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

async function checkAssociations(page, width, shot, filename) {
  if (!(await page.locator("#doc-links-panel").count())) {
    await page.locator('[aria-controls="doc-links-panel"]').click();
  }
  await page.locator("#doc-links-panel").waitFor();
  const chips = page.locator(".doc-association").filter({ has: page.locator(".doc-association-path", { hasText: "code/ddpm.py" }) });
  const expected = ["L21–L23", "L211–L214"];
  for (const range of expected) {
    await chips.locator(".doc-association-lines", { hasText: range }).waitFor({ timeout: 15000 });
  }
  const links = await chips.evaluateAll(nodes => nodes.map(node => ({
    range: node.querySelector(".doc-association-lines").textContent.trim(),
    title: node.title,
  })));
  assert.deepEqual(links.map(link => link.range).sort(), expected.sort(), "code anchor status");
  for (const link of links) assert.doesNotMatch(link.title, /理论文字已变化/, "theory quote status");
  const viewport = await page.evaluate(() => ({ width: innerWidth, height: innerHeight }));
  assert.equal(viewport.width, width);
  await chips.first().scrollIntoViewIfNeeded();
  await shot(filename);
  const agentWidth = await page.evaluate(() => document.querySelector(".agent-panel")?.getBoundingClientRect().width ?? 0);
  assert.equal(agentWidth > 0, width === 1440, `${width}: Agent visibility`);
  return { viewport, agentWidth, links: links.map(link => ({ ...link, codeStatus: "exact" })) };
}

/** The page state that a failed app-shell wait should report. */
async function describePage(page) {
  const state = await page.evaluate(() => ({
    url: location.href,
    readyState: document.readyState,
    startScreenRows: document.querySelectorAll(".start-screen .recent-row").length,
    workspace: document.querySelectorAll(".unified-workspace").length,
    viteOverlay: Boolean(document.querySelector("vite-error-overlay")),
    text: (document.body?.innerText ?? "").replace(/\s+/g, " ").slice(0, 240),
  })).catch(error => ({ url: page.url(), evaluateError: String(error) }));
  return JSON.stringify(state);
}

async function waitForAppShell(page, stage) {
  const recent = page.locator(".start-screen .recent-row").first();
  const workspace = page.locator(".unified-workspace");
  try {
    await recent.or(workspace).first().waitFor({ timeout: 30000 });
  } catch {
    throw new Error(`${stage}: the app never reached the start screen or workspace within 30s (${await describePage(page)})`);
  }
  return { recent, workspace };
}

/**
 * A cold Vite start re-optimizes dependencies and reloads the document on its
 * own. Wait for the shell and for the document to settle before asking for a
 * reload, so the two navigations cannot replace each other mid-flight.
 */
async function reloadApp(page) {
  await waitForAppShell(page, "before reload");
  try {
    await page.waitForFunction(
      () => document.readyState === "complete" && Date.now() - performance.timeOrigin > 1500,
      undefined,
      { timeout: 30000 },
    );
  } catch {
    throw new Error(`before reload: the document did not settle within 30s (${await describePage(page)})`);
  }
  await page.reload({ waitUntil: "load" });
}

async function openProject(page, sleep, { reload = "auto", stage = "open" } = {}) {
  const shell = await waitForAppShell(page, stage);
  // A project that is not open yet reads the registry when it opens, so the
  // first open after a cold start does not need a reload.
  if (reload === true || (reload === "auto" && !(await shell.recent.isVisible()))) {
    await reloadApp(page);
    await shell.recent.or(shell.workspace).first().waitFor({ timeout: 30000 });
    await sleep(600);
  }
  if (await shell.recent.isVisible()) await shell.recent.click();
  await shell.workspace.waitFor({ timeout: 30000 });
  await sleep(1500);
  const editor = page.locator("#unified-code-pane .monaco-editor").first();
  if (!(await editor.isVisible())) {
    await page.locator(".explorer-row", { hasText: "ddpm.py" }).first().click();
  }
  await editor.waitFor({ timeout: 15000 });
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
    const next = await activeLine(page);
    assert.ok(next > current, `the cursor stopped at line ${current}`);
    current = next;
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
  await openProject(page, ms => page.waitForTimeout(ms), { stage: "first open" });
  const agent = page.locator(".agent-panel");
  if (!(await agent.isVisible())) {
    await page.getByRole("button", { name: "显示或隐藏 Coding Agent" }).click();
  }
  await agent.waitFor();
  await page.locator("#unified-code-pane").waitFor();
  assert.match(await page.locator("#unified-code-pane").innerText(), /code\/ddpm\.py/, "the code pane is not showing code/ddpm.py");

  // The first DDPM source line is followed by a blank line. Read Monaco's
  // actual range after keyboard input, including both selected line breaks.
  await gotoLine(page, 1);
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press("Shift+ArrowDown");
  measure.blankLine = await page.evaluate(async () => {
    const { monaco } = await import("/src/lib/monaco.ts");
    const editor = monaco.editor.getEditors().find(item => item.getDomNode()?.closest("#unified-code-pane"));
    const selection = editor.getSelection();
    const model = editor.getModel();
    return {
      start: [selection.startLineNumber, selection.startColumn],
      end: [selection.endLineNumber, selection.endColumn],
      firstLine: model.getLineContent(1),
      blankLine: model.getLineContent(2),
      eol: model.getEOL(),
      text: model.getValueInRange(selection),
    };
  });
  assert.deepEqual(measure.blankLine.start, [1, 1]);
  assert.deepEqual(measure.blankLine.end, [3, 1]);
  assert.equal(measure.blankLine.blankLine, "");
  assert.equal(measure.blankLine.text, measure.blankLine.firstLine + measure.blankLine.eol.repeat(2));

  // #17: the 21:1–24:1 selection covers lines 21–23.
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
  assert.match(saved.text, /^schema: 3$/m);
  measure.yaml = { schema: 3, first, second };

  const check = (width, stage) => checkAssociations(page, width, shot, path.join(shots, `anchors-${stage}-${width}.png`));
  measure.afterLink1440 = await check(1440, "after-link");
  await setViewport(960, 760);
  measure.afterLink960 = await check(960, "after-link");
  await openProject(page, ms => page.waitForTimeout(ms), { reload: true, stage: "reload at 960" });
  measure.afterReload960 = await check(960, "reload");
  await setViewport(1440, 900);
  await openProject(page, ms => page.waitForTimeout(ms), { reload: true, stage: "reload at 1440" });
  measure.afterReload1440 = await check(1440, "reload");
  assert.equal(parseLinks(root).text, saved.text, "reload must leave the registry bytes intact");

  writeFileSync(path.join(shots, "anchor-columns.json"), JSON.stringify(measure, null, 2), "utf8");
  console.log("ANCHOR_COLUMNS_OK", JSON.stringify(measure.yaml));
}
