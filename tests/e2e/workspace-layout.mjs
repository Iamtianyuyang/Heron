import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";

export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1", "Use an isolated project and data directory");
  const recent = page.locator(".start-screen .recent-row").first();
  const workspace = page.locator(".unified-workspace");
  await recent.or(workspace).waitFor({ timeout: 30000 });
  if (await recent.isVisible()) await recent.click();
  await workspace.waitFor();
  const shots = process.env.HERON_E2E_SHOTS;
  if (shots) mkdirSync(shots, { recursive: true });

  for (const width of [1440, 960]) {
    await setViewport(width, 900);
    await page.getByRole("button", { name: "工作区", exact: true }).click();
    await workspace.waitFor();
    await page.locator(".source-panel .monaco-editor").waitFor();
    const panes = await page.evaluate(() => {
      const theory = document.querySelector("#unified-theory-pane")?.getBoundingClientRect();
      const source = document.querySelector(".source-panel")?.getBoundingClientRect();
      return theory && source ? { theoryLeft: theory.left, theoryRight: theory.right, sourceLeft: source.left, sourceRight: source.right, sourceWidth: source.width } : null;
    });
    assert.ok(panes && panes.theoryLeft >= 0 && panes.sourceRight <= width + 1);
    assert.ok(panes.theoryRight <= panes.sourceLeft && panes.sourceWidth > 250);
    const divider = page.locator('.unified-panes [role="separator"]');
    await divider.focus();
    await page.keyboard.press("ArrowLeft");
    const ratio = await divider.getAttribute("aria-valuenow");
    assert.ok(ratio && Number(ratio) >= 10 && Number(ratio) <= 90);
    if (shots) await shot(`${shots}/workspace-${width}.png`);
    await divider.dblclick();

    for (const surface of ["算法", "实验"]) {
      await page.getByRole("button", { name: surface, exact: true }).click();
      if (shots) await shot(`${shots}/${surface === "算法" ? "algorithms" : "experiments"}-${width}.png`);
    }
  }

  await setViewport(1440, 900);
  await page.getByRole("button", { name: "工作区", exact: true }).click();
  const divider = page.locator('.unified-panes [role="separator"]');
  await divider.focus();
  await page.keyboard.press("ArrowLeft");
  const savedRatio = await divider.getAttribute("aria-valuenow");
  await page.reload();
  await workspace.waitFor();
  await page.waitForFunction((value) => document.querySelector('.unified-panes [role="separator"]')?.getAttribute('aria-valuenow') === value, savedRatio);
  assert.equal(await divider.getAttribute("aria-valuenow"), savedRatio);
  console.log(`Workspace layout verified at 1440 and 960; ratio ${savedRatio} restored after reload.`);
}
