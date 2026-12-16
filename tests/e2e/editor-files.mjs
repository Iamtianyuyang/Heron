import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";

/**
 * Checks the basic code-editor file path: hidden files, arbitrary and
 * extensionless names, legacy encodings, files above the old 2 MiB cap,
 * binary files with a clear message, quick open and Monaco find.
 */
export default async function editorFiles(h) {
  const { page, setViewport, sleep, shot } = h;
  const shots = process.env.HERON_E2E_SHOTS;
  const root = path.resolve(process.env.HERON_DATA_DIR, "../project");
  const report = {};
  const capture = async (name) => shot(path.join(shots, name));
  page.setDefaultTimeout(15000);
  await setViewport(1920, 1080);

  async function editorHas(pattern) {
    await page.waitForFunction((source) => {
      const lines = [...document.querySelectorAll(".source-editor-root .view-line")];
      return lines.some((line) => new RegExp(source).test((line.textContent ?? "").replace(/\u00a0/g, " ")));
    }, pattern, { timeout: 30000 });
  }

  async function quickOpen(fileName, expectedTitle) {
    await page.keyboard.press("Control+p");
    const dialog = page.locator(".search-dialog");
    await dialog.waitFor();
    await dialog.locator("input").fill(fileName);
    const first = dialog.locator(".search-result").first();
    await first.waitFor({ timeout: 20000 });
    const title = (await first.getAttribute("title"))?.split("\n")[0] ?? "";
    if (expectedTitle) assert.ok(title.includes(expectedTitle), `quick open title: ${title}`);
    await page.keyboard.press("Enter");
    await dialog.waitFor({ state: "detached" });
    return title;
  }

  let capturedFailure = false;
  try {
    await page.locator(".recent-row").first().click();
    await page.locator(".reading-desk").waitFor();
    const filesButton = page.getByRole("button", { name: "全部文件", exact: true });
    if (await filesButton.count()) await filesButton.click();
    await page.locator(".deep-row").first().waitFor();

    // Dotfiles and hidden directories are listed and open from the explorer.
    const ignoreRow = page.locator('.deep-row[data-path=".gitignore"]');
    await ignoreRow.waitFor({ timeout: 20000 });
    await ignoreRow.click();
    await page.locator(".source-path-text").filter({ hasText: ".gitignore" }).waitFor();
    await editorHas("ignore needle");
    report.hiddenFile = "opened";
    await page.locator(".source-editor-root .view-lines").click();
    await page.keyboard.press("Control+End");
    await page.keyboard.type("# edited in heron\n");
    await page.keyboard.press("Control+s");
    const deadline = Date.now() + 10000;
    while (!readFileSync(path.join(root, ".gitignore"), "utf8").includes("edited in heron")) {
      assert.ok(Date.now() < deadline, "saving a hidden project file did not reach disk");
      await sleep(100);
    }
    report.hiddenFileSave = "saved";
    await capture("editor-hidden-file.png");

    // Extensionless Dockerfile, unknown extension, Java and hidden workflow.
    await quickOpen("Dockerfile", "code/Dockerfile");
    await page.locator(".source-path-text").filter({ hasText: "Dockerfile" }).waitFor();
    await editorHas("docker needle");
    report.dockerfile = "opened";
    await page.locator(".source-editor-root .view-lines").click();
    await page.keyboard.press("Control+f");
    await page.locator(".find-widget").first().waitFor({ timeout: 5000 });
    report.monacoFind = true;
    await page.keyboard.press("Escape");
    await capture("editor-dockerfile.png");

    await quickOpen("legacy.in", "code/legacy.in");
    await editorHas("unknown ext needle");
    report.unknownExtension = "opened";

    await quickOpen("Legacy.java", "code/Legacy.java");
    await editorHas("class Legacy");
    report.java = "opened";

    await quickOpen("config.json", "code/config.json");
    await editorHas('"name": "e2e"');
    await editorHas("debug");
    report.json = "opened";

    await quickOpen("ci.yml", ".github/workflows/ci.yml");
    await editorHas("hidden needle");
    report.hiddenDirectory = "opened";

    // Legacy encodings: GBK text and UTF-16 LE with BOM.
    await quickOpen("legacy_gbk.py", "code/legacy_gbk.py");
    await editorHas("中文注释");
    report.gbk = "decoded";
    await capture("editor-gbk.png");

    await quickOpen("legacy_utf16.c", "code/legacy_utf16.c");
    await editorHas("中文注释");
    await editorHas("int legacy = 1;");
    report.utf16 = "decoded";

    // A file above the previous 2 MiB reader cap opens in the code editor.
    await quickOpen("big.txt", "data/big.txt");
    await page.locator(".source-path-text").filter({ hasText: "big.txt" }).waitFor();
    await editorHas("big text file");
    report.largeFile = "opened";

    // A binary file with an unknown extension reaches the real binary check.
    await quickOpen("binary.dat", "code/binary.dat");
    await page.getByText(/二进制文件/).first().waitFor({ timeout: 10000 });
    report.binary = "explained";
    await capture("editor-binary.png");

    // A PNG image opens in the read-only image preview.
    await quickOpen("image.png", "code/image.png");
    const image = page.locator(".source-image-frame img");
    await image.waitFor();
    const dimensions = await image.evaluate((node) => ({
      complete: node.complete,
      width: node.naturalWidth,
      height: node.naturalHeight,
    }));
    assert.ok(dimensions.complete && dimensions.width > 0, "image preview should render");
    report.image = `${dimensions.width}x${dimensions.height}`;
    await capture("editor-image.png");
  } catch (error) {
    try {
      report.failure = await page.evaluate(() => ({
        source: document.querySelector(".source-path-text")?.textContent?.trim(),
        error: document.querySelector(".source-panel")?.innerText?.slice(0, 600),
        rows: [...document.querySelectorAll(".deep-row")].slice(0, 12).map((row) => row.getAttribute("data-path")),
      }));
      await capture("editor-files-failure.png");
      capturedFailure = true;
    } catch { /* Keep the original failure. */ }
    throw error;
  } finally {
    // Keep the report beside the screenshots for inspection.
    const { writeFileSync } = await import("node:fs");
    writeFileSync(path.join(shots, "editor-files.json"), JSON.stringify(report, null, 2));
    console.log("EDITOR_FILES", JSON.stringify(report), capturedFailure ? "(failure screenshot saved)" : "");
  }
}
