import { remote } from "webdriverio";
import { resolve } from "node:path";

const application = process.env.HERON_E2E_APPLICATION ?? "target/debug/heron-desktop.exe";

const browser = await remote({
  hostname: "127.0.0.1",
  port: 4444,
  logLevel: "error",
  capabilities: {
    browserName: "wry",
    "tauri:options": { application },
  },
});

try {
  const module = await browser.$("button.item:not(.symbol)");
  await module.waitForDisplayed({ timeout: 20000 });
  if (!(await module.getText()).includes("二维声波正演")) {
    throw new Error(`unexpected module list: ${await module.getText()}`);
  }

  const symbols = await browser.$$("button.symbol");
  const symbol = symbols[0];
  await symbol.waitForDisplayed({ timeout: 20000 });
  if (!(await symbol.getText()).includes("laplacian_2d")) {
    throw new Error(`unexpected symbol list: ${await symbol.getText()}`);
  }

  const sourceTab = await browser.$('//button[normalize-space()="源码"]');
  await sourceTab.click();
  const editor = await browser.$(".monaco-editor");
  await editor.waitForDisplayed({ timeout: 20000 });

  const theoryTab = await browser.$('//button[normalize-space()="理论"]');
  await theoryTab.click();
  const theory = await browser.$("article.theory");
  await theory.waitForDisplayed({ timeout: 20000 });
  if (!(await theory.getText()).includes("Two-dimensional acoustic wave")) {
    throw new Error("theory document did not render");
  }
  if (!(await browser.execute(() => document.querySelectorAll(".katex").length > 0))) {
    throw new Error("theory formulas did not render");
  }
  const inspector = await browser.$(".inspector");
  if (!(await inspector.getText()).includes("验证证据") || !(await inspector.getText()).includes("模块假设")) {
    throw new Error("inspector evidence sections did not render");
  }

  const experimentTab = await browser.$('//button[normalize-space()="实验"]');
  await experimentTab.click();
  const runButton = await browser.$('//button[normalize-space()="运行实验"]');
  await runButton.waitForDisplayed({ timeout: 20000 });
  if (!(await (await browser.$(".form-grid")).getText()).includes("m/s")) {
    throw new Error("parameter units were not displayed");
  }

  const dtInput = await browser.$(
    '//label[.//span[starts-with(normalize-space(.), "dt")]]//input',
  );
  await dtInput.setValue("1");
  await runButton.click();
  await browser.waitUntil(
    async () =>
      browser.execute(() =>
        Array.from(document.querySelectorAll('[role="alert"]')).some((element) =>
          element.textContent?.includes("CFL"),
        ),
      ),
    { timeout: 20000, timeoutMsg: "invalid parameters were not rejected" },
  );
  await dtInput.setValue("0.001");
  await runButton.click();
  await browser.waitUntil(
    async () => (await runButton.isEnabled()) === true,
    { timeout: 20000 },
  );

  const status = await browser.$(".run-actions .muted");
  await browser.waitUntil(
    async () => (await status.getText()).includes("执行：succeeded") && (await status.getText()).includes("验证：passed"),
    { timeout: 120000, timeoutMsg: `run did not finish: ${await status.getText()}` },
  );

  const preview = await browser.$("img.preview");
  await preview.waitForDisplayed({ timeout: 20000 });

  const history = await browser.$$(".history-item");
  if (history.length === 0) {
    throw new Error("history did not record the run");
  }

  const statusText = await status.getText();
  const symbolText = await symbol.getText();
  const paperButton = await browser.$('//button[normalize-space()="论文案例"]');
  await paperButton.click();
  const paperTitle = await browser.$(".paper-title");
  await paperTitle.waitForDisplayed({ timeout: 20000 });
  if (!(await paperTitle.getText()).includes("ConvStencil")) {
    throw new Error(`unexpected paper title: ${await paperTitle.getText()}`);
  }
  await browser.waitUntil(
    async () =>
      browser.execute(() => document.querySelectorAll(".paper-code button.link").length > 0),
    { timeout: 20000, timeoutMsg: "paper code links did not render" },
  );
  await browser.execute(() => {
    const button = document.querySelector(".paper-code button.link");
    if (button instanceof HTMLElement) button.click();
  });
  const paperSource = await browser.$(".paper-source");
  await paperSource.waitForDisplayed({ timeout: 20000 });
  if (!(await paperSource.getText()).includes("lookup_table")) {
    throw new Error("paper source snippet did not load");
  }

  const paperTitleText = await paperTitle.getText();
  const agentButton = await browser.$('//button[normalize-space()="Agent"]');
  await agentButton.click();
  const agentPrompt = await browser.$("textarea.agent-prompt");
  await agentPrompt.waitForDisplayed({ timeout: 20000 });

  if (process.env.HERON_E2E_AGENT_PYTHON) {
    await (await browser.$('//button[normalize-space()="设置"]')).click();
    const agentProgram = await browser.$('.settings section:nth-of-type(2) input');
    await agentProgram.waitForDisplayed({ timeout: 20000 });
    const agentArgs = await browser.$('textarea.agent-args');
    await agentProgram.setValue(process.env.HERON_E2E_AGENT_PYTHON);
    await agentArgs.setValue(resolve('crates/heron-agent/tests/fixtures/fake_acp_agent.py'));
    await browser.waitUntil(async () => (await agentProgram.getValue()) === process.env.HERON_E2E_AGENT_PYTHON);
    await browser.waitUntil(async () => (await agentArgs.getValue()).includes('fake_acp_agent.py'));
    await (await browser.$('//button[normalize-space()="保存"]')).click();
    await browser.waitUntil(
      async () => (await browser.$('.settings')).getText().then((text) => text.includes('已保存')),
      { timeout: 20000, timeoutMsg: 'settings were not saved' },
    );
    await (await browser.$('//button[normalize-space()="Agent"]')).click();
    await agentPrompt.setValue('ask permission');
    const acpButton = await browser.$('//button[normalize-space()="ACP 会话"]');
    await acpButton.click();
    const permissionCard = await browser.$('.permission-card');
    await permissionCard.waitForDisplayed({ timeout: 20000 });
    if (!(await permissionCard.getText()).includes('Edit numerics.py')) {
      throw new Error('permission request title was not displayed');
    }
    await (await browser.$('//button[normalize-space()="Allow once"]')).click();
    await browser.waitUntil(
      async () =>
        browser.execute(() =>
          (document.querySelector('.agent-output')?.textContent ?? '').includes('permission: allow_once'),
        ).then(Boolean),
      { timeout: 20000, timeoutMsg: 'permission decision was not delivered' },
    );
    await browser.waitUntil(
      async () => (await browser.$('.agent-change')).getText().then((text) => text.includes('numerics.py')),
      { timeout: 20000, timeoutMsg: 'code change was not displayed' },
    );
    await browser.waitUntil(async () => (await acpButton.isEnabled()) === true, { timeout: 20000 });
    await agentPrompt.setValue('wait for cancel');
    await acpButton.click();
    const cancel = await browser.$('//button[normalize-space()="取消 ACP 会话"]');
    await cancel.waitForEnabled({ timeout: 20000 });
    await (await browser.$('//button[normalize-space()="设置"]')).click();
    await (await browser.$('//button[normalize-space()="Agent"]')).click();
    await cancel.click();
    await browser.waitUntil(async () => (await browser.$('.agent')).getText().then((text) => text.includes('Cancelled')), { timeout: 20000 });
  }

  if (process.env.HERON_E2E_LOCAL_AGENT) {
    const config = JSON.parse(process.env.HERON_E2E_LOCAL_AGENT);
    await (await browser.$('//button[normalize-space()="设置"]')).click();
    const agentProgram = await browser.$('.settings section:nth-of-type(2) input');
    await agentProgram.waitForDisplayed({ timeout: 20000 });
    const agentArgs = await browser.$('textarea.agent-args');
    await agentProgram.setValue(config.program);
    await agentArgs.setValue(config.args.join('\n'));
    await browser.waitUntil(async () => (await agentArgs.getValue()) === config.args.join('\n'));
    await (await browser.$('//button[normalize-space()="保存"]')).click();
    await browser.waitUntil(
      async () => (await browser.$('.settings')).getText().then((text) => text.includes('已保存')),
      { timeout: 20000, timeoutMsg: 'local agent settings were not saved' },
    );
    await (await browser.$('//button[normalize-space()="Agent"]')).click();
    await agentPrompt.setValue('Reply with HERON_OK only. Do not use tools.');
    await (await browser.$('//button[normalize-space()="单次 CLI"]')).click();
    await browser.waitUntil(
      async () => browser.execute(() => document.querySelector('.agent-output')?.textContent?.includes('HERON_OK') ?? false),
      { timeout: 120000, timeoutMsg: 'local agent did not return HERON_OK' },
    );
  }

  console.log("E2E OK:", symbolText, "|", statusText, "|", paperTitleText);
} finally {
  await browser.deleteSession();
}
