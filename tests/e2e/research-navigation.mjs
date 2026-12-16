import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import path from "node:path";

const hash = text => `sha256:${createHash("sha256").update(text.trim()).digest("hex")}`;
const quote = text => ({ text, prefix: "", suffix: "", ordinal: 1, hash: hash(text) });
const alternate = "code/research/torch/diffusion/schedules/ddpm.py";
const secondDoc = "theory/validation.md";

// Only write new files into the disposable copy produced by seed.mjs.
function seed() {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const data = realpathSync(process.env.HERON_DATA_DIR);
  const parent = path.dirname(data);
  assert.equal(path.dirname(parent), realpathSync("tmp/dev"));
  assert.match(path.basename(parent), /^e2e-[a-zA-Z0-9_-]+$/);
  const root = realpathSync(JSON.parse(readFileSync(path.join(data, "config.json"), "utf8")).recent_projects[0].root);
  assert.equal(root, path.join(parent, "project"));
  for (const folder of ["theory", "code"]) assert.equal(realpathSync(path.join(root, folder)), path.join(root, folder));
  const put = (file, text) => writeFileSync(path.join(root, file), text, { flag: "wx" });
  const regions = [];
  const links = [];
  function region(id, file, text, label, muted = false) {
    const anchor = quote(text);
    const value = { id: `reg_${id}`, theory: { path: file, heading: [], start: anchor, end: anchor },
      kind: "objective", label, summary: text, source: "user", review: "confirmed", muted, color: regions.length % 8 };
    regions.push(value);
    return value;
  }
  function link(item, file, symbol, start, snippet, role = "implements", review = "confirmed") {
    links.push({ id: `lnk_${String(links.length).padStart(3, "0")}`, region_id: item.id, role,
      theory: { path: item.theory.path, heading: [], quote: item.theory.start },
      code: { path: file, symbol, language: "python", start, end: start, snippet, hash: hash(snippet) },
      source: "user", review, muted: false, note: "" });
  }
  const phrase = "DDPM learns to reverse a gradual noising process.";
  assert.ok(readFileSync(path.join(root, "theory/ddpm.md"), "utf8").includes(phrase));
  const forward = region("forward", "theory/ddpm.md", phrase, "前向扩散");
  const lines = readFileSync(path.join(root, "code/ddpm.py"), "utf8").split(/\r?\n/);
  link(forward, "code/ddpm.py", "train_ddpm", 174, lines[173]);
  const moved = "    return alpha * clean + sigma * noise";
  mkdirSync(path.join(root, "code/research"));
  mkdirSync(path.join(root, path.dirname(alternate)), { recursive: true });
  put(alternate, ["# Moved implementation", "", "def add_noise(clean, noise, alpha, sigma):", moved, ""].join("\n"));
  link(forward, alternate, "add_noise", 2, moved);
  const paragraphs = ["# 数值检验与边界条件"];
  const validation = (id, label, muted) => {
    const text = `检验项 ${id} 对应 ${label}。`;
    paragraphs.push(text);
    return region(id, secondDoc, text, label, muted);
  };
  const check = "assert abs(alpha ** 2 + sigma ** 2 - 1) < 1e-6";
  const tests = ["alpha, sigma = 0.6, 0.8", check];
  const checkFile = "code/research/ddpm.py";
  link(validation("variance", "方差守恒"), checkFile, "verify_variance", 2, check, "validates");
  link(validation("missing", "缺失文件"), "code/missing/ddpm.py", "removed", 1, "# removed");
  link(validation("stale", "内容失效"), checkFile, "obsolete", 1, "# obsolete");
  link(validation("hidden", "已静音", true), checkFile, "ignored", 2, check);
  for (let i = 1; i <= 60; i++) {
    const value = `assert ${i} > 0`;
    tests.push(value);
    link(validation(`case_${i}`, `参数边界 ${i}`), checkFile, `positive_${i}`, i + 2, value, "validates", i === 60 ? "draft" : "confirmed");
  }
  put(secondDoc, paragraphs.join("\n\n"));
  put(checkFile, tests.join("\n"));
  put("theory/links.yaml", JSON.stringify({ schema: 3, regions, links, evidence: [] }, null, 2));
  return root;
}

