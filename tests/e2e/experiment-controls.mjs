import assert from "node:assert/strict";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";

const RUNNER = String.raw`import argparse, json, time
from pathlib import Path
parser = argparse.ArgumentParser()
parser.add_argument("--config", type=Path, required=True)
parser.add_argument("--output", type=Path, required=True)
args = parser.parse_args()
config = json.loads(args.config.read_text(encoding="utf-8"))
seed = int(config.get("parameters", {}).get("seed", 0))
out = args.output.resolve()
(out / "artifacts").mkdir(parents=True, exist_ok=True)
(out / "stdout.log").write_text(f"stdout seed={seed}\n", encoding="utf-8")
(out / "stderr.log").write_text("", encoding="utf-8")
if seed == 9:
    time.sleep(30)
with (out / "events.jsonl").open("w", encoding="utf-8") as handle:
    for seq in range(3):
        handle.write(json.dumps({"seq": seq, "ts": time.time(), "type": "progress", "progress": min(1, seq / 2), "message": f"step {seq}"}) + "\n")
        handle.flush()
        time.sleep(0.2)
result = {"metrics": {"final_loss": 1.0}, "artifacts": [
    {"name": "samples", "path": "artifacts/samples.png"},
    {"name": "loss", "path": "artifacts/loss.png"},
    {"name": "samples_data", "path": "artifacts/samples.npz"},
    {"name": "metrics", "path": "artifacts/metrics.json"},
]}
for name, data in (("samples.png", "sample"), ("loss.png", "loss"), ("samples.npz", "npz"), ("metrics.json", "{}")):
    (out / "artifacts" / name).write_text(data, encoding="utf-8")
(out / "result.json").write_text(json.dumps(result), encoding="utf-8")
`;

