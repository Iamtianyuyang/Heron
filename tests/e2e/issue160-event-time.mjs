import assert from "node:assert/strict";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

// Emits events and stdout within one run. The final events are written right
// after the stdout line and immediately before exit, so the drawer renders
// both the event rows and the stdout rows from the same moment. Event ts uses
// time.time(), so a seconds-as-milliseconds mistake renders 1970.
const RUNNER = String.raw`import argparse, json, time
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--config", type=Path, required=True)
parser.add_argument("--output", type=Path, required=True)
args = parser.parse_args()
out = args.output.resolve()
(out / "artifacts").mkdir(parents=True, exist_ok=True)
events = out / "events.jsonl"
events.write_text("", encoding="utf-8")

def event(seq, message):
    with events.open("a", encoding="utf-8") as handle:
        handle.write(json.dumps({"seq": seq, "ts": time.time(), "type": "progress", "progress": min(1, seq / 3), "message": message}) + "\n")
        handle.flush()

event(0, "clock start")
print("stdout clock marker", flush=True)
time.sleep(1.2)
print("stdout clock tail", flush=True)
event(1, "clock mid")
event(2, "clock tail")
(out / "stderr.log").write_text("", encoding="utf-8")
for name in ("samples.png", "loss.png", "samples.npz"):
    (out / "artifacts" / name).write_text(f"{name} event-clock\n", encoding="utf-8")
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

function pad(value, size = 2) {
  return String(value).padStart(size, "0");
}

// Same local rendering the drawer uses, from an epoch-millisecond value.
function localClock(ms) {
  const date = new Date(ms);
  return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}.${pad(date.getMilliseconds(), 3)}`;
}

function clockToMs(clock) {
  const match = /^(\d{2}):(\d{2}):(\d{2})\.(\d{3})$/.exec(clock);
  assert.ok(match, `unexpected drawer clock ${clock}`);
  const [, hours, minutes, seconds, millis] = match;
  return (
    Number(hours) * 3_600_000 +
    Number(minutes) * 60_000 +
    Number(seconds) * 1_000 +
    Number(millis)
  );
}

