import assert from "node:assert/strict";

const MARKER = "HERON-PLAYWRIGHT-OK";

export default async function run({
  evaluate,
  waitFor,
  clickSelector,
  pressKey,
  sleep,
  shot,
}) {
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
  assert.ok(!runtimes.includes("acp"), "runtime selector still offers the generic acp entry");

  const codex =
    (await evaluate(
      '[...document.querySelectorAll(".detected-agent")].find((el) => el.querySelector(".detected-command")?.innerText.trim() === "codex")?.querySelector(".detected-path")?.innerText.trim() ?? null',
    )) ?? process.env.HERON_E2E_CODEX;
  assert.ok(codex, "Codex was not detected; set HERON_E2E_CODEX to its executable path");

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

  await setField(".agent-settings select", "codex-app-server");
  await setField('.agent-settings input[type="text"]', codex);
  await setField(".agent-settings textarea", "");
  await clickSelector(".agent-settings .primary-button");
  await waitFor('!document.querySelector(".agent-settings")', 10000);
  await sleep(500);
  assert.equal(
    await evaluate('document.querySelector(".agent-status")?.innerText.trim()'),
    "已配置",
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
  assert.ok(finished, "the Codex turn did not finish in time");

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
      JSON.stringify({ runtimes, codex, state: { ...state, text: state.text.slice(0, 200) } }, null, 2),
  );
}
