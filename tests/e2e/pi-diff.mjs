import assert from "node:assert/strict";

export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1", "Use an isolated project and application data directory");
  const recent = page.locator(".start-screen .recent-row").first();
  const workspace = page.locator(".workspace-dock");
  await recent.or(workspace).waitFor({ timeout: 30000 });
  if (await recent.isVisible()) {
    await recent.click();
    await workspace.waitFor({ timeout: 30000 });
  }
  const panel = page.locator(".agent-panel");
  if (!(await panel.isVisible())) {
    await page.getByRole("button", { name: "显示或隐藏 Coding Agent" }).click();
  }
  assert.match(await panel.innerText(), /Pi CLI/, "Configure Pi in the isolated app before running this check");

  const path = `code/heron-diff-${Date.now()}.txt`;
  const before = "HERON-BEFORE";
  const after = "HERON-AFTER";
  const prompt = panel.locator(".agent-prompt-textarea");
  const card = (name) => panel.locator(".agent-tool").filter({
    has: page.locator(".agent-tool-name", { hasText: new RegExp(`^${name}$`) }),
    hasText: path,
  });
  async function send(message, tool) {
    await prompt.fill(message);
    await prompt.press("Enter");
    const result = card(tool);
    await result.getByText("已写入", { exact: true }).waitFor({ timeout: 180000 });
    await panel.locator(".agent-status").filter({ hasText: "已连接" }).waitFor({ timeout: 180000 });
    return result;
  }

  const write = await send(`Use Pi's write tool to create ${path} with one line: ${before}.`, "write");
  await write.locator(".agent-tool-diff .monaco-editor").waitFor();
  assert.equal(
    await write.locator(".agent-tool-diff .monaco-diff-editor").count(),
    0,
    "new files use the plain read-only preview",
  );
  assert.equal(await write.getByRole("button", { name: "应用修改" }).count(), 0);
  await write.getByText("新增文件", { exact: true }).waitFor();
  await write.locator(".agent-tool-diff .monaco-editor").getByText(before, { exact: true }).first().waitFor();
  const preview = await write.locator(".agent-tool-diff .diff-viewer").boundingBox();
  assert.ok(preview && preview.height <= 90, `new-file preview is compact: ${preview?.height}`);
  const editor = write.locator(".agent-tool-diff .monaco-editor");
  await editor.locator(".diff-added-line").first().waitFor();
  await editor.locator(".diff-added-gutter").first().waitFor();
  const shots = process.env.HERON_E2E_SHOTS;
  if (shots) {
    for (const [width, height] of [[1440, 900], [960, 640]]) {
      await setViewport(width, height);
      if (!(await panel.isVisible())) {
        await page.getByRole("button", { name: "显示或隐藏 Coding Agent" }).click();
      }
      await write.scrollIntoViewIfNeeded();
      await shot(`${shots}/pi-newfile-${width}.png`);
    }
  }
  const edit = await send(`Use Pi's edit tool to replace ${before} with ${after} in ${path}.`, "edit");
  const diff = edit.locator(".agent-tool-diff");
  await diff.getByText(after, { exact: true }).first().waitFor();
  await diff.getByText(before, { exact: true }).first().waitFor();

  if (shots) {
    for (const [width, height] of [[1440, 900], [960, 640]]) {
      await setViewport(width, height);
      if (!(await panel.isVisible())) {
        await page.getByRole("button", { name: "显示或隐藏 Coding Agent" }).click();
      }
      await edit.scrollIntoViewIfNeeded();
      await shot(`${shots}/pi-diff-${width}.png`);
    }
  }
}