export default async function run({ page, setViewport, shot, sleep }) {
  const root = seed();
  const shots = process.env.HERON_E2E_SHOTS;
  const button = name => page.getByRole("button", { name, exact: true });
  const q = selector => page.locator(selector);
  const search = q(".pair-picker input");
  const choices = q(".pair-choice");
  const expectLine = async (file, number) => {
    await page.waitForFunction(([file, line]) => {
      const editor = document.querySelector("#unified-code-pane");
      return editor?.querySelector(".source-path-text")?.textContent.trim() === file &&
        editor.querySelector(".active-line-number")?.textContent.trim() === String(line) &&
        document.querySelector(".pair-code .region-frame-range")?.textContent.trim() === `L${line}`;
    }, [file, number], { timeout: 12000 });
  };
  const pick = async text => {
    await button("查找项目关联").click();
    await search.fill(text);
    await page.waitForFunction(() => document.querySelectorAll(".pair-choice").length === 1);
    await search.press("Enter");
  };
  await setViewport(1440, 900);
  // Pick an alternate implementation while the first lazy editor is
  // still loading. A short file fits without any editor scroll event.
  let release;
  const ready = new Promise(resolve => { release = resolve; });
  const script = /\/components\/SourceEditor\.vue(?:\?.*)?$/;
  let held = false;
  await page.route(script, async route => { held = true; await ready; await route.continue(); });
  await page.reload();
  const recent = q(".recent-row").first();
  await recent.or(q(".unified-workspace")).first().waitFor();
  if (await recent.isVisible()) await recent.click();
  assert.equal(await q(".project-switcher-path").textContent(), root);
  const hint = button("关闭分栏使用提示");
  if (await hint.isVisible()) await hint.click();
  const mark = q('.theory-region-mark[data-region-id="reg_forward"]').first();
  await mark.click();
  await search.waitFor();
  assert.equal(await choices.count(), 2);
  assert.ok((await choices.allTextContents()).some(text => text.includes(alternate)));
  await shot(path.join(shots, "choose-implementation.png"));
  await search.fill("前向 torch add_noise");
  await search.press("Enter");
  try {
    await q(".source-editor-frame .panel-loading").waitFor();
    await q(".source-path-text").filter({hasText:alternate}).waitFor();
    await sleep(360);
    assert.ok(held,"Monaco did not load before choosing the short file");
  } finally {
    release();
  }
  await expectLine(alternate, 4);
  await page.unroute(script);
  const port = q('.region-frame.is-code[data-link-id="lnk_001"] .region-frame-tab');
  try {
    await port.waitFor({ timeout: 3500 });
  } catch (error) {
    await shot(path.join(shots, "late-editor-frame.png"));
    throw error;
  }
  await q('.unified-connectors path[data-link-id="lnk_001"]').waitFor();
  const wash = await mark.evaluate(el => {
    const target = el.closest(".is-quote-target");
    return target ? getComputedStyle(target).backgroundColor : null;
  });
  assert.ok(!wash || wash === "rgba(0, 0, 0, 0)", "do not highlight the whole paragraph behind a focused sentence: " + wash);
  await shot(path.join(shots, "late-editor-ready.png"));
  await port.click();
  await mark.waitFor();
  await expectLine(alternate, 4);
  await button("查找项目关联").click();
  await search.fill("已静音");
  assert.equal(await choices.count(), 0);
  await search.fill("参数边界 验证");
  assert.equal(await choices.count(), 50);
  await button("显示更多").click();
  assert.equal(await choices.count(), 60);
  assert.ok(await search.evaluate(el => document.activeElement === el));
  assert.match(await choices.filter({ hasText: "positive_60" }).innerText(), /草稿/);
  await search.fill("方差守恒 验证");
  await search.press("Enter");
  await expectLine("code/research/ddpm.py", 2);
  await q('.theory-region-mark[data-region-id="reg_variance"]').first().waitFor();
  await q('.region-frame.is-code[data-link-id="lnk_002"] .region-frame-tab').click();
  await expectLine("code/research/ddpm.py", 2);
  assert.equal(await q(".index-card").count(), 63);
  assert.equal(await q(".index-source").count(), 2);
  assert.equal(await q(".index-source small").count(), 2);
  await shot(path.join(shots, "validation.png"));
  const list = q(".index-cards");
  assert.equal(await q(".index-scroll").evaluate(el => el.scrollHeight - el.clientHeight), 0);
  assert.ok(await list.evaluate(el => el.scrollHeight > el.clientHeight));
  await list.hover();
  await page.mouse.wheel(0, 6200);
  const last = q(".index-card").filter({hasText:"参数边界 60"});
  await last.click();
  await expectLine("code/research/ddpm.py", 62);
  assert.equal(await last.getAttribute("aria-current"), "location");
  await page.waitForFunction(() => {
    const visible = (selector, container) => {
      const row = document.querySelector(selector)?.getBoundingClientRect();
      const bounds = document.querySelector(container)?.getBoundingClientRect();
      return row && bounds && row.top >= bounds.top && row.bottom <= bounds.bottom;
    };
    return visible('.theory-region-mark[data-region-id="reg_case_60"]', '#unified-theory-pane .theory-scroll') &&
      visible('#unified-code-pane .active-line-number', '#unified-code-pane .monaco-editor');
  }, null, { timeout: 6000 });
  await q(".unified-connectors.is-dense path.is-active").first().waitFor({timeout:5000});
  // Opacity transitions and layout can finish after the selected mark appears.
  await sleep(400);
  const density = await q(".unified-connectors.is-dense path").evaluateAll(paths => ({
    current:paths.filter(p=>p.matches(".is-current,.is-active") && Number(getComputedStyle(p).opacity)>.3).length,
    unrelated:paths.filter(p=>!p.matches(".is-current,.is-active")).length,
    leaking:paths.filter(p=>!p.matches(".is-current,.is-active") && Number(getComputedStyle(p).opacity)>.01).length,
  }));
  await shot(path.join(shots, "long-list.png"));
  console.log("Visible dense-wire check",density);
  assert.ok(density.current>=1 && density.unrelated>4);
  assert.equal(density.leaking,0,"only the chosen group should be visible at high density");
  assert.equal((await q(".pair-code .region-frame-range").innerText()).trim(),"L62");
  const peer=q('.region-frame.is-theory[data-region-id="reg_case_55"] .region-frame-tab');
  const other=q('.region-frame.is-code[data-region-id="reg_case_55"]');
  const otherId=await other.getAttribute("data-link-id");
  const otherPath=q('.unified-connectors path[data-link-id="'+otherId+'"]');
  const opacity=()=>otherPath.evaluate(el=>Number(getComputedStyle(el).opacity));
  await peer.hover();
  await sleep(350);
  assert.ok(await opacity()>.25,"hovering an inactive port must preview its link");
  await shot(path.join(shots,"dense-preview.png"));
  await list.hover();
  await sleep(350);
  assert.equal(await opacity(),0,"leaving a port returns to one active link");
  assert.equal(await last.getAttribute("aria-current"),"location");
  await expectLine("code/research/ddpm.py",62);
  for (const [term, warning] of [["缺失文件", "文件不存在"], ["内容失效", "代码已变化"]]) {
    await pick(term);
    await q(".pair-warning").filter({ hasText: warning }).waitFor();
    assert.equal((await q("#unified-code-pane .source-path-text").innerText()).trim(), "code/research/ddpm.py");
    assert.equal((await q("#unified-code-pane .active-line-number").first().innerText()).trim(), "62");
  }
  await pick("前向 torch");
  await expectLine(alternate, 4);
  await setViewport(960, 640);
  const toggle = button("显示或隐藏项目导航");
  await toggle.click();
  await q(".reading-index").waitFor();
  assert.equal(await q(".index-card").count(), 1);
  assert.equal(await q("#unified-code-pane").isVisible(), true);
  assert.equal(await q("#unified-theory-pane").isVisible(), true);
  await q(".index-card").click();
  await q(".desk-library").waitFor({ state:"hidden" });
  await expectLine(alternate, 4);
  await q(".pair-theory").click();
  assert.equal(await q("#unified-theory-pane").isVisible(), true);
  await setViewport(1280, 800);
  await q(".unified-connectors path").first().waitFor();
  await button("查找项目关联").click();
  await search.fill("前向");
  await search.press("Escape");
  await q("#project-switcher-button").click();
  await page.getByRole("menuitem", { name: "关闭项目" }).click();
  await q(".start-example").click();
  await q(".pair-nav .pair-code").waitFor();
  await button("查找项目关联").click();
  assert.equal(await choices.count(), 4);
  assert.equal(await search.inputValue(), "");
  console.log("Two documents, 65 visible links, same-name implementations, moved code, invalid targets, narrow panes and project switch passed.");
}
