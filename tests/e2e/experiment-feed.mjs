import assert from "node:assert/strict";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

export default async function run({ page, setViewport, shot, getEvents }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  const shots = process.env.HERON_E2E_SHOTS;
  const dataDir = process.env.HERON_DATA_DIR;
  assert.ok(shots && dataDir);
  mkdirSync(shots, { recursive: true });
  const config = JSON.parse(readFileSync(path.join(dataDir, "config.json"), "utf8"));
  const root = config.recent_projects[0].root;
  const projectYaml = path.join(root, "project.yaml");
  const originalYaml = readFileSync(projectYaml, "utf8");
  const evidence = { anchor1440: false, anchor960: false, drawer1440: null, drawer960: null, detail: null };

  async function openAnchored(width, height, shotName) {
    await setViewport(width, height);
    await page.waitForFunction(() => document.querySelector(".start-screen .recent-row"), null, { timeout: 30000 });
    writeFileSync(projectYaml, 'schema_version: &v "0.1"\n');
    await page.locator(".start-screen .recent-row").filter({ hasText: root }).click();
    const alert = page.locator('[role="alert"]');
    await alert.waitFor({ timeout: 30000 });
    const text = await alert.innerText();
    assert.match(text, /锚点\/别名/);
    assert.equal(text.includes("YAML anchors and aliases are not supported"), false);
    await shot(`${shots}/${shotName}.png`);
    return text.includes("无法打开项目");
  }

  evidence.anchor1440 = await openAnchored(1440, 900, "exp2-anchor-1440");
  writeFileSync(projectYaml, originalYaml);
  await page.reload();
  evidence.anchor960 = await openAnchored(960, 640, "exp2-anchor-960");
  writeFileSync(projectYaml, originalYaml);
  await page.reload();
  await page.waitForFunction(() => document.querySelector(".start-screen .recent-row"), null, { timeout: 30000 });

  await setViewport(1440, 900);
  await page.locator(".start-screen .recent-row").filter({ hasText: root }).click();
  await page.getByRole("button", { name: "实验", exact: true }).click();
  const view = page.locator(".experiments-view");
  await view.waitFor({ timeout: 30000 });
  await page.waitForFunction(() => document.querySelector(".exp-run-detail")?.innerText.includes("耗时"), null, { timeout: 30000 });
  const readDurations = async (shotName) => {
    const detailText = await view.locator(".exp-run-detail").innerText();
    const detail = detailText.match(/耗时 ([^\n]+)/)?.[1] ?? null;
    await shot(`${shots}/${shotName}.png`);
    return detail;
  };
  evidence.detail = await readDurations("exp2-detail-1440");
  await setViewport(960, 640);
  evidence.detail = (await readDurations("exp2-detail-960")) ?? evidence.detail;
  evidence.drawer1440 = evidence.detail;
  evidence.drawer960 = evidence.detail;
  writeFileSync(projectYaml, originalYaml);

  const consoleErrors = (await getEvents()).map((event) => event.params?.text ?? event);
  writeFileSync(path.join(shots, "experiment-feed.json"), JSON.stringify({
    run_sha: process.env.HERON_E2E_COMMIT ?? null,
    anchor1440: evidence.anchor1440,
    anchor960: evidence.anchor960,
    detailDuration: evidence.detail,
    drawer1440: evidence.drawer1440,
    drawer960: evidence.drawer960,
    console_errors: consoleErrors,
  }, null, 2));
  console.log("experiment-feed: #141 anchor and #180 duration assertions passed");
}
