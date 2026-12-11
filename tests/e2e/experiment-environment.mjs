import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

export default async function run({ page, setViewport, shot, getEvents }) {
  const shots = process.env.HERON_E2E_SHOTS;
  const dataDir = process.env.HERON_DATA_DIR;
  assert.ok(shots && dataDir);
  mkdirSync(shots, { recursive: true });
  const configPath = path.join(dataDir, "config.json");
  const config = JSON.parse(readFileSync(configPath, "utf8"));
  const root = config.recent_projects[0].root;
  assert.ok(config.python == null, "E2E config must start without python");
  const heronPythonSet = Object.prototype.hasOwnProperty.call(config, "python") && config.python !== null;
  const venv = process.env.HERON_E2E_PYTHON;
  assert.ok(venv && venv.endsWith("python.exe"), "HERON_E2E_PYTHON must point at the clean venv python.exe");
  const fake = path.join(path.dirname(venv), "fake-python.exe");
  writeFileSync(fake, "not an interpreter\n");

  await setViewport(1440, 900);
  await page.waitForFunction(() => document.querySelector(".start-screen .recent-row") || document.querySelector(".workspace-dock"), null, { timeout: 30000 });
  if (await page.locator(".start-screen").isVisible()) await page.locator(".start-screen .recent-row").filter({ hasText: root }).click();
  await page.locator(".workspace-dock").waitFor({ timeout: 30000 });
  await page.getByRole("button", { name: "实验", exact: true }).click();
  const view = page.locator(".experiments-view");
  await view.waitFor({ timeout: 30000 });
  const runButton = view.getByRole("button", { name: "运行实验" });
  const rows = view.locator(".exp-history-row");
  const reason = view.locator("#exp-run-reason");
  const pathInput = view.getByLabel("Python 解释器路径");
  const check = view.getByRole("button", { name: "验证并保存" });
  await view.getByText("运行环境", { exact: true }).waitFor({ timeout: 30000 });
  await view.locator(".exp-environment-chip").getByText("未配置", { exact: true }).waitFor({ timeout: 30000 });
  assert.equal(await runButton.isDisabled(), true);
  assert.match(await reason.innerText(), /尚未配置 Python/);
  const checks = { unconfigured: false, invalid_path: false, not_runnable: false, missing_dependencies: false, ready: false, saved_after_validation: false };
  assert.equal((await view.innerText()).includes("执行器 已接入"), false);
  checks.unconfigured = true;
  await shot(`${shots}/environment-unconfigured-1440.png`);

  await setViewport(960, 640);
  await page.getByRole("button", { name: "实验", exact: true }).click();
  await view.waitFor({ timeout: 30000 });
  await view.locator(".exp-environment-chip").getByText("未配置", { exact: true }).waitFor({ timeout: 30000 });
  assert.equal(await runButton.isDisabled(), true);
  assert.match(await reason.innerText(), /尚未配置 Python/);
  assert.equal((await view.innerText()).includes("执行器 已接入"), false);
  await view.locator(".exp-environment").scrollIntoViewIfNeeded();
  await shot(`${shots}/environment-unconfigured-960.png`);
  await pathInput.fill("C:/does/not/exist/python.exe");
  await check.click();
  await view.locator(".exp-environment-chip").getByText("路径无效", { exact: true }).waitFor({ timeout: 30000 });
  assert.equal(await runButton.isDisabled(), true);
  await view.locator(".exp-environment").scrollIntoViewIfNeeded();
  await shot(`${shots}/environment-invalid-960.png`);
  await pathInput.fill(fake);
  await check.click();
  await view.locator(".exp-environment-chip").getByText("无法运行", { exact: true }).waitFor({ timeout: 30000 });
  assert.equal(await runButton.isDisabled(), true);
  await view.locator(".exp-environment").scrollIntoViewIfNeeded();
  await shot(`${shots}/environment-not-runnable-960.png`);
  checks.not_runnable = true;
  await setViewport(1440, 900);
  await page.getByRole("button", { name: "实验", exact: true }).click();
  await view.waitFor({ timeout: 30000 });

  await pathInput.fill("C:/does/not/exist/python.exe");
  await check.click();
  await view.locator(".exp-environment-chip").getByText("路径无效", { exact: true }).waitFor({ timeout: 30000 });
  checks.invalid_path = true;
  assert.equal(await runButton.isDisabled(), true);
  assert.ok(JSON.parse(readFileSync(configPath, "utf8")).python == null);

  await pathInput.fill(fake);
  await check.click();
  await view.locator(".exp-environment-chip").getByText("无法运行", { exact: true }).waitFor({ timeout: 30000 });

  await pathInput.fill(venv);
  await check.click();
  await view.locator(".exp-environment-chip").getByText("依赖缺失", { exact: true }).waitFor({ timeout: 45000 });
  const missingText = await reason.innerText();
  assert.match(missingText, /matplotlib、numpy/);
  const missingDependencies = ["matplotlib", "numpy"].filter((name) => missingText.includes(name));
  checks.missing_dependencies = missingDependencies.length === 2;
  assert.equal(await runButton.isDisabled(), true);
  assert.equal(JSON.parse(readFileSync(configPath, "utf8")).python, venv);
  checks.saved_after_validation = true;
  await shot(`${shots}/environment-missing-deps-1440.png`);
  await setViewport(960, 640);
  await view.locator(".exp-environment").scrollIntoViewIfNeeded();
  await shot(`${shots}/environment-missing-deps-960.png`);
  await setViewport(1440, 900);

  execFileSync("uv", ["pip", "install", "--python", venv, "numpy", "matplotlib"], { stdio: "inherit" });
  await view.getByRole("button", { name: "重新检查" }).click();
  await view.locator(".exp-environment-chip").getByText("就绪", { exact: true }).waitFor({ timeout: 45000 });
  checks.ready = true;
  assert.match(await view.locator(".exp-environment").innerText(), /Python 3./);
  assert.equal(await runButton.isEnabled(), true);
  await shot(`${shots}/environment-ready-1440.png`);

  const params = (name) => view.getByLabel(name, { exact: true });
  await params("steps").fill("300");
  await params("samples").fill("200");
  await runButton.click();
  await page.waitForFunction(() => (document.querySelector(".exp-run-detail")?.innerText ?? "").includes("已成功"), null, { timeout: 180000 });
  await page.waitForFunction(() => document.querySelectorAll(".exp-artifact-name").length === 4, null, { timeout: 60000 });
  const artifacts = await view.locator(".exp-artifact-name").allInnerTexts();
  assert.deepEqual(artifacts.sort(), ["loss", "metrics", "samples", "samples_data"]);
  assert.ok(await view.locator(".exp-subsection").filter({ hasText: "指标" }).innerText());
  for (const name of ["samples", "loss"]) {
    const artifact = view.locator(".exp-artifact").filter({ hasText: name }).first();
    await artifact.getByRole("button", { name: "预览" }).click();
    const image = view.locator('.exp-preview img[alt="' + name + '"]');
    await image.waitFor({ timeout: 30000 });
    assert.match(await image.getAttribute("src"), /^data:/);
    await view.getByRole("button", { name: "关闭" }).click();
  }
  await shot(`${shots}/environment-success-1440.png`);
  const successDetail = await view.locator(".exp-run-detail").innerText();
  const samplesMatch = successDetail.match(/"samples":\s*(\d+)/);
  const stepsMatch = successDetail.match(/"steps":\s*(\d+)/);
  assert.equal(Number(samplesMatch?.[1]), 200);
  assert.equal(Number(stepsMatch?.[1]), 300);
  const runSamples = Number(samplesMatch[1]);
  const runSteps = Number(stepsMatch[1]);
  await setViewport(960, 640);
  await view.locator(".exp-run-detail").scrollIntoViewIfNeeded();
  await shot(`${shots}/environment-success-960.png`);
  await setViewport(1440, 900);

  const originalRunner = readFileSync(path.join(root, "experiments", "runner.py"), "utf8");
  writeFileSync(path.join(root, "experiments", "runner.py"), "import heron_e2e_missing_dependency" + String.fromCharCode(10));
  await page.waitForFunction(() => !document.querySelector(".primary-button")?.hasAttribute("disabled"), null, { timeout: 30000 });
  await runButton.click();
  const errorCard = view.locator(".exp-run-error");
  await errorCard.waitFor({ timeout: 180000 });
  const cardText = await errorCard.innerText();
  assert.match(cardText, /heron_e2e_missing_dependency/);
  const mainHasTraceback = cardText.includes("Traceback");
  assert.equal(mainHasTraceback, false);
  const failedId = (await rows.first().locator(".exp-history-id").innerText()).trim();
  await view.getByText("stdout / stderr", { exact: true }).click();
  const logText = await view.locator(".exp-run-detail details", { hasText: "stdout / stderr" }).innerText();
  assert.match(logText, /ModuleNotFoundError/);
  const logHasTraceback = logText.includes("Traceback");
  assert.equal(logHasTraceback, true);
  const heightRatio = await page.evaluate(() => {
    const card = document.querySelector(".exp-run-error");
    const viewport = document.querySelector('[data-testid="experiment-result-viewport"]');
    return card && viewport ? card.getBoundingClientRect().height / viewport.clientHeight : 1;
  });
  assert.ok(heightRatio <= 1 / 3 + 0.01, `failure card ratio ${heightRatio}`);
  await shot(`${shots}/environment-failure-1440.png`);

  await setViewport(960, 640);
  await page.getByRole("button", { name: "实验", exact: true }).click();
  await view.waitFor({ timeout: 30000 });
  await view.getByText("运行环境", { exact: true }).waitFor({ timeout: 30000 });
  await view.locator(".exp-environment-chip").getByText("就绪", { exact: true }).waitFor({ timeout: 30000 });
  await rows.filter({ hasText: "已成功" }).first().click();
  await page.waitForFunction(() => !document.querySelector(".exp-run-error"), null, { timeout: 30000 });
  await shot(`${shots}/environment-ready-960.png`);
  await rows.filter({ hasText: failedId }).click();
  const ratio960 = await page.evaluate(() => {
    const card = document.querySelector(".exp-run-error");
    const viewport = document.querySelector('[data-testid="experiment-result-viewport"]');
    return card && viewport ? card.getBoundingClientRect().height / viewport.clientHeight : 1;
  });
  assert.ok(ratio960 <= 1 / 3 + 0.01, `failure card ratio at 960: ${ratio960}`);
  await shot(`${shots}/environment-failure-960.png`);
  writeFileSync(path.join(root, "experiments", "runner.py"), originalRunner);
  const consoleErrors = (await getEvents()).map((event) => event.params?.text ?? event);
  writeFileSync(path.join(shots, "environment.json"), JSON.stringify({
    run_sha: process.env.HERON_E2E_COMMIT ?? null,
    heron_python_set: heronPythonSet,
    environment: { ...checks, missing_dependencies: missingDependencies },
    failure_case: "undeclared_module_on_ddpm",
    failure_fixture_deviation: "DDPM runner temporarily rewritten; restored before writing this file",
    run: { steps: runSteps, samples: runSamples, succeeded: true, metrics: true, artifacts, previews: true },
    failure_card: { main_has_traceback: mainHasTraceback, log_has_traceback: logHasTraceback, height_ratio: heightRatio, height_ratio_960: ratio960 },
    console_errors: consoleErrors,
  }, null, 2));
  console.log("experiment-environment: unconfigured/invalid/not-runnable/missing/ready/run passed");
}
