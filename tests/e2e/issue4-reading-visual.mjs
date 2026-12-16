import assert from "node:assert/strict";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";

export default async function run({ page, setViewport }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  assert.ok(shots, "Set HERON_E2E_SHOTS");
  mkdirSync(shots, { recursive: true });
  const results = {};
  const resize = async (width, height) => {
    await setViewport(width, height);
    await page.waitForTimeout(420);
  };
  const nav = page.getByRole("button", { name: "显示或隐藏项目导航" });
  const agent = page.locator(".agent-panel");
  const settings = page.getByRole("button", { name: "设置", exact: true });
  const pane = page.locator("#unified-theory-pane");
  const trigger = page.locator('[aria-controls="doc-regions-panel"]').first();
  const disclosure = page.locator("#doc-regions-panel");
  const row = disclosure.locator(".doc-region");
  const read = () => page.evaluate(() => {
    const rect = (selector) => {
      const r = document.querySelector(selector)?.getBoundingClientRect();
      return r ? { left: r.left, right: r.right, top: r.top, bottom: r.bottom, width: r.width, height: r.height } : null;
    };
    const bar = document.querySelector(".code-hscroll");
    const thumb = document.querySelector(".code-hscroll-thumb");
    const editor = document.querySelector("#unified-code-pane .monaco-editor");
    const track = document.querySelector(".code-hscroll-track");
    const codeLines = [...document.querySelectorAll("#unified-code-pane .view-line")].map(line => line.getBoundingClientRect());
    const background = (element) => {
      let node = element;
      while (node) {
        const color = getComputedStyle(node).backgroundColor;
        if (color && color !== "transparent" && color !== "rgba(0, 0, 0, 0)") return color;
        node = node.parentElement;
      }
      return "rgb(255, 255, 255)";
    };
    const style = (selector) => {
      const element = document.querySelector(selector);
      if (!element) return null;
      const computed = getComputedStyle(element);
      return { font: parseFloat(computed.fontSize), color: computed.color, background: background(element),
        display: computed.display, text: element.textContent?.trim().slice(0, 40) };
    };
    const nav = document.querySelector('[aria-label="显示或隐藏项目导航"]');
    const mark = '.theory-region-mark.is-selected[data-region-id="reg_check_schedule"]';
    return {
      viewport: [innerWidth, innerHeight, devicePixelRatio],
      pane: rect("#unified-theory-pane"), code: rect("#unified-code-pane"),
      navigation: rect(".explorer-panel"), agent: rect(".agent-panel"),
      footer: rect(".doc-footer"), panel: rect("#doc-regions-panel"), reader: rect(".theory-scroll"),
      selected: rect(mark), heading: rect("#validation"), rail: rect(".unified-rail"),
      scrollBar: bar && { height: bar.getBoundingClientRect().height, role: bar.getAttribute("role"),
        valueMax: bar.getAttribute("aria-valuemax"), thumb: thumb?.getBoundingClientRect().toJSON() ?? null },
      nativeBar: (() => {
        const bar = document.querySelector(".code-editor .scrollbar.horizontal");
        return bar ? { className: bar.className, opacity: getComputedStyle(bar).opacity } : null;
      })(),
      editorBottom: editor?.getBoundingClientRect().bottom ?? null,
      trackTop: track?.getBoundingClientRect().top ?? null,
      lowestCodeLine: codeLines.length ? Math.max(...codeLines.map(line => line.bottom)) : null,
      projectPath: style(".project-switcher-name"), iconLabel: style(".icon-button-label"),
      docToolCount: style(".doc-footer-count span"), outStatus: style(".status-run"),
      lineNumbers: style("#unified-code-pane .line-numbers"),
      anchors: [...document.querySelectorAll(".doc-heading-anchor")].map(a => ({
        text: a.textContent.trim(), opacity: getComputedStyle(a).opacity, label: a.getAttribute("aria-label"),
      })),
      topbarSwitch: Boolean(document.querySelector(".work-mode-switch")),
      navAria: [nav.getAttribute("aria-pressed"), nav.getAttribute("aria-expanded")],
      paneAria: [...document.querySelectorAll(".unified-view-switch button")].map(button => ({
        pressed: button.getAttribute("aria-pressed") === "true",
        visible: document.getElementById(button.getAttribute("aria-controls")).getBoundingClientRect().width > 0,
      })),
    };
  });
  const shot = (name) => page.screenshot({ path: path.join(shots, `${name}.png`) });
  const recent = page.locator(".recent-row").first();
  await page.reload();
  await recent.or(pane).first().waitFor();
  if (await recent.isVisible()) await recent.click();
  await resize(1440, 900);
  await page.locator("#project-switcher-button").click();
  await page.getByRole("menuitem", { name: "重置布局" }).click();
  await page.waitForTimeout(550);
  const help = page.getByRole("button", { name: "关闭分栏使用提示" });
  if (await help.isVisible()) await help.click();
  const wrap = page.getByRole("button", { name: "自动换行", exact: true });
  if (await wrap.getAttribute("aria-pressed") === "true") await wrap.click();

  for (const [width, height] of [[1440, 900], [960, 760], [960, 640]]) {
    await resize(width, height);
    const name = `${width}x${height}`;
    await page.locator("#unified-code-pane .view-lines").click();
    await page.keyboard.press("Control+Home");
    await page.mouse.move(width - 1, 2);
    await page.waitForTimeout(200);
    const resting = await read();
    assert.equal(resting.topbarSwitch, false);
    assert.equal(resting.footer.height, 32);
    assert.equal(Boolean(resting.navigation?.width), width === 1440);
    assert.deepEqual(resting.navAria, Array(2).fill(String(width === 1440)));
    assert.equal(resting.scrollBar.role, "scrollbar", `${name}: horizontal overflow needs a discoverable track`);
    assert.ok(resting.scrollBar.height >= 8 && resting.scrollBar.height <= 12);
    assert.ok(Number(resting.scrollBar.valueMax) > 0);
    assert.ok(resting.scrollBar.thumb.width > 0);
    if (resting.nativeBar) {
      assert.ok(resting.nativeBar.className.includes("invisible") || resting.nativeBar.opacity === "0",
        `${name}: the native overlay bar must stay hidden`);
    }
    assert.ok(resting.trackTop >= resting.editorBottom - 0.5, `${name}: track must sit below the text view`);
    assert.ok(Math.min(resting.lowestCodeLine, resting.editorBottom) <= resting.trackTop + 0.5,
      `${name}: visible code text must stay above the track`);
    const contrast = (style) => {
      const parse = value => value.match(/[\d.]+/g).slice(0, 3).map(Number);
      const luminance = value => parse(value).map(channel => channel / 255)
        .map(channel => channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4)
        .reduce((sum, channel, index) => sum + channel * [0.2126, 0.7152, 0.0722][index], 0);
      const foreground = luminance(style.color);
      const background = luminance(style.background);
      return (Math.max(foreground, background) + 0.05) / (Math.min(foreground, background) + 0.05);
    };
    for (const [key, minimum] of [["projectPath", 4.5], ["docToolCount", 4.5], ["outStatus", 4.5], ["lineNumbers", 4.5]]) {
      assert.ok(resting[key].font >= 11, `${name}: ${key} font ${resting[key].font}`);
      assert.ok(contrast(resting[key]) >= minimum, `${name}: ${key} contrast ${contrast(resting[key])} ${JSON.stringify(resting[key])}`);
    }
    if (width <= 1100) {
      assert.ok(resting.iconLabel.font >= 12, `${name}: icon label font ${resting.iconLabel.font}`);
      assert.ok(contrast(resting.iconLabel) >= 4.5, `${name}: icon label contrast ${contrast(resting.iconLabel)}`);
    }
    assert.ok(resting.anchors.length > 0);
    assert.ok(resting.anchors.every(a => !a.text && a.opacity === "0" && a.label));
    await shot(`${name}-rest`);
    if (height !== 640) {
      const heading = pane.locator('.doc-markdown h1').first();
      await heading.hover();
      const anchor = heading.locator('.doc-heading-anchor');
      await page.waitForFunction(() => {
        const item = document.querySelector('.doc-markdown h1 .doc-heading-anchor');
        return item && getComputedStyle(item).opacity === '1';
      });
      await page.mouse.move(width - 1, 2);
      await page.keyboard.press('Tab');
      await anchor.focus();
      await page.waitForFunction(() => getComputedStyle(document.activeElement).opacity === '1' &&
        document.activeElement.classList.contains('doc-heading-anchor'));
    }

    await trigger.click();
    const opened = await read();
    assert.ok(opened.panel.left >= opened.pane.left + 8, JSON.stringify(opened.panel));
    assert.ok(opened.panel.right <= opened.pane.right - 8);
    assert.ok(opened.panel.width <= opened.pane.width - 16);
    assert.ok(opened.reader.bottom <= opened.panel.top);
    assert.ok(opened.panel.bottom <= opened.pane.bottom);
    assert.equal(opened.footer.height, 32);
    const rows = await row.evaluateAll(buttons => buttons.map(button => {
      const label = button.querySelector(".doc-region-label");
      const status = button.querySelector(".doc-region-count, .doc-region-unbound");
      return { height: button.getBoundingClientRect().height, font: parseFloat(getComputedStyle(button).fontSize),
        statusFont: parseFloat(getComputedStyle(status).fontSize), statusWrap: getComputedStyle(status).whiteSpace,
        ellipsis: getComputedStyle(label).textOverflow, labelWrap: getComputedStyle(label).whiteSpace,
        clipped: label.scrollWidth > label.clientWidth, title: button.title };
    }));
    assert.equal(rows.length, 10);
    assert.ok(rows.every(item => item.height >= 28 && item.font >= 12 && item.statusFont >= 11 &&
      item.statusWrap === "nowrap" && item.ellipsis === "ellipsis" && item.labelWrap === "nowrap" && item.title));
    assert.ok(rows.some(item => item.clipped), "fixture needs at least one clipped label");
    await shot(`${name}-regions`);
    await page.keyboard.press("Tab");
    assert.ok(await disclosure.evaluate(el => el.contains(document.activeElement)));
    await row.first().focus();
    await page.keyboard.press("End");
    assert.ok(await row.last().evaluate(el => el === document.activeElement));
    await page.keyboard.press("Escape");
    await disclosure.waitFor({ state: "detached" });
    assert.ok(await trigger.evaluate(el => el === document.activeElement));
    await trigger.click();
    await row.filter({ hasText: "check schedule monotonic" }).first().click();
    await disclosure.waitFor({ state: "detached" });
    await page.waitForFunction(() => {
      const mark = document.querySelector('.theory-region-mark.is-selected[data-region-id="reg_check_schedule"]');
      const reader = document.querySelector('.theory-scroll').getBoundingClientRect();
      const bounds = mark?.getBoundingClientRect();
      return bounds && bounds.top >= reader.top && bounds.bottom <= reader.bottom;
    });
    const selected = await read();
    assert.equal(selected.footer.height, 32);
    assert.ok(await trigger.evaluate(el => el === document.activeElement));
    assert.ok(selected.selected && selected.selected.top >= selected.reader.top && selected.selected.bottom <= selected.reader.bottom,
      JSON.stringify({ target: selected.selected, reader: selected.reader }));
    assert.ok(selected.heading && selected.heading.top >= selected.reader.top && selected.heading.bottom <= selected.reader.bottom);
    assert.match(await page.locator(".doc-footer-context").innerText(), /check schedule monotonic/);
    await shot(`${name}-selected`);
    await trigger.click();
    await pane.locator(".theory-scroll").click({ position: { x: 12, y: 8 } });
    await disclosure.waitFor({ state: "detached" });
    results[name] = { resting, opened, rows, selected };
  }

  await page.emulateMedia({ colorScheme: "dark" });
  await trigger.click();
  const palette = await row.first().evaluate(button => ({
    foreground: getComputedStyle(button.querySelector('.doc-region-kind')).color,
    background: getComputedStyle(button).backgroundColor,
    scheme: getComputedStyle(document.documentElement).colorScheme,
  }));
  const luminance = color => {
    const rgb = color.match(/[\d.]+/g).slice(0, 3).map(channel => Number(channel) / 255);
    return rgb.map(channel => channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4)
      .reduce((value, channel, index) => value + channel * [0.2126, 0.7152, 0.0722][index], 0);
  };
  const ratio = (luminance(palette.background) + 0.05) / (luminance(palette.foreground) + 0.05);
  assert.ok(ratio >= 4.5, `Region labels should support 4.5:1 contrast under the OS dark preference, measured ${ratio}`);
  await shot("960x640-os-dark-preference");
  await page.keyboard.press("Escape");
  await page.emulateMedia({ colorScheme: null });
  results.darkPreference = { ...palette, ratio };

  await resize(1440, 900);
  if ((await nav.getAttribute("aria-pressed")) !== "true") await nav.click();
  const toggleAgent = page.getByRole("button", { name: "显示或隐藏 Coding Agent" });
  const readNav = async (width) => {
    const state = await read();
    assert.equal(state.navigation?.width || 0, width);
    assert.equal(state.agent.width, 320);
    assert.deepEqual(state.navAria, Array(2).fill(String(Boolean(width))));
    return state;
  };
  await toggleAgent.click();
  await agent.waitFor();
  await page.waitForTimeout(420);
  const defaultNav = await readNav(220);
  await nav.click();
  assert.deepEqual((await read()).navAria, ["false", "false"]);
  await nav.click();
  await page.waitForTimeout(420);
  await readNav(220);
  await page.getByRole("button", { name: "隐藏 Agent 面板" }).click();
  await agent.waitFor({ state: "detached" });
  const sash = await page.locator(".dv-sash:not(.dv-disabled)").first().boundingBox();
  const navigationWidth = (await read()).navigation.width;
  await page.mouse.move(sash.x + sash.width / 2, sash.y + 180);
  await page.mouse.down();
  await page.mouse.move(sash.x + sash.width / 2 + 232 - navigationWidth, sash.y + 180, { steps: 6 });
  await page.mouse.up();
  await page.waitForTimeout(420);
  assert.equal((await read()).navigation.width, 232);
  await toggleAgent.click();
  await agent.waitFor();
  await page.waitForTimeout(420);
  const yielded = await readNav(0);
  await nav.click();
  await page.waitForTimeout(420);
  const reopened = await readNav(232);
  assert.equal(reopened.paneAria.length, 2);
  assert.ok(reopened.paneAria.every(({ pressed, visible }) => pressed === visible));
  results.navigationWidths = { defaultNav, yielded, reopened };
  await page.getByRole("button", { name: "隐藏 Agent 面板" }).click();
  await agent.waitFor({ state: "detached" });
  await toggleAgent.click();
  await agent.waitFor();
  await resize(1280, 800);
  await page.waitForFunction(() => document.querySelector('[aria-label="显示或隐藏项目导航"]').getAttribute("aria-pressed") === "false");
  await nav.click();
  await page.waitForTimeout(420);
  const pinned = await read();
  assert.ok(pinned.navigation.width > 0 && pinned.agent.width > 0);
  assert.equal(pinned.paneAria.length, 2);
  assert.ok(pinned.paneAria.every(({ pressed, visible }) => pressed === visible));
  await settings.click();
  await page.getByRole("dialog", { name: "Coding Agent 设置" }).waitFor();
  await page.keyboard.press("Escape");
  await page.getByRole("dialog", { name: "Coding Agent 设置" }).waitFor({ state: "detached" });
  assert.deepEqual((await read()).navigation, pinned.navigation);
  await resize(960, 760);
  const narrow = await read();
  assert.equal(narrow.agent, null);
  assert.deepEqual(narrow.navAria, ["false", "false"]);
  assert.equal(narrow.pane.left, 0);
  await resize(1440, 900);
  const wide = await read();
  await resize(1600, 900);
  const wider = await read();
  assert.ok(wider.navigation.width > 0 && wider.agent.width > 0);
  await page.reload();
  await pane.waitFor();
  await page.waitForTimeout(450);
  const reloaded = await read();
  assert.deepEqual(reloaded.navigation, wider.navigation);
  assert.deepEqual(reloaded.agent, wider.agent);
  await resize(960, 760);
  await nav.click();
  await page.waitForTimeout(420);
  const narrowReopened = await read();
  assert.ok(narrowReopened.navigation.width > 0);
  assert.deepEqual(narrowReopened.navAria, ["true", "true"]);
  assert.ok(narrowReopened.paneAria.every(({ pressed, visible }) => pressed === visible));
  await nav.click();
  results.crossing = { pinned, narrow, narrowReopened, wide, wider, reloaded };
  writeFileSync(path.join(shots, "reading-visual.json"), JSON.stringify(results, null, 2));
  console.log("READING_VISUAL_OK 1440x900, 960x760, 960x640 and pinned navigation breakpoint sequence");
}
