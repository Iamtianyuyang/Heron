import assert from "node:assert/strict";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";

function luminance(color) {
  const channels = color.match(/[\d.]+/g).slice(0, 3).map(value => Number(value) / 255);
  return channels.map(value => value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4)
    .reduce((sum, value, index) => sum + value * [0.2126, 0.7152, 0.0722][index], 0);
}

export default async function run({ page, setViewport }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  const root = process.env.HERON_DISCLOSURE_PROJECT;
  assert.ok(shots && root);
  assert.ok(path.resolve(root).startsWith(`${path.resolve("tmp/dev")}${path.sep}`));
  mkdirSync(shots, { recursive: true });
  const source = path.join(root, "code/ddpm.py");
  const shortSource = path.join(root, "code/short.py");
  writeFileSync(shortSource, "value = 1\n");
  const code = page.locator("#unified-code-pane .code-editor");
  const scrollbar = page.getByRole("scrollbar", { name: "代码水平滚动" });
  const thumb = scrollbar.locator(".code-hscroll-thumb");
  const track = scrollbar.locator(".code-hscroll-track");
  const read = () => scrollbar.evaluate(el => {
    const controls = el.getAttribute("aria-controls");
    const viewport = document.getElementById(controls);
    return {
      min: Number(el.getAttribute("aria-valuemin")), now: Number(el.getAttribute("aria-valuenow")),
      max: Number(el.getAttribute("aria-valuemax")), controls,
      matches: controls ? document.querySelectorAll(`#${CSS.escape(controls)}`).length : 0,
      viewport: viewport?.getBoundingClientRect().toJSON(),
      scrollbar: el.getBoundingClientRect().toJSON(),
      native: getComputedStyle(viewport.querySelector(".scrollbar.horizontal")).opacity,
      colors: [".code-hscroll-thumb", ".code-hscroll-track"].map(selector => getComputedStyle(el.querySelector(selector)).backgroundColor),
    };
  });
  const reopen = async () => {
    if (await page.locator(".project-switcher-path").count() && await page.locator(".project-switcher-path").textContent() !== root) {
      await page.evaluate(async target => {
        const { commands } = await import("/src/lib/bindings.ts");
        await commands.openProjectAt(target);
      }, root);
    }
    await page.reload();
    const recent = page.locator(".recent-row").first();
    await recent.or(code).first().waitFor();
    if (await recent.isVisible()) await recent.click();
    await code.waitFor();
    assert.equal(await page.locator(".project-switcher-path").textContent(), root);
  };
  const results = {};
  await setViewport(1440, 900);
  await reopen();
  await page.locator("#project-switcher-button").click();
  await page.getByRole("menuitem", { name: "刷新项目" }).click();
  await page.waitForTimeout(500);
  await page.locator("#project-switcher-button").click();
  await page.getByRole("menuitem", { name: "重置布局" }).click();
  const firstUse = page.getByRole("button", { name: "关闭分栏使用提示" });
  if (await firstUse.isVisible()) await firstUse.click();
  if (!(await page.locator(".explorer-row[data-path=\"code/ddpm.py\"]").count())) {
    await page.evaluate(() => document.querySelector(".explorer-row[data-path=\"code\"]")?.click());
  }
  await page.evaluate(() => document.querySelector(".explorer-row[data-path=\"code/ddpm.py\"]")?.click());
  await page.evaluate(async () => {
    const { monaco } = await import("/src/lib/monaco.ts");
    monaco.editor.getEditors().find(editor => editor.getDomNode()?.closest("#unified-code-pane"))?.setScrollTop(0);
  });
  await page.waitForTimeout(250);
  const wrap = page.getByRole("button", { name: "自动换行", exact: true });
  if (await wrap.getAttribute("aria-pressed") === "true") await wrap.click();
  await scrollbar.waitFor();
  for (const [width, height] of [[1440, 900], [960, 760], [960, 640]]) {
    await setViewport(width, height);
    await scrollbar.evaluate(el => el.blur());
    await page.mouse.move(width - 2, 4);
    const rest = await read();
    assert.equal(rest.matches, 1);
    assert.equal(rest.native, "0");
    assert.ok(rest.viewport && rest.viewport.bottom <= rest.scrollbar.top);
    assert.equal(rest.scrollbar.height, 12);
    assert.ok(rest.max > 0 && rest.now >= rest.min && rest.now <= rest.max);
    await page.screenshot({ path: path.join(shots, `${width}x${height}-scrollbar.png`) });
    await track.hover();
    await page.waitForTimeout(100);
    const hover = await read();
    await page.mouse.move(width - 2, 4);
    await scrollbar.focus();
    await page.waitForTimeout(100);
    const focus = await read();
    for (const { colors } of [rest, hover, focus]) {
      const levels = colors.map(luminance).sort((a, b) => b - a);
      assert.ok((levels[0] + 0.05) / (levels[1] + 0.05) >= 3, colors.join(" / "));
    }
    await page.keyboard.press("End");
    const end = await read();
    assert.equal(end.now, end.max);
    await page.keyboard.press("ArrowLeft");
    assert.ok((await read()).now < end.max);
    await page.keyboard.press("Home");
    assert.equal((await read()).now, 0);
    await page.keyboard.press("ArrowRight");
    assert.ok((await read()).now > 0);
    await page.keyboard.press("Home");
    const bounds = await track.boundingBox();
    await track.click({ position: { x: bounds.width - 1, y: bounds.height / 2 } });
    assert.equal((await read()).now, end.max);
    const grip = await thumb.boundingBox();
    await page.mouse.move(grip.x + grip.width / 2, grip.y + grip.height / 2);
    await page.mouse.down();
    await page.mouse.move(bounds.x + 1, grip.y + grip.height / 2, { steps: 12 });
    await page.mouse.up();
    const dragged = await read();
    assert.equal(dragged.now, 0);
    assert.deepEqual(dragged.viewport, rest.viewport);
    results[`${width}x${height}`] = { rest, hover, focus, end, dragged };
  }
  const original = readFileSync(source);
  try {
    await scrollbar.focus();
    await page.keyboard.press("End");
    writeFileSync(source, "value = 1\n");
    await reopen();
    await code.locator(".view-lines").filter({ hasText: "value" }).waitFor();
    await scrollbar.waitFor({ state: "detached" });
  } finally {
    writeFileSync(source, original);
  }
  await reopen();
  await scrollbar.waitFor();
  const restored = await read();
  assert.ok(restored.now >= restored.min && restored.now <= restored.max);
  await page.emulateMedia({ forcedColors: "active" });
  const forcedColor = () => scrollbar.evaluate(el => ({
    thumb: getComputedStyle(el.querySelector(".code-hscroll-thumb")).backgroundColor,
    track: getComputedStyle(el.querySelector(".code-hscroll-track")).backgroundColor,
    outline: getComputedStyle(el).outlineColor,
  }));
  await page.mouse.move(1, 1);
  await scrollbar.evaluate(el => el.blur());
  const forcedRest = await forcedColor();
  await track.hover();
  await page.waitForTimeout(100);
  const forcedHover = await forcedColor();
  await page.mouse.move(1, 1);
  await scrollbar.focus();
  await page.waitForTimeout(100);
  const forcedFocus = await forcedColor();
  for (const state of [forcedRest, forcedHover, forcedFocus]) {
    assert.notEqual(state.thumb, state.track);
  }
  assert.equal(forcedHover.thumb, forcedRest.thumb);
  assert.equal(forcedFocus.thumb, forcedRest.thumb);
  assert.equal(forcedFocus.outline, forcedRest.thumb);
  results.forcedColors = { emulated: true, rest: forcedRest, hover: forcedHover, focus: forcedFocus };
  await page.emulateMedia({ forcedColors: null });
  try {
    await setViewport(1440, 900);
    await page.locator(".explorer-panel").waitFor();
    if (!(await page.locator(".explorer-row[data-path=\"code/short.py\"]").count())) {
      await page.evaluate(() => document.querySelector(".explorer-row[data-path=\"code\"]")?.click());
    }
    await page.locator(".explorer-row[data-path=\"code/short.py\"]").waitFor();
    await scrollbar.focus();
    await page.keyboard.press("End");
    const grip = await thumb.boundingBox();
    await page.mouse.move(grip.x + grip.width / 2, grip.y + grip.height / 2);
    await page.mouse.down();
    await page.mouse.move(grip.x + grip.width / 2 + 24, grip.y + grip.height / 2, { steps: 4 });
    const shortPath = path.join(root, "code/short.py");
    await page.evaluate(() => document.querySelector(".explorer-row[data-path=\"code/short.py\"]")?.click());
    await page.waitForFunction(() => document.querySelector(".code-editor .view-line")?.textContent?.includes("value"));
    await scrollbar.waitFor({ state: "detached" });
    await page.mouse.up();
    await page.waitForTimeout(150);
    await page.evaluate(() => document.querySelector(".explorer-row[data-path=\"code/ddpm.py\"]")?.click());
    await scrollbar.waitFor();
    await page.keyboard.press("End");
    const freshGrip = await thumb.boundingBox();
    const freshTrack = await track.boundingBox();
    await page.mouse.move(freshGrip.x + freshGrip.width / 2, freshGrip.y + freshGrip.height / 2);
    await page.mouse.down();
    await page.mouse.move(freshTrack.x + 1, freshGrip.y + freshGrip.height / 2, { steps: 12 });
    await page.mouse.up();
    assert.equal((await read()).now, 0, "a drag after mid-drag overflow teardown must work");
    results.midDragTeardown = { shortPath, recovered: true };
  } finally {
    rmSync(shortSource, { force: true });
  }
  results.restored = restored;
  writeFileSync(path.join(shots, "scrollbar.json"), JSON.stringify(results, null, 2));
}
