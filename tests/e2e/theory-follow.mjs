import assert from "node:assert/strict";

export function scrollToOverlap({ skipped, target }) {
  const pane = document.querySelector("#unified-theory-pane");
  const reader = pane?.querySelector(".theory-scroll");
  if (!reader) throw new Error("Open the Markdown document in the theory workspace");

  const bounds = pane.getBoundingClientRect();
  const bandTop = bounds.top + bounds.height * 0.2;
  const bandBottom = bounds.top + bounds.height * 0.6;
  const marks = [...reader.querySelectorAll(".theory-region-mark")];
  const second = marks.find((mark) => mark.dataset.regionId === target);
  const first = second && marks.slice(0, marks.indexOf(second)).findLast((mark) => mark.dataset.regionId === skipped);
  if (!first || !second) {
    throw new Error("Expected the unlinked region to precede the linked region in the Markdown document");
  }

  const a = first.getBoundingClientRect();
  const b = second.getBoundingClientRect();
  const min = Math.max(1, reader.scrollTop + Math.max(a.top, b.top) - bandBottom);
  const max = Math.min(reader.scrollHeight - reader.clientHeight, reader.scrollTop + Math.min(a.bottom, b.bottom) - bandTop);
  if (min >= max) throw new Error("The two region starts must be close enough to scroll into the band together");
  reader.scrollTop = Math.round((min + max) / 2);
}

export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1", "Use an isolated project and application data directory");
  const [skipped, target, line] = (process.env.HERON_E2E_FOLLOW ?? "").split(",");
  assert.ok(skipped && target && line !== "L1" && /^L[1-9]\d*$/.test(line),
    "Set HERON_E2E_FOLLOW to unlinked ID,linked ID,L<number> with a target beyond line 1");
  const recent = page.locator(".start-screen .recent-row").first();
  const workspace = page.locator(".unified-workspace");
  await recent.or(workspace).waitFor({ timeout: 30000 });
  if (await recent.isVisible()) await recent.click();
  const theoryMode = page.getByRole("button", { name: "理论", exact: true });
  if ((await theoryMode.getAttribute("aria-pressed")) !== "true") await theoryMode.click();

  const source = page.getByRole("region", { name: "源代码" });
  const lineChips = source.locator(".source-chip");
  const resume = page.getByRole("button", { name: "已暂停 · 恢复跟随", exact: true });
  const code = source.locator(".monaco-editor");
  const shots = process.env.HERON_E2E_SHOTS;
  for (const width of [1440, 960]) {
    await setViewport(width, 900);
    await code.locator(".view-lines").click();
    await page.keyboard.press("Control+Home");
    await lineChips.filter({ hasText: /^L1$/ }).waitFor();
    const reader = page.locator("#unified-theory-pane .theory-scroll");
    await reader.evaluate((element) => { element.scrollTop = 0; });
    await resume.click();
    await reader.focus();
    await page.waitForFunction(({ skipped, target }) => {
      const ids = [...document.querySelectorAll(".theory-scroll .theory-region-mark")].map((mark) => mark.dataset.regionId);
      return ids.includes(skipped) && ids.includes(target);
    }, { skipped, target });
    await page.evaluate(scrollToOverlap, { skipped, target });
    await lineChips.filter({ hasText: new RegExp(`^${line}$`) }).waitFor();
    await code.locator(".line-numbers.active-line-number")
      .filter({ hasText: new RegExp(`^${line.slice(1)}$`) }).waitFor();
    assert.ok(await reader.evaluate((element) => document.activeElement === element),
      "Following the theory scroll must leave focus in the reader");
    if (shots) await shot(`${shots}/theory-follow-${width}.png`);
  }
}
