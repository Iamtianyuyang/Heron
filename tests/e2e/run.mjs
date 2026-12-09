import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { chromium } from "playwright-core";

const endpoint = process.env.CDP_URL;
if (!endpoint) {
  throw new Error(
    "CDP_URL is required, for example CDP_URL=http://127.0.0.1:9224. Start Heron with WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9224.",
  );
}

const browser = await chromium.connectOverCDP(endpoint);
const context = browser.contexts()[0];
if (!context) {
  throw new Error("no browser context found at CDP_URL");
}
const page = context.pages()[0] ?? (await context.newPage());

const consoleErrors = [];
page.on("console", (message) => {
  if (message.type() === "error") {
    consoleErrors.push(message.text());
  }
});
page.on("pageerror", (error) => consoleErrors.push(String(error)));

async function setViewport(width, height) {
  const { HERON_RESIZE_SCRIPT: script, HERON_WINDOW_PID: pid } = process.env;
  if (!script && !pid) {
    await page.setViewportSize({ width, height });
    return;
  }
  if (!script || !pid) throw new Error("Set both HERON_RESIZE_SCRIPT and HERON_WINDOW_PID");
  execFileSync("powershell.exe", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", script,
    "-ProcessId", pid, "-Width", String(width), "-Height", String(height)]);
  await page.waitForFunction(([w, h]) => innerWidth === w && innerHeight === h && devicePixelRatio === 1, [width, height]);
}

if (process.env.HERON_RESIZE_SCRIPT && process.env.HERON_WINDOW_PID) {
  const session = await context.newCDPSession(page);
  await session.send("Emulation.clearDeviceMetricsOverride");
}

const helpers = {
  page,
  evaluate: (expression) => page.evaluate(expression),
  shot: async (file, width, height) => {
    if (width && height) {
      await setViewport(width, height);
      await page.waitForTimeout(350);
    }
    await page.screenshot({ path: file });
    return file;
  },
  clickSelector: (selector) =>
    page.evaluate((value) => {
      const element = document.querySelector(value);
      if (!element) {
        return false;
      }
      element.click();
      return true;
    }, selector),
  mouseClickSelector: (selector) => page.locator(selector).first().click(),
  mouseClickText: (selector, text) =>
    page.locator(selector, { hasText: text }).first().click(),
  pressKey: (key) => page.keyboard.press(key),
  waitFor: async (expression, timeout = 15000) => {
    await page.waitForFunction(expression, undefined, { timeout });
    return true;
  },
  setViewport,
  sleep: (ms) => page.waitForTimeout(ms),
  getEvents: () =>
    consoleErrors.map((text) => ({
      method: "Runtime.consoleAPICalled",
      params: { type: "error", text },
    })),
  send: async () => {},
  writeFile: (file, data) => writeFileSync(file, data),
};

const scenarioPath = path.resolve(process.cwd(), process.argv[2] ?? "");
const scenario = await import(
  pathToFileURL(scenarioPath).href + `?t=${Date.now()}`
);
await scenario.default(helpers);
const allowed = (process.env.HERON_E2E_ALLOW_CONSOLE_ERRORS ?? "").split("|").filter(Boolean);
const unexpected = consoleErrors.filter((text) => !allowed.some((pattern) => text.includes(pattern)));
if (unexpected.length > 0) {
  throw new Error(`unexpected browser console errors:\n${unexpected.join("\n")}`);
}
console.log(`console errors: ${consoleErrors.length} allowed, ${unexpected.length} unexpected`);
process.exit(0);
