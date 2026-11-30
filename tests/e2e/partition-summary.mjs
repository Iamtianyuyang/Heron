import assert from "node:assert/strict";

const SUMMARY = ".agent-message .partition-summary";
const REPLY_SUMMARY = ".agent-message.is-agent .partition-summary";
const REPLY_DETAILS = ".agent-message.is-agent .partition-details";
const DETAILS = ".agent-message .partition-details, .user-message .partition-details";

/**
 * Verifies the AI partition conversation in the Agent panel: the request and
 * the reply show a short summary, both raw texts stay closed until asked for,
 * and a failed or successful reply keeps its raw text. The agent is whichever
 * one the isolated desktop has configured; the check does not depend on a
 * particular model's answer, only on the transcript the app records.
 */
export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1", "Use an isolated project and application data directory");
  const workspace = page.locator(".unified-workspace");
  const recent = page.locator(".start-screen .recent-row").first();
  await recent.or(workspace).waitFor({ timeout: 30000 });
  if (await recent.isVisible()) await recent.click();

  const theoryMode = page.getByRole("button", { name: "理论", exact: true });
  if ((await theoryMode.getAttribute("aria-pressed")) !== "true") await theoryMode.click();
  await page.locator("#unified-theory-pane").waitFor({ timeout: 30000 });

  const toggle = page.getByRole("button", { name: "显示或隐藏 Coding Agent" });
  const composer = page.locator(".agent-prompt-textarea");
  const ensureAgent = async () => {
    if (!(await composer.isVisible())) await toggle.click();
    await composer.waitFor({ timeout: 15000 });
  };

  const closeDrafts = async () => {
    const close = page.locator("#unified-theory-pane").getByRole("button", { name: "关闭", exact: true });
    if (await close.count()) await close.first().click();
  };

  const shots = process.env.HERON_E2E_SHOTS;
  await ensureAgent();
  const before = await page.locator(REPLY_SUMMARY).count();
  await closeDrafts();
  await page.getByRole("button", { name: "AI 分区", exact: true }).click();
  await page.locator(`${REPLY_SUMMARY}:not(:has-text("正在生成"))`).nth(before)
    .waitFor({ timeout: 240000 });

  const transcript = () =>
    page.evaluate(({ summary, replySummary, details }) => ({
      summaries: [...document.querySelectorAll(summary)].map((element) => element.textContent.trim()),
      replies: [...document.querySelectorAll(replySummary)].map((element) => element.textContent.trim()),
      details: [...document.querySelectorAll(details)].map((element) => ({
        open: element.open,
        summary: element.querySelector("summary")?.textContent?.trim() ?? "",
        text: element.querySelector("pre")?.textContent ?? "",
      })),
    }), { summary: SUMMARY, replySummary: REPLY_SUMMARY, details: DETAILS });

  let state = await transcript();
  const request = state.details.at(-2);
  const reply = state.details.at(-1);
  assert.ok(state.summaries.includes("AI 分区请求"), "The request must show a partition summary");
  assert.ok(
    state.replies.some((text) => /已生成 \d+ 个分区草稿|未能生成可用草稿/.test(text)),
    `The reply must show a success or failure summary, saw ${JSON.stringify(state.replies)}`,
  );
  assert.ok(request && request.text.includes("你在协助用户把一篇论文划分成可对齐源码的语义区域"),
    "The raw partition prompt must be kept in the transcript");
  assert.ok(reply && reply.text.length > 0, "The raw partition reply must be kept, parsed or not");
  assert.equal(request.open, false, "The raw prompt must stay closed until the user asks for it");
  assert.equal(reply.open, false, "The raw response must stay closed until the user asks for it");

  for (const width of [1440, 960]) {
    await setViewport(width, 900);
    await ensureAgent();
    const closed = page.locator(REPLY_DETAILS).last();
    await closed.scrollIntoViewIfNeeded();
    const overflow = await closed.evaluate((element) => ({
      page: [document.documentElement.clientWidth, document.documentElement.scrollWidth],
      details: [element.clientWidth, element.scrollWidth],
    }));
    assert.equal(overflow.page[1], overflow.page[0], `The page must not scroll horizontally at ${width}px`);
    assert.ok(overflow.details[1] <= overflow.details[0] + 1, `The closed raw details must fit ${width}px`);
    if (shots) await shot(`${shots}/partition-summary-${width}.png`);
  }

  const last = page.locator(REPLY_DETAILS).last();
  await last.locator("summary").click();
  assert.equal(await last.evaluate((element) => element.open), true,
    "The raw response must open when its summary is clicked");
  assert.ok((await last.locator("pre").textContent()).trim().length > 0,
    "The opened raw response must show the recorded text");
}
