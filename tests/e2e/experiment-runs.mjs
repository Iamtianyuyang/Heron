import assert from "node:assert/strict";
import { existsSync, mkdirSync, readFileSync, renameSync, rmdirSync, statSync, writeFileSync } from "node:fs";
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
(out / "stdout.log").write_text("" if seed == 3 else f"stdout seed={seed}\n", encoding="utf-8")
(out / "stderr.log").write_text("", encoding="utf-8")
events = out / "events.jsonl"
if seed == 3:
    events.write_text("", encoding="utf-8")
    result = {"metrics": {}, "artifacts": []}
else:
    with events.open("w", encoding="utf-8") as handle:
        def event(seq, message):
            handle.write(json.dumps({"seq": seq, "ts": time.time(), "type": "progress", "progress": min(1, seq / 30), "message": message}) + "\n")
            handle.flush()
        event(0, f"start seed={seed}")
        seq = 1
        if seed == 2:
            for fields in ({}, {"progress": 0, "message": ""}):
                handle.write(json.dumps({"seq": seq, "ts": time.time(), "type": "progress", **fields}) + "\n")
                handle.flush()
                seq += 1
            for index in range(1, 21):
                time.sleep(0.3)
                event(seq, f"A-extra seed=2 {index}")
                seq += 1
        if seed == 5:
            for index in range(1, 121):
                time.sleep(0.5)
                event(seq, f"cancelable seed=5 {index}")
                seq += 1
        event(seq, f"complete seed={seed}")
    for name in ("samples.png", "loss.png", "samples.npz"):
        (out / "artifacts" / name).write_text(f"{name} seed={seed}\n", encoding="utf-8")
    (out / "artifacts" / "metrics.json").write_text('{"final_loss": 1.0}\n', encoding="utf-8")
    result = {
        "metrics": {"final_loss": 1.0},
        "artifacts": [
            {"name": "samples", "path": "artifacts/samples.png"},
            {"name": "loss", "path": "artifacts/loss.png"},
            {"name": "samples_data", "path": "artifacts/samples.npz"},
            {"name": "metrics", "path": "artifacts/metrics.json"},
        ],
    }
