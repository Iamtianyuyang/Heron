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

const helpers = {
  page,
  evaluate: (expression) => page.evaluate(expression),
  shot: async (file, width, height) => {
    if (width && height) {
      await page.setViewportSize({ width, height });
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
  setViewport: (width, height) => page.setViewportSize({ width, height }),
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
process.exit(0);
