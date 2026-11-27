import assert from "node:assert/strict";

const MARKER = "HERON-PLAYWRIGHT-OK";
const MODEL = process.env.HERON_E2E_MODEL ?? "opencode/deepseek-v4.1-flash";

export default async function run({
  evaluate,
  waitFor,
  clickSelector,
  pressKey,
  sleep,
  shot,
}) {
  const setField = (selector, value) =>
    evaluate(`(() => {
      const element = document.querySelector(${JSON.stringify(selector)});
      if (!element) return false;
      const proto = element.tagName === "TEXTAREA" ? HTMLTextAreaElement.prototype
        : element.tagName === "SELECT" ? HTMLSelectElement.prototype
        : HTMLInputElement.prototype;
      Object.getOwnPropertyDescriptor(proto, "value").set.call(element, ${JSON.stringify(value)});
      element.dispatchEvent(new Event(element.tagName === "SELECT" ? "change" : "input", { bubbles: true }));
      return true;
    })()`);

  await waitFor(
    'document.querySelector(".start-screen .recent-row") || document.querySelector(".workspace-dock")',
    30000,
  );
  if (await evaluate('!!document.querySelector(".start-screen")')) {
    const opened = await evaluate(
      '(() => { const row = document.querySelector(".recent-row"); if (!row) return false; row.click(); return true; })()',
    );
    assert.ok(opened, "no recent project to open");
  }
  await waitFor('!!document.querySelector(".agent-panel")', 30000);
  await sleep(800);

  await clickSelector('.agent-panel [aria-label="Agent 设置"]');
  await waitFor('!!document.querySelector(".agent-settings")', 8000);
  await sleep(300);

  const runtimes = await evaluate(
    '[...document.querySelectorAll(".agent-settings select option")].map((el) => el.value)',
  );
  assert.ok(runtimes.includes("acp"), "runtime selector is missing the generic ACP entry");
  for (const expected of ["gemini", "qwen", "copilot", "goose", "droid", "cline", "cursor"]) {
    assert.ok(runtimes.includes(expected), `runtime selector is missing ${expected}`);
  }

  const opencode =
    (await evaluate(
      '[...document.querySelectorAll(".detected-agent")].find((el) => el.querySelector(".detected-command")?.innerText.trim() === "opencode")?.querySelector(".detected-path")?.innerText.trim() ?? null',
    )) ?? process.env.HERON_E2E_OPENCODE;
  assert.ok(
    opencode,
    "OpenCode was not detected; set HERON_E2E_OPENCODE to its executable path",
  );

  await setField(".agent-settings select", "opencode");
  await setField('.agent-settings input[type="text"]:not([list])', opencode);
  await setField(".agent-settings textarea", "");
  await clickSelector(".model-field .secondary-button");
  await waitFor(
    '(() => { const state = document.querySelector(".model-field")?.getAttribute("data-models-state"); return state === "ready" || state === "error"; })()',
    60000,
  );
  const models = await evaluate(
    '[...document.querySelectorAll("#agent-model-options option")].map((el) => ({ id: el.value, current: el.dataset.current === "true" }))',
  );
  assert.ok(models.length > 0, "OpenCode did not return a model list");
  assert.ok(
    models.some((item) => item.id === MODEL),
    `OpenCode did not list ${MODEL}`,
  );
  await setField('.agent-settings input[list="agent-model-options"]', MODEL);

  await clickSelector(".agent-settings .primary-button");
  await waitFor('!document.querySelector(".agent-settings")', 10000);
  await sleep(500);
  assert.equal(
    await evaluate('document.querySelector(".agent-status")?.innerText.trim()'),
    "已配置",
  );
  assert.ok(
    (
      await evaluate(
        'document.querySelector(".agent-model-name")?.innerText ?? ""',
      )
    ).includes(MODEL),
    "composer note does not show the selected model",
  );

  if (await evaluate('!!document.querySelector(\'.agent-panel [aria-label="清空对话"]\')')) {
    await clickSelector('.agent-panel [aria-label="清空对话"]');
    await sleep(300);
  }
  const prompt = `请只回复：${MARKER}。不要解释，不要使用任何工具，不要读取文件。`;
  await setField(".agent-prompt-textarea", prompt);
  await evaluate('document.querySelector(".agent-prompt-textarea")?.focus()');
  await sleep(200);
  await pressKey("Enter");

  const started = Date.now();
  let finished = false;
  while (Date.now() - started < 180000) {
    const running = await evaluate(
      '!!document.querySelector(".agent-prompt .secondary-button")',
    );
    if (!running) {
      finished = true;
      break;
    }
    await sleep(400);
  }
  assert.ok(finished, "the OpenCode turn did not finish in time");

  const state = await evaluate(`(() => {
    const agent = [...document.querySelectorAll(".agent-message.is-agent")];
    const last = agent[agent.length - 1];
    return {
      status: document.querySelector(".agent-status")?.innerText.trim() ?? null,
      statusClass: document.querySelector(".agent-status")?.className ?? null,
      text: last?.querySelector(".agent-markdown")?.innerText.trim() ?? "",
      tools: [...document.querySelectorAll(".agent-tool")].map((el) => el.innerText.trim().replace(/\\s+/g, " ")),
      failure: document.querySelector(".agent-failure")?.innerText.trim() ?? null,
    };
  })()`);

  assert.equal(state.status, "已连接");
  assert.ok(state.text.includes(MARKER), `reply did not contain ${MARKER}: ${state.text}`);
  assert.deepEqual(state.tools, [], "the turn produced a tool card");

  const shots = process.env.HERON_E2E_SHOTS;
  if (shots) {
    await shot(`${shots}/agent-smoke.png`);
  }

  console.log(
    "PLAYWRIGHT-E2E:" +
      JSON.stringify(
        {
          runtimes,
          opencode,
          model: MODEL,
          modelCount: models.length,
          state: { ...state, text: state.text.slice(0, 200) },
        },
        null,
        2,
      ),
  );
}
