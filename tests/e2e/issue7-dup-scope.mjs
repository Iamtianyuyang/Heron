import assert from "node:assert/strict";

export default async function ({ page, shot }) {
  await page.waitForFunction(
    () => document.querySelector(".start-screen .recent-row") || document.querySelector(".workspace-dock"),
    null,
    { timeout: 30000 },
  );
  const recent = page.locator(".start-screen .recent-row").first();
  if (await recent.isVisible().catch(() => false)) {
    await recent.click();
  }
  await page.waitForSelector(".doc-markdown p", { timeout: 30000 });

  const paragraphs = page.locator(".doc-markdown p", {
    hasText: "Diffusion training adds noise to data in a fixed forward process",
  });
  await paragraphs.first().waitFor({ timeout: 15000 });
  assert.equal(await paragraphs.count(), 2, "fixture should contain two identical chapters");
  const second = paragraphs.nth(1);
  await second.click({ clickCount: 3 });
  await page.waitForTimeout(300);
  const selected = await page.evaluate(() => window.getSelection()?.toString() ?? "");
  assert.ok(selected.includes("Diffusion training adds noise"), "second chapter was not selected");

  await page.locator(".doc-tool", { hasText: "更多" }).click();
  await page.getByRole("menuitem", { name: "AI 分区" }).click();

  await page.waitForSelector(".doc-partitions", { timeout: 30000 });
  const draft = page.locator(".doc-draft").first();
  await draft.waitFor({ timeout: 15000 });
  assert.equal(await page.locator(".doc-draft").count(), 1, "expected exactly one draft");
  assert.equal(await page.locator(".doc-partition-issue").count(), 0, "draft should be locatable inside the selection");
  const panelText = await page.locator(".doc-partitions").textContent();
  assert.match(panelText, /仅当前选段|仅文档前/, "partition scope should be reported");
  assert.match(panelText, /重复段落/, "draft label missing");

  await page.locator(".doc-draft .doc-candidate-link").first().click();
  await page.waitForFunction(
    () => document.querySelectorAll(".doc-markdown [data-region-id]").length > 0,
    null,
    { timeout: 15000 },
  );

  const located = await page.evaluate(() => {
    const paragraphs = [...document.querySelectorAll(".doc-markdown p")].filter((p) =>
      p.textContent?.includes("Diffusion training adds noise to data in a fixed forward process"),
    );
    return paragraphs.map((p) => p.querySelectorAll("[data-region-id]").length);
  });
  assert.equal(located.length, 2, "fixture paragraphs disappeared");
  assert.equal(located[0], 0, "region was adopted into the first duplicate chapter");
  assert.ok(located[1] > 0, "region was not adopted into the selected second chapter");
  await shot("issue7-duplicate-1440.png", 1440, 900);
}
