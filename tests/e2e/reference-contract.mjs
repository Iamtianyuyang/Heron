import assert from "node:assert/strict";

// Verifies the docstring reference and heading-slug contract in the real
// window at both desktop widths: a PDF theory reference is linked without
// being read as text, a duplicate-heading anchor from GitHub's rules resolves,
// a backslash path is rejected, and a validation alias is reported missing.
// The seeded `papers/paper.pdf` is a text file, so any code path that decoded
// it as Markdown would fail the anchor/existence assumptions. The heading
// document uses an inline-link label and a heading that slugifies to empty, so
// the rendered ids prove the renderer and the checker share one rule.
export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  assert.ok(shots, "HERON_E2E_SHOTS is required");

  await page.locator(".recent-row").first().click();
  await page.locator(".unified-workspace").waitFor();

  const theory = page.locator(".detail-section").filter({ hasText: "理论参考" });
  const validation = page.locator(".detail-section").filter({ hasText: "验证入口" });

  async function stateOf(section, text) {
    const item = section.locator("li").filter({ hasText: text });
    await item.waitFor();
    return (await item.locator(".reference-state").textContent())?.trim();
  }

  async function openModule() {
    await page.locator(".primary-nav-item").filter({ hasText: "算法" }).click();
    await page.locator(".module-item").first().waitFor();
    await page.locator(".module-item").filter({ hasText: "model" }).click();
  }

  async function assertStates() {
    assert.equal(await stateOf(theory, "papers/paper.pdf"), "已解析");
    assert.equal(await stateOf(theory, "theory/notes.md#linked-notes"), "已解析");
    assert.equal(await stateOf(theory, "theory/notes.md#notes-1"), "已解析");
    assert.equal(await stateOf(theory, "theory/notes.md#_private"), "已解析");
    assert.equal(await stateOf(theory, "theory\\notes.md"), "路径不安全");
    assert.equal(await stateOf(validation, "test_present"), "已解析");
    assert.equal(await stateOf(validation, "test_alias"), "测试缺失");
  }

  async function assertHeadingIds() {
    // The reader assigns the same GitHub heading ids the reference checker
    // accepted: an unmatched underscore stays literal (`_private`), the inline
    // link keeps its label (`linked-notes`), `# Notes` renders `notes`, the
    // closed `## Notes ##` renders `notes-1`, the setext heading renders
    // `time-stepping`, and the empty heading renders no id.
    await page.waitForFunction(() => {
      const ids = [...document.querySelectorAll("#unified-theory-pane .doc-markdown h2")]
        .map((heading) => heading.id);
      return (
        ids.includes("_private") &&
        ids.includes("linked-notes") &&
        ids.includes("notes") &&
        ids.includes("notes-1") &&
        ids.includes("time-stepping")
      );
    });
    const ids = await page.evaluate(() =>
      [...document.querySelectorAll("#unified-theory-pane .doc-markdown h2")].map(
        (heading) => heading.getAttribute("id"),
      ),
    );
    assert.deepEqual(ids, [
      null,
      "_private",
      "linked-notes",
      "notes",
      "notes-1",
      "time-stepping",
    ]);
  }

  async function checkWidth(width, height) {
    await setViewport(width, height);
    await openModule();
    await assertStates();
    await shot(`${shots}/reference-contract-algorithms-${width}.png`);
    await theory
      .locator("li")
      .filter({ hasText: "theory/notes.md#notes-1" })
      .locator("button.reference-path")
      .click();
    await assertHeadingIds();
    await shot(`${shots}/reference-contract-headings-${width}.png`);
  }

  await checkWidth(1440, 900);
  await checkWidth(960, 760);
}