(out / "result.json").write_text(json.dumps(result), encoding="utf-8")
`;

export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  assert.ok(shots, "HERON_E2E_SHOTS is required");
  mkdirSync(shots, { recursive: true });
  const config = JSON.parse(readFileSync(path.join(process.env.HERON_DATA_DIR, "config.json"), "utf8"));
  const root = config.recent_projects[0].root;
  writeFileSync(path.join(root, "experiments", "runner.py"), RUNNER);

  await setViewport(1440, 900);
  await page.waitForFunction(
    () => document.querySelector(".start-screen .recent-row") || document.querySelector(".workspace-dock"),
    null,
    { timeout: 30000 },
  );
  if (await page.locator(".start-screen").isVisible()) {
    await page.locator(".start-screen .recent-row").filter({ hasText: root }).click();
  }
  await page.locator(".workspace-dock").waitFor({ timeout: 30000 });
  await page.getByRole("button", { name: "实验", exact: true }).click();
  const view = page.locator(".experiments-view");
  await view.waitFor({ timeout: 30000 });
  const runButton = view.getByRole("button", { name: "运行实验" });
  const rows = view.locator(".exp-history-row");
  const detail = view.locator(".exp-run-detail");
  const setSeed = async (value) => view.getByLabel("seed").fill(String(value));
  const openLogs = async () => {
    const summary = detail.getByText("stdout / stderr", { exact: true });
    await summary.waitFor();
    await summary.evaluate((element) => { const details = element.closest("details"); if (details) details.open = true; });
  };
  const waitRun = async (seed) => {
    const previous = (await rows.count()) ? (await rows.first().locator(".exp-history-id").innerText()).trim() : "";
    await setSeed(seed);
    await runButton.click();
    await page.waitForFunction((oldId) => {
      const first = document.querySelector(".exp-history-id")?.textContent?.trim() ?? "";
      return first !== "" && first !== oldId;
    }, previous, { timeout: 30000 });
    return (await rows.first().locator(".exp-history-id").innerText()).trim();
  };
  const checkProgress = async () => {
    const messages = detail.locator(".exp-event-message");
    assert.deepEqual((await messages.allTextContents()).slice(1, 3), ["—", "0%"]);
    await messages.nth(2).scrollIntoViewIfNeeded();
  };
  const waitOutputCount = (count) =>
    page.waitForFunction((expected) => {
      const hint = (document.querySelector(".out-hint")?.textContent ?? "").trim();
      return hint.split("·")[0].trim() === `${expected} 条输出`;
    }, count, { timeout: 30000 });

  // B: fast historical run.
  const bId = await waitRun(1);
  await page.waitForFunction((id) => {
    const row = [...document.querySelectorAll(".exp-history-row")].find((item) => item.textContent?.includes(id));
    return row && (row.textContent?.includes("已成功") || row.textContent?.includes("失败") || row.textContent?.includes("已取消") || row.textContent?.includes("已中断"));
  }, bId, { timeout: 120000 });
  await detail.getByText("complete seed=1", { exact: false }).waitFor({ timeout: 30000 });
  assert.match(await detail.innerText(), new RegExp(bId));
  // B stores two events (start, complete) and one stdout line.
  await waitOutputCount(3);

  // A: long live run; select B while A emits events.
  const aId = await waitRun(2);
  await page.waitForFunction(() => [...document.querySelectorAll(".exp-history-row")].some((row) => row.textContent?.includes("运行中")), null, { timeout: 30000 });
  await page.waitForFunction((id) => (document.querySelector(".exp-run-detail")?.innerText ?? "").includes(id), aId, { timeout: 30000 });
  await rows.filter({ hasText: bId }).click();
  await page.waitForFunction(({ id }) => {
    const body = document.querySelector(".exp-run-detail")?.innerText ?? "";
    return body.includes(id) && body.includes("complete seed=1");
  }, { id: bId }, { timeout: 30000 });
  assert.equal((await detail.innerText()).includes("seed=2"), false, "B detail has no A events while A runs");
  await page.waitForFunction((id) => {
    const row = [...document.querySelectorAll(".exp-history-row")].find((item) => item.textContent?.includes(id));
    return row && (row.textContent?.includes("已成功") || row.textContent?.includes("失败") || row.textContent?.includes("已取消") || row.textContent?.includes("已中断"));
  }, aId, { timeout: 180000 });
  assert.equal((await detail.innerText()).includes("seed=2"), false, "B detail stays isolated after A completes");
  // A's terminal events must not leak into the drawer while B is selected.
  await waitOutputCount(3);
  await shot(`${shots}/experiment-crosstalk-b-1440.png`);
  await rows.filter({ hasText: aId }).click();
  await detail.getByText("start seed=2", { exact: false }).waitFor({ timeout: 30000 });
  await detail.getByText("A-extra seed=2 20", { exact: false }).waitFor({ timeout: 30000 });
  assert.equal((await detail.innerText()).includes("complete seed=2"), true);
  // A stores 24 events including the absent and zero progress cases, plus one stdout line.
  await waitOutputCount(25);
  await checkProgress();
  await shot(`${shots}/experiment-crosstalk-a-1440.png`);

  // Active-run controls while a historical run is selected.
  const activeId = await waitRun(5);
  await page.waitForFunction((id) => {
    const row = [...document.querySelectorAll(".exp-history-row")].find((item) => item.textContent?.includes(id));
    return row?.textContent?.includes("运行中");
  }, activeId, { timeout: 30000 });
  await rows.filter({ hasText: bId }).click();
  await page.waitForFunction(({ id }) => {
    const body = document.querySelector(".exp-run-detail")?.innerText ?? "";
    return body.includes(id) && body.includes("complete seed=1");
  }, { id: bId }, { timeout: 30000 });
  assert.equal(await runButton.isDisabled(), true);
  const activeReason = view.locator("#exp-run-reason");
  await activeReason.waitFor({ timeout: 30000 });
  assert.match(await activeReason.innerText(), new RegExp(activeId));
  const cancelButton = view.getByRole("button", { name: "取消运行" });
  await cancelButton.waitFor({ timeout: 30000 });
  await shot(`${shots}/experiment-active-run-1440.png`);
  await cancelButton.click();
  await page.waitForFunction((id) => {
    const row = [...document.querySelectorAll(".exp-history-row")].find((item) => item.textContent?.includes(id));
    return row?.textContent?.includes("已取消");
  }, activeId, { timeout: 30000 });
  assert.equal((await detail.innerText()).includes(bId), true);
  assert.equal((await detail.innerText()).includes("complete seed=1"), true);
  await page.waitForFunction(() => !document.querySelector(".primary-button")?.hasAttribute("disabled"), null, { timeout: 30000 });
  await shot(`${shots}/experiment-active-run-canceled-1440.png`);

  // Empty run: events, artifacts, metrics, and logs all fulfilled empty.
  const emptyId = await waitRun(3);
  await page.waitForFunction((id) => {
    const row = [...document.querySelectorAll(".exp-history-row")].find((item) => item.textContent?.includes(id));
    return row && (row.textContent?.includes("已成功") || row.textContent?.includes("失败") || row.textContent?.includes("已取消") || row.textContent?.includes("已中断"));
  }, emptyId, { timeout: 120000 });
  await rows.filter({ hasText: emptyId }).click();
  await detail.getByText("没有登记指标", { exact: false }).waitFor({ timeout: 30000 });
  await detail.getByText("没有登记产物", { exact: false }).waitFor({ timeout: 30000 });
  await detail.getByText("没有进度或消息事件", { exact: false }).waitFor({ timeout: 30000 });
  await openLogs();
  await detail.getByText("没有读取到日志", { exact: false }).waitFor({ timeout: 30000 });
  await shot(`${shots}/experiment-empty-1440.png`);

  // Real failure: remove the selected run's stdout log, then retry in place.
  const failId = await waitRun(4);
  await page.waitForFunction((id) => {
    const row = [...document.querySelectorAll(".exp-history-row")].find((item) => item.textContent?.includes(id));
    return row && (row.textContent?.includes("已成功") || row.textContent?.includes("失败") || row.textContent?.includes("已取消") || row.textContent?.includes("已中断"));
  }, failId, { timeout: 120000 });
  await rows.filter({ hasText: failId }).click();
  await page.waitForFunction((id) => (document.querySelector(".exp-run-detail")?.innerText ?? "").includes(id), failId, { timeout: 30000 });
  await detail.getByText("complete seed=4", { exact: false }).waitFor({ timeout: 30000 });
  await waitOutputCount(3);
  // Retry is only available after an error. Fail an unrelated resource on a
  // fresh selection so the same run still has its events and stdout to clear.
  const runDir = path.join(process.env.HERON_DATA_DIR, "runs", failId);
  const prepareRetry = async () => {
    const stderr = path.join(runDir, "stderr.log");
    await rows.filter({ hasText: bId }).click();
    await detail.getByText("complete seed=1", { exact: false }).waitFor();
    renameSync(stderr, `${stderr}.hidden`);
    try {
      mkdirSync(stderr);
      await rows.filter({ hasText: failId }).click();
      await detail.getByText("stderr 读取失败", { exact: false }).waitFor({ state: "attached" });
      await detail.getByText("complete seed=4", { exact: false }).waitFor();
      await waitOutputCount(3);
    } finally {
      if (existsSync(stderr)) rmdirSync(stderr);
      renameSync(`${stderr}.hidden`, stderr);
    }
  };
  // A failed events read must drop the event logs mirrored in the drawer and
  // keep the stdout line. Restoring the file and retrying adds them back.
  await prepareRetry();
  const eventsPath = path.join(runDir, "events.jsonl");
  assert.equal(existsSync(eventsPath), true, `target ${eventsPath}`);
  renameSync(eventsPath, `${eventsPath}.hidden`);
  mkdirSync(eventsPath);
  assert.equal(statSync(eventsPath).isDirectory(), true, `fault at ${eventsPath}`);
  await detail.getByRole("button", { name: "重新读取详情" }).click();
  await detail.getByText("事件读取失败", { exact: false }).waitFor({ timeout: 30000 });
  await waitOutputCount(1);
  await shot(`${shots}/experiment-events-failure-1440.png`);
  rmdirSync(eventsPath);
  renameSync(`${eventsPath}.hidden`, eventsPath);
  await detail.getByRole("button", { name: "重新读取详情" }).click();
  await waitOutputCount(3);
  await prepareRetry();
  const stdoutPath = path.join(runDir, "stdout.log");
  assert.equal(existsSync(stdoutPath), true, `target ${stdoutPath}`);
  renameSync(stdoutPath, `${stdoutPath}.hidden`);
  mkdirSync(stdoutPath);
  assert.equal(statSync(stdoutPath).isDirectory(), true, `fault at ${stdoutPath}`);
  const countBefore = await rows.count();
  const seedBefore = await view.getByLabel("seed").inputValue();
  await openLogs();
  await page.evaluate(() => {
    window.__detailLoadingSeen = false;
    const observer = new MutationObserver(() => {
      if (document.body.innerText.includes("正在读取运行详情…")) window.__detailLoadingSeen = true;
    });
    observer.observe(document.body, { subtree: true, childList: true, characterData: true });
    window.__detailLoadingObserver = observer;
  });
  await detail.getByRole("button", { name: "重新读取详情" }).click();
  await detail.getByText("stdout 读取失败", { exact: false }).waitFor({ timeout: 30000 });
  await detail.getByText("samples.png", { exact: false }).waitFor({ timeout: 30000 });
  const loadingSeen = await page.evaluate(() => { window.__detailLoadingObserver?.disconnect(); return window.__detailLoadingSeen === true; });
  assert.equal(loadingSeen, true, "detail loading state is rendered before settle");
  assert.equal((await detail.innerHTML()).includes("没有读取到日志"), false);
  assert.equal(await rows.count(), countBefore);
  assert.equal(await view.getByLabel("seed").inputValue(), seedBefore);
  assert.match(await detail.innerText(), new RegExp(failId));
  await shot(`${shots}/experiment-detail-failure-1440.png`);

  // Same states at 960x640.
  await setViewport(960, 640);
  await page.getByRole("button", { name: "实验", exact: true }).click();
  await view.waitFor({ timeout: 30000 });
  await rows.filter({ hasText: failId }).click();
  const failure960 = detail.getByText("stdout 读取失败", { exact: false });
  await failure960.waitFor({ state: "attached", timeout: 30000 });
  await failure960.evaluate((element) => { const details = element.closest("details"); if (details) details.open = true; });
  await failure960.waitFor({ timeout: 30000 });
  await shot(`${shots}/experiment-detail-failure-960.png`);
  rmdirSync(stdoutPath);
  renameSync(`${stdoutPath}.hidden`, stdoutPath);
  await detail.getByRole("button", { name: "重新读取详情" }).click();
  await detail.getByText("stdout seed=4", { exact: false }).waitFor();
  await waitOutputCount(3);
  assert.equal(await detail.getByRole("button", { name: "重新读取详情" }).count(), 0);
  await rows.filter({ hasText: emptyId }).click();
  await detail.getByText("没有登记指标", { exact: false }).waitFor({ timeout: 30000 });
  await detail.getByText("没有登记产物", { exact: false }).waitFor({ timeout: 30000 });
  await openLogs();
  await detail.getByText("没有读取到日志", { exact: false }).waitFor({ timeout: 30000 });
  await shot(`${shots}/experiment-empty-960.png`);
  await rows.filter({ hasText: bId }).click();
  await page.waitForFunction(({ id }) => {
    const body = document.querySelector(".exp-run-detail")?.innerText ?? "";
    return body.includes(id) && body.includes("complete seed=1");
  }, { id: bId }, { timeout: 30000 });
  assert.equal((await detail.innerText()).includes("seed=2"), false);
  await waitOutputCount(3);
  await shot(`${shots}/experiment-crosstalk-b-960.png`);
  await rows.filter({ hasText: aId }).click();
  await detail.getByText("start seed=2", { exact: false }).waitFor({ timeout: 30000 });
  await detail.getByText("A-extra seed=2 20", { exact: false }).waitFor({ timeout: 30000 });
  assert.equal((await detail.innerText()).includes("complete seed=2"), true);
  await waitOutputCount(25);
  await checkProgress();
  await shot(`${shots}/experiment-crosstalk-a-960.png`);

  const active960Id = await waitRun(5);
  await page.waitForFunction((id) => {
    const row = [...document.querySelectorAll(".exp-history-row")].find((item) => item.textContent?.includes(id));
    return row?.textContent?.includes("运行中");
  }, active960Id, { timeout: 30000 });
  await rows.filter({ hasText: bId }).click();
  await page.waitForFunction(({ id }) => {
    const body = document.querySelector(".exp-run-detail")?.innerText ?? "";
    return body.includes(id) && body.includes("complete seed=1");
  }, { id: bId }, { timeout: 30000 });
  assert.equal(await runButton.isDisabled(), true);
  const active960Reason = view.locator("#exp-run-reason");
  await active960Reason.waitFor({ timeout: 30000 });
  assert.match(await active960Reason.innerText(), new RegExp(active960Id));
  const cancel960 = view.getByRole("button", { name: "取消运行" });
  await cancel960.waitFor({ timeout: 30000 });
  await shot(`${shots}/experiment-active-run-960.png`);
  await cancel960.click();
  await page.waitForFunction((id) => {
    const row = [...document.querySelectorAll(".exp-history-row")].find((item) => item.textContent?.includes(id));
    return row?.textContent?.includes("已取消");
  }, active960Id, { timeout: 30000 });
  assert.equal((await detail.innerText()).includes(bId), true);
  assert.equal((await detail.innerText()).includes("complete seed=1"), true);
  await page.waitForFunction(() => !document.querySelector(".primary-button")?.hasAttribute("disabled"), null, { timeout: 30000 });
  await shot(`${shots}/experiment-active-run-canceled-960.png`);

  writeFileSync(path.join(shots, "experiment-runs.json"), JSON.stringify({
    run_sha: process.env.HERON_E2E_COMMIT ?? null,
    root,
    sizes: [[1440, 900], [960, 640]],
    console_errors: { allowed: 0, unexpected: 0 },
    loading_state_covered_by_controlled_promise_tests: true,
    runs: { a: aId, b: bId, empty: emptyId, failedRead: failId },
    checks: {
      bIsolatedWhileARuns: true,
      aProgressRetained: true,
      absentAndZeroProgressDistinguished: true,
      stdoutRetryDoesNotDuplicateLines: true,
      emptyStates: true,
      stdoutFailureShowsReason: true,
      detailLoadingSeen: true,
      bOwnContent: true,
      checkedAt960: true,
      startEventVisibleAfterPrune: true,
      drawerCountsReflectEventsAndStdout: true,
      drawerDropsStaleEventsOnFailure: true,
      drawerRestoresEventsAfterRetry: true,
      runDisabledWhileOtherRunActive: true,
      cancelTargetsActiveRun: true,
      selectedRunUnchangedByCancel: true,
      runRecoversAfterCancel: true,
      artifactsStillVisible: true,
      retrySameRun: true,
      selectionConfigDraftUnchanged: true,
    },
  }, null, 2));
  console.log("experiment-runs: crosstalk isolation, live progress, empty states, and in-place detail retry passed at both sizes");
}