export default async function run({ page, setViewport, shot, getEvents }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  const dataDir = process.env.HERON_DATA_DIR;
  assert.ok(shots && dataDir);
  mkdirSync(shots, { recursive: true });
  const configPath = path.join(dataDir, "config.json");
  const config = JSON.parse((await import("node:fs")).readFileSync(configPath, "utf8"));
  const root = config.recent_projects[0].root;
  writeFileSync(path.join(root, "experiments", "runner.py"), RUNNER);

  await setViewport(960, 640);
  await page.waitForFunction(
    () => document.querySelector(".start-screen .recent-row") || document.querySelector(".workspace-dock"),
    null, { timeout: 30000 },
  );
  if (await page.locator(".start-screen").isVisible()) {
    await page.locator(".start-screen .recent-row").filter({ hasText: root }).click();
  }
  await page.getByRole("button", { name: "实验", exact: true }).click();
  const view = page.locator(".experiments-view");
  await view.waitFor({ timeout: 30000 });
  const rows = view.locator(".exp-history-row");
  const venv = process.env.HERON_E2E_PYTHON;
  assert.ok(venv && venv.endsWith("python.exe"));
  await view.getByLabel("Python 解释器路径", { exact: true }).fill(venv);
  await view.getByRole("button", { name: "验证并保存" }).click();
  await view.locator(".exp-environment-chip").getByText("就绪", { exact: true }).waitFor({ timeout: 45000 });
  const cancel = view.getByRole("button", { name: "取消运行" });
  const measure = async () => page.evaluate(() => {
    const panel = document.querySelector(".exp-body");
    const buttons = [...document.querySelectorAll(".exp-sticky-controls button")];
    const target = buttons.find((item) => item.textContent?.includes("取消运行"))
      ?? buttons.find((item) => item.textContent?.includes("运行实验"));
    if (!panel || !target) return null;
    const box = target.getBoundingClientRect();
    const viewport = panel.getBoundingClientRect();
    return { y: box.y, panelTop: viewport.top, panelBottom: viewport.bottom, visible: box.y >= viewport.top && box.bottom <= viewport.bottom };
  });

  const evidence = {
    cancelVisible: {}, runningCopy: false, retryHidden: false, recovered: false,
    detailDuration: null, drawerDuration: null,
  };
  const drawerDuration = async () => page.evaluate(async () => {
    const toggle = [...document.querySelectorAll("button")].find((b) => b.textContent?.includes("输出"));
    toggle?.click();
    await new Promise((resolve) => setTimeout(resolve, 500));
    const text = document.body.innerText;
    return text.match(/耗时 ([^\n]+)/)?.[1] ?? null;
  });

  // #162: start a slow run and check running-state copy.
  await view.getByLabel("seed", { exact: true }).fill("9");
  await view.getByRole("button", { name: "运行实验" }).click();
  await page.waitForFunction(() => document.querySelector(".exp-run-detail")?.innerText.includes("运行中"), null, { timeout: 30000 });
  const runningText = await view.locator(".exp-run-detail").innerText();
  evidence.runningCopy = runningText.includes("运行结束后生成指标。") && runningText.includes("运行中，尚未产生产物。");
  assert.equal(runningText.includes("本次运行没有登记指标。"), false);
  assert.equal(runningText.includes("本次运行没有登记产物。"), false);
  assert.equal(await view.getByRole("button", { name: "重新读取详情" }).count(), 0);
  evidence.retryHidden = true;
  await shot(`${shots}/exp-running-960.png`);

  // #161/#135: select a historical row while the slow run is active.
  await rows.last().click();
  await page.waitForTimeout(400);
  evidence.cancelVisible["960"] = await measure();
  assert.ok(evidence.cancelVisible["960"], "cancel button not found in sticky controls");
  assert.ok(evidence.cancelVisible["960"].y >= 0, `cancel y=${evidence.cancelVisible["960"].y}`);
  assert.equal(evidence.cancelVisible["960"].visible, true, "cancel outside panel viewport at 960");
  await shot(`${shots}/exp-selected-history-960.png`);

  // #142: inject one read failure, then confirm controls recover.
  writeFileSync(path.join(dataDir, "e2e-fail-get-project-run-once"), "1");
  await view.getByRole("button", { name: "刷新" }).isDisabled();
  await page.waitForTimeout(1500);
  await cancel.click();
  await page.waitForFunction(() => !document.querySelector(".exp-run-detail")?.innerText.includes("运行中"), null, { timeout: 30000 });
  await page.waitForFunction(
    () => {
      const btn = [...document.querySelectorAll(".exp-sticky-controls button")].find((b) => b.textContent?.includes("运行实验"));
      return btn && !btn.disabled;
    },
    null, { timeout: 30000 },
  );
  evidence.recovered = await view.getByRole("button", { name: "运行实验" }).isEnabled();
  assert.equal(evidence.recovered, true);
  await shot(`${shots}/exp-recovered-960.png`);
  {
    const detailText = await view.locator(".exp-run-detail").innerText();
    evidence.detailDuration = detailText.match(/耗时 ([^\n]+)/)?.[1] ?? null;
    evidence.drawerDuration = await drawerDuration();
    assert.ok(evidence.detailDuration, "detail duration missing after recovery");
    assert.equal(evidence.drawerDuration, evidence.detailDuration);
    await shot(`${shots}/exp-duration-960.png`);
  }

  // 1440 regression: run a fast run and measure after selecting history.
  await setViewport(1440, 900);
  await view.getByLabel("seed", { exact: true }).fill("1");
  await view.getByRole("button", { name: "运行实验" }).click();
  await page.waitForFunction(() => document.querySelector(".exp-run-detail")?.innerText.includes("已成功"), null, { timeout: 60000 });
  const successText = await view.locator(".exp-run-detail").innerText();
  assert.ok(successText.includes("已成功"), successText.slice(0, 200));
  assert.equal(successText.includes("运行结束后生成指标。"), false);
  await shot(`${shots}/exp-success-1440.png`);
  await rows.last().click();
  await page.waitForTimeout(300);
  evidence.cancelVisible["1440"] = await measure();
  if (evidence.cancelVisible["1440"]) {
    assert.ok(evidence.cancelVisible["1440"].y >= 0);
    assert.equal(evidence.cancelVisible["1440"].visible, true);
  }
  await shot(`${shots}/exp-selected-history-1440.png`);

  const consoleErrors = (await getEvents()).map((event) => event.params?.text ?? event);
  writeFileSync(path.join(shots, "experiment-controls.json"), JSON.stringify({
    run_sha: process.env.HERON_E2E_COMMIT ?? null,
    ...evidence,
    console_errors: consoleErrors,
  }, null, 2));
  console.log("experiment-controls: #161/#162/#142 assertions passed");
}