export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  assert.ok(shots, "HERON_E2E_SHOTS is required");
  mkdirSync(shots, { recursive: true });
  const config = JSON.parse(
    readFileSync(path.join(process.env.HERON_DATA_DIR, "config.json"), "utf8"),
  );
  const root = config.recent_projects[0].root;
  writeFileSync(path.join(root, "experiments", "runner.py"), RUNNER);

  await setViewport(1440, 900);
  await page.waitForFunction(
    () =>
      document.querySelector(".start-screen .recent-row") ||
      document.querySelector(".workspace-dock"),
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

  // The output drawer is a global panel; open it so the rendered rows can be
  // read and captured.
  const outToggle = page.locator(".out-toggle");
  await outToggle.waitFor({ timeout: 30000 });
  if ((await outToggle.getAttribute("aria-expanded")) !== "true") {
    await outToggle.click();
  }
  await page.locator("#output-panel-body").waitFor({ timeout: 30000 });

  const previous = (await rows.count())
    ? (await rows.first().locator(".exp-history-id").innerText()).trim()
    : "";
  await view.getByLabel("seed").fill("7");
  await runButton.click();
  await page.waitForFunction(
    (oldId) => {
      const first = document.querySelector(".exp-history-id")?.textContent?.trim() ?? "";
      return first !== "" && first !== oldId;
    },
    previous,
    { timeout: 30000 },
  );
  const runId = (await rows.first().locator(".exp-history-id").innerText()).trim();

  await page.waitForFunction(
    (id) => {
      const row = [...document.querySelectorAll(".exp-history-row")].find((item) =>
        item.textContent?.includes(id),
      );
      return (
        row &&
        (row.textContent?.includes("已成功") ||
          row.textContent?.includes("失败") ||
          row.textContent?.includes("已取消") ||
          row.textContent?.includes("已中断"))
      );
    },
    runId,
    { timeout: 120000 },
  );
  const terminalRow = await rows.filter({ hasText: runId }).innerText();
  assert.match(terminalRow, /已成功|失败|已取消|已中断/);
  await detail.getByText("clock tail", { exact: true }).waitFor({ timeout: 30000 });
  await page.waitForFunction(
    () => {
      const sources = [...document.querySelectorAll(".out-line .out-source")].map(
        (element) => element.textContent?.trim() ?? "",
      );
      return (
        sources.some((source) => source.startsWith("实验 ·")) &&
        sources.some((source) => source === "stdout")
      );
    },
    null,
    { timeout: 30000 },
  );

  const eventsPath = path.join(process.env.HERON_DATA_DIR, "runs", runId, "events.jsonl");
  const persisted = readFileSync(eventsPath, "utf8")
    .trim()
    .split("\n")
    .map((line) => JSON.parse(line));
  assert.ok(persisted.length >= 3, `expected persisted events, got ${persisted.length}`);
  const lastEvent = persisted.reduce((latest, event) =>
    event.ts > latest.ts ? event : latest,
  );

  const readDrawer = () =>
    page.evaluate(() =>
      [...document.querySelectorAll(".out-line")].map((line) => ({
        time: line.querySelector(".out-time")?.textContent?.trim() ?? "",
        source: line.querySelector(".out-source")?.textContent?.trim() ?? "",
        text: line.querySelector(".out-text")?.textContent?.trim() ?? "",
      })),
    );

  const verify = async (label) => {
    const displayed = await readDrawer();
    const eventRows = displayed.filter((row) => row.source.startsWith("实验 ·"));
    const stdoutRows = displayed.filter((row) => row.source === "stdout");
    assert.equal(
      eventRows.length,
      persisted.length,
      `${label}: expected ${persisted.length} event rows, saw ${eventRows.length}`,
    );
    assert.ok(stdoutRows.length >= 2, `${label}: expected stdout rows, saw ${stdoutRows.length}`);

    for (const event of persisted) {
      const row = eventRows.find((item) => item.text === event.message);
      assert.ok(row, `${label}: drawer is missing event ${event.message}`);
      assert.equal(
        row.time,
        localClock(Math.round(event.ts * 1000)),
        `${label}: event ${event.message} shows the wrong local clock`,
      );
    }

    const lastEventClock = localClock(Math.round(lastEvent.ts * 1000));
    const stdoutClock = stdoutRows.at(-1).time;
    const rawGap = Math.abs(clockToMs(stdoutClock) - clockToMs(lastEventClock));
    // The drawer clock has no date; tolerate a run that crosses midnight.
    const gap = Math.min(rawGap, 86_400_000 - rawGap);
    assert.ok(
      gap <= 1000,
      `${label}: event ${lastEventClock} and stdout ${stdoutClock} differ by ${gap} ms`,
    );

    // A seconds-as-milliseconds value lands in 1970; the real event is now.
    const nowGap = Math.abs(
      Date.now() - Math.round(lastEvent.ts * 1000),
    );
    assert.ok(
      nowGap < 10 * 60 * 1000,
      `${label}: event clock is ${nowGap} ms away from the current time`,
    );

    const duration = (await page.locator(".out-run-time").innerText()).trim();
    assert.ok(
      /^(<1 秒|\d+\.\d 秒|\d+ 分 \d+ 秒)$/.test(duration),
      `${label}: run duration ${duration} is not a seconds-scale value`,
    );

    return {
      viewport: label,
      eventRows: eventRows.map((row) => ({ text: row.text, clock: row.time })),
      stdoutRow: { text: stdoutRows.at(-1).text, clock: stdoutClock },
      eventStdoutGapMs: gap,
      runDuration: duration,
    };
  };

  const at1440 = await verify("1440x900");
  await shot(`${shots}/issue160-event-time-1440.png`);

  await setViewport(960, 640);
  await view.waitFor({ timeout: 30000 });
  await page.locator(".out-toggle").waitFor({ timeout: 30000 });
  const at960 = await verify("960x640");
  await shot(`${shots}/issue160-event-time-960.png`);

  writeFileSync(
    path.join(shots, "issue160-event-time.json"),
    JSON.stringify(
      {
        run_sha: process.env.HERON_E2E_COMMIT ?? null,
        root,
        runId,
        persistedEvents: persisted,
        at1440,
        at960,
      },
      null,
      2,
    ),
  );
  console.log(
    `issue160-event-time: event rows and stdout share the local clock at both sizes (${at1440.eventStdoutGapMs} ms / ${at960.eventStdoutGapMs} ms)`,
  );
}
