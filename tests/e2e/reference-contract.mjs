import assert from "node:assert/strict";

// Verifies the docstring reference and heading-slug contract in the real
// window: a PDF theory reference is linked without being read as text, a
// duplicate-heading anchor from GitHub's rules resolves, a backslash path is
// rejected, and a validation alias is reported missing. The seeded
// `papers/paper.pdf` is a text file, so any code path that decoded it as
// Markdown would fail the anchor/existence assumptions.
export default async function run({ page, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  assert.ok(shots, "HERON_E2E_SHOTS is required");

  await page.locator(".recent-row").first().click();
  await page.locator(".unified-workspace").waitFor();
  await page.locator(".primary-nav-item").filter({ hasText: "算法" }).click();
  await page.locator(".module-item").first().waitFor();
  await page.locator(".module-item").filter({ hasText: "model" }).click();

  const theory = page.locator(".detail-section").filter({ hasText: "理论参考" });
  const validation = page.locator(".detail-section").filter({ hasText: "验证入口" });

  async function stateOf(section, text) {
    const item = section.locator("li").filter({ hasText: text });
    await item.waitFor();
    return (await item.locator(".reference-state").textContent())?.trim();
  }

  assert.equal(await stateOf(theory, "papers/paper.pdf"), "已解析");
  assert.equal(await stateOf(theory, "theory/notes.md#notes-1"), "已解析");
  assert.equal(await stateOf(theory, "theory\\notes.md"), "路径不安全");
  assert.equal(await stateOf(validation, "test_present"), "已解析");
  assert.equal(await stateOf(validation, "test_alias"), "测试缺失");
  await shot(`${shots}/reference-contract-algorithms.png`, 1440, 900);

  // The reader assigns the same GitHub heading ids the reference checker
  // accepted: open the linked document and read the rendered headings.
  await theory
    .locator("li")
    .filter({ hasText: "theory/notes.md#notes-1" })
    .locator("button.reference-path")
    .click();
  await page.waitForFunction(() => {
    const ids = [...document.querySelectorAll("#unified-theory-pane .doc-markdown h2")]
      .map((heading) => heading.id);
    return ids.includes("notes") && ids.includes("notes-1") && ids.includes("time-stepping");
  });
  const ids = await page.evaluate(() =>
    [...document.querySelectorAll("#unified-theory-pane .doc-markdown h2")].map(
      (heading) => heading.id,
    ),
  );
  assert.deepEqual(ids, ["notes", "notes-1", "time-stepping"]);
  await shot(`${shots}/reference-contract-headings.png`, 1440, 900);
}
