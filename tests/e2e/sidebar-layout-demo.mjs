/**
 * Opens the seeded DDPM example in a clean desktop window for a live demo.
 * Run with `run-desktop.ps1 -Scenario tests/e2e/sidebar-layout-demo.mjs -KeepApp`
 * so the window stays open after the setup finishes.
 */
export default async function sidebarLayoutDemo(h) {
  const { page, setViewport, sleep } = h;
  page.setDefaultTimeout(20000);
  await setViewport(1600, 1000);
  await page.locator(".recent-row").first().waitFor();
  await page.locator(".recent-row").first().click();
  await page.locator(".reading-desk").waitFor();
  await page.locator(".index-document").first().waitFor();
  await page.locator(".monaco-editor .view-lines").first().waitFor();
  const hint = page.getByRole("button", { name: "关闭分栏使用提示" });
  if ((await hint.count()) && (await hint.isVisible())) await hint.click();
  await sleep(700);
  console.log("DEMO_READY", JSON.stringify({
    project: await page.locator(".project-switcher-name").innerText(),
    sidebar: await page.locator(".desk-library").boundingBox(),
  }));
}
