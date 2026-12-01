import assert from "node:assert/strict";

export default async function run({ page, setViewport }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const projectA = process.env.HERON_E2E_PROJECT_A;
  const projectB = process.env.HERON_E2E_PROJECT_B;
  assert.ok(projectA && projectB && projectA !== projectB, "Set two distinct isolated project roots");
  await setViewport(1440, 900);
  const recent = page.locator(".recent-row").filter({ hasText: projectA }).first();
  await recent.click();
  await page.locator(".unified-workspace").waitFor();
  const agent = page.locator(".agent-panel");
  const toggle = page.getByRole("button", { name: "显示或隐藏 Coding Agent" });
  if (await agent.count()) await toggle.click();
  await agent.waitFor({ state: "detached" });
  await page.waitForTimeout(400);
  async function switchProject(root) {
    await page.locator("#project-switcher-button").click();
    await page.locator(".project-menu-row").filter({ hasText: root }).click();
    await page.waitForFunction((path) => document.querySelector(".project-switcher-path")?.textContent === path, root);
    await page.waitForTimeout(400);
  }
  await switchProject(projectB);
  await page.locator(".unified-workspace").waitFor();
  assert.equal(await agent.count(), 1, "project B keeps its own default visible Agent");
  await switchProject(projectA);
  assert.equal(await agent.count(), 0, "project A restores its own hidden Agent");
  console.log("Project A -> B -> A preserves project-specific visibility");
}
