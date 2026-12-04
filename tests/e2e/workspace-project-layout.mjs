import assert from "node:assert/strict";

export default async function run({ page, setViewport }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const projectA = process.env.HERON_E2E_PROJECT_A;
  const projectB = process.env.HERON_E2E_PROJECT_B;
  assert.ok(projectA && projectB && projectA !== projectB, "Set two distinct isolated project roots");
  await setViewport(1440, 900);
  if (await page.locator(".unified-workspace").isVisible()) {
    await page.keyboard.press("Escape");
    await page.locator("#project-switcher-button").click();
    await page.locator("#project-menu").waitFor();
    await page.getByRole("menuitem", { name: "关闭项目" }).click();
    await page.locator(".start-screen").waitFor();
  }
  const recent = page.locator(".recent-row").filter({ has: page.getByText(projectA, { exact: true }) });
  await recent.click();
  await page.locator(".unified-workspace").waitFor();
  const agent = page.locator(".agent-panel");
  const toggle = page.getByRole("button", { name: "显示或隐藏 Coding Agent" });
  const toggleNav = page.getByRole("button", { name: "显示或隐藏项目导航" });
  const nav = page.locator(".explorer-panel");
  const savedPin = () => page.evaluate(() => {
    const root = document.querySelector(".project-switcher-path")?.textContent ?? "";
    const key = `heron.workspace.layout.v5:project:${encodeURIComponent(root)}:responsive`;
    return JSON.parse(localStorage.getItem(key) || "null")?.navigationPinned ?? null;
  });
  if (await agent.count()) await toggle.click();
  await agent.waitFor({ state: "detached" });
  await page.waitForTimeout(400);
  async function switchProject(root) {
    await page.keyboard.press("Escape");
    await page.locator("#project-switcher-button").click();
    await page.locator("#project-menu").waitFor();
    const row = page.locator(".project-menu-row").filter({ has: page.getByText(root, { exact: true }) });
    if (await row.count()) {
      await row.click();
    } else {
      await page.evaluate(async (target) => {
        const { commands } = await import("/src/lib/bindings.ts");
        await commands.openProjectAt(target);
      }, root);
      await page.locator(".unified-workspace").waitFor();
    }
    await page.waitForFunction((path) => document.querySelector(".project-switcher-path")?.textContent === path, root);
    await page.waitForTimeout(400);
  }
  async function resetLayout() {
    await page.keyboard.press("Escape");
    await page.locator("#project-switcher-button").click();
    await page.locator("#project-menu").waitFor();
    await page.getByRole("menuitem", { name: "重置布局" }).click();
    await page.waitForTimeout(450);
  }
  await resetLayout();
  if (await agent.count()) {
    await toggle.click();
    await agent.waitFor({ state: "detached" });
  }
  await switchProject(projectB);
  await resetLayout();
  assert.equal(await agent.count(), 0, "project B starts with the new default hidden Agent");
  await toggle.click();
  await agent.waitFor();
  assert.equal(await agent.count(), 1, "project B keeps its explicitly opened Agent");
  await switchProject(projectA);
  assert.equal(await agent.count(), 0, "project A restores its own hidden Agent");
  await switchProject(projectB);
  assert.equal(await agent.count(), 1, "project B restores its own opened Agent");
  console.log("Project A -> B -> A -> B preserves project-specific visibility");

  await switchProject(projectB);
  if (!(await agent.count())) {
    await toggle.click();
    await agent.waitFor();
  }
  await setViewport(1280, 800);
  await nav.waitFor({ state: "hidden" });
  await toggleNav.click();
  await nav.waitFor();
  await page.waitForTimeout(400);
  assert.equal(await savedPin(), true, "project B stores the explicit navigation pin");
  await switchProject(projectA);
  await page.locator(".unified-workspace").waitFor();
  assert.notEqual(await savedPin(), true, "project A does not inherit project B’s pin");
  assert.equal(await nav.isVisible(), true, "project A keeps its own default navigation");
  console.log("A pinned navigation in project B does not leak into project A");
}
