import assert from "node:assert/strict";

export default async function run({ page, setViewport }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const workspace = page.locator(".unified-workspace");
  const recent = page.locator(".start-screen .recent-row").first();
  await recent.or(workspace).waitFor({ timeout: 30000 });
  if (await recent.isVisible()) await recent.click();
  await workspace.waitFor();
  const agent = page.locator(".agent-panel");
  const nav = page.locator(".explorer-panel");
  const toggleAgent = page.getByRole("button", { name: "显示或隐藏 Coding Agent" });
  const toggleNav = page.getByRole("button", { name: "显示或隐藏项目导航" });
  async function reset(width) {
    await setViewport(width, 900);
    await page.locator("#project-switcher-button").click();
    await page.getByRole("menuitem", { name: "重置布局" }).click();
    await page.waitForTimeout(500);
  }
  const test = process.env.HERON_RESPONSIVE_CASE ?? "all";
  if (test === "settings" || test === "all") {
    await reset(1440);
    await setViewport(960, 900);
    await agent.waitFor({ state: "detached" });
    await page.getByRole("button", { name: "设置", exact: true }).click();
    const closeSettings = page.getByRole("button", { name: "关闭 Agent 设置" });
    await closeSettings.waitFor();
    assert.equal(await agent.count(), 0, "settings preserves the auto-hidden Agent");
    await closeSettings.click();
    await closeSettings.waitFor({ state: "detached" });
    await toggleAgent.click();
    await page.getByRole("button", { name: "隐藏 Agent 面板" }).click();
    await agent.waitFor({ state: "detached" });
    await setViewport(1440, 900);
    await page.waitForTimeout(500);
    assert.equal(await agent.count(), 0, "explicit Agent hide must remain hidden after widening");
    console.log("settings -> hide -> widen: Agent remains hidden");
  }
  if (test === "within" || test === "all") {
    await reset(1440);
    await setViewport(960, 900);
    await agent.waitFor({ state: "detached" });
    await toggleAgent.click();
    await agent.waitFor();
    await setViewport(961, 900);
    await page.waitForTimeout(500);
    assert.equal(await agent.count(), 1, "manually opened Agent remains open within narrow breakpoint");
    await page.waitForTimeout(400);
    await page.reload();
    await workspace.waitFor();
    assert.equal(await agent.count(), 1, "manually opened Agent survives narrow reload");
    console.log("manual Agent reopen persists within breakpoint and after reload");
  }
  if (test === "nav" || test === "all") {
    await reset(1440);
    await setViewport(1100, 900);
    await nav.waitFor({ state: "detached" });
    await toggleNav.click();
    await nav.waitFor();
    await setViewport(1101, 900);
    await page.waitForTimeout(500);
    assert.equal(await nav.count(), 1, "manually opened navigation remains open within narrow breakpoint");
    await page.waitForTimeout(400);
    await page.reload();
    await workspace.waitFor();
    assert.equal(await nav.count(), 1, "manually opened navigation survives narrow reload");
    console.log("manual navigation reopen persists within breakpoint and after reload");
  }
  if (test === "crossings" || test === "all") {
    await reset(1440);
    await toggleAgent.click();
    await agent.waitFor();
    await setViewport(1100, 900);
    await nav.waitFor({ state: "detached" });
    assert.equal(await agent.count(), 1);
    await setViewport(999, 900);
    await agent.waitFor({ state: "detached" });
    await setViewport(1001, 900);
    await agent.waitFor();
    assert.equal(await nav.count(), 0);
    await setViewport(1201, 900);
    await nav.waitFor();
    assert.equal(await agent.count(), 1);
    console.log("1000 and 1200 thresholds act independently");

    await reset(1440);
    await toggleAgent.click();
    await agent.waitFor();
    await toggleAgent.click();
    await agent.waitFor({ state: "detached" });
    await setViewport(1100, 900);
    await nav.waitFor({ state: "detached" });
    await setViewport(999, 900);
    await setViewport(1001, 900);
    await setViewport(1201, 900);
    await nav.waitFor();
    assert.equal(await agent.count(), 0, "explicitly hidden Agent must not return while navigation auto-restores");
    console.log("mixed explicit and automatic visibility is preserved");
  }
  if (test === "metadata" || test === "all") {
    for (const broken of ["null", "{invalid"]) {
      await reset(1440);
      await toggleAgent.click();
      await agent.waitFor();
      await toggleAgent.click();
      await agent.waitFor({ state: "detached" });
      await page.waitForTimeout(500);
      await page.evaluate((value) => {
        const root = document.querySelector(".project-switcher-path")?.textContent;
        const key = `heron.workspace.layout.v5:project:${encodeURIComponent(root)}:responsive`;
        if (!key) throw new Error("responsive metadata key missing");
        localStorage.setItem(key, value);
      }, broken);
      await page.reload();
      await workspace.waitFor();
      await page.waitForTimeout(500);
      assert.equal(await agent.count(), 0, `valid hidden layout survives metadata ${broken}`);
    }
    console.log("invalid metadata preserves valid dock layout");
  }
  if (test === "all") {
    await reset(960);
    await agent.waitFor({ state: "detached" });
    await nav.waitFor({ state: "detached" });
    await setViewport(1440, 900);
    await nav.waitFor();
    assert.equal(await agent.count(), 0, "reset while narrow preserves the Agent-closed default after widening");
    assert.equal((await page.locator(".unified-rail").boundingBox())?.width, 24);

    await reset(960);
    await agent.waitFor({ state: "detached" });
    await nav.waitFor({ state: "detached" });
    await toggleAgent.click();
    await agent.waitFor();
    await setViewport(1440, 900);
    await agent.waitFor();
    const center = await page.locator(".unified-panes").boundingBox();
    await page.waitForTimeout(500);
    if (center.width >= 896) {
      assert.equal(await nav.isVisible(), true, "navigation stays visible when the split fits");
      assert.equal((await page.locator(".unified-rail").boundingBox())?.width, 24);
      assert.equal(await page.locator(".unified-view-switch").count(), 0);
    } else {
      assert.equal(await nav.isVisible(), false, "navigation yields when its width exceeds the split budget");
      assert.ok(await page.locator(".unified-view-switch").isVisible());
    }
    await setViewport(1600, 900);
    await nav.waitFor();
    assert.equal(await agent.isVisible(), true, "explicit Agent stays open when navigation restores");
    console.log("explicit Agent stays open and navigation restores when the split fits");
  }
}
