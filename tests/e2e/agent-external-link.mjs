import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import path from "node:path";

export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1", "Use isolated application data and a disposable project");
  const endpoint = "http://127.0.0.1:8765/clicked";
  let requested = false;
  const server = createServer((request, response) => {
    if (request.method === "GET" && request.url === "/clicked") requested = true;
    response.writeHead(200, { "content-type": "text/plain" });
    response.end("Heron agent external link verification");
  });
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(8765, "127.0.0.1", resolve);
  });
  try {
    const config = JSON.parse(readFileSync(path.join(process.env.HERON_DATA_DIR, "config.json"), "utf8"));
    const root = config.recent_projects[0].root;
    const storageKey = `heron.agent.history.v1:${root}`;
    const text = "[click me](http://127.0.0.1:8765/clicked)";
    const history = JSON.stringify([
      { id: 1, role: "agent", text, blocks: [{ type: "text", text }] },
    ]);

    await setViewport(1440, 900);
    const recent = page.locator(".start-screen .recent-row").filter({ hasText: root });
    // A reused window may still show a project; close it through its own menu
    // and reload so the seeded history is read when the project reopens.
    if (!(await recent.count())) {
      const switcher = page.locator("#project-switcher-button");
      if (await switcher.count()) {
        await switcher.click();
        await page.getByRole("menuitem", { name: "关闭项目" }).click();
      }
      await page.reload({ waitUntil: "domcontentloaded" });
    }
    await recent.waitFor({ timeout: 30000 });
    await page.evaluate(({ storageKey, history }) => {
      localStorage.setItem(storageKey, history);
    }, { storageKey, history });
    await recent.click();
    // The AppBar exists on the start screen too; wait for the workspace before
    // toggling, otherwise the click can land before WorkspaceView is mounted.
    await page.locator(".unified-workspace").waitFor({ timeout: 30000 });

    const link = page.getByRole("link", { name: "click me", exact: true });
    if (!(await link.isVisible())) {
      const toggle = page.getByRole("button", { name: "显示或隐藏 Coding Agent" });
      await toggle.waitFor({ timeout: 30000 });
      await toggle.click();
    }
    await link.waitFor({ timeout: 30000 });

    const webviewRequests = [];
    page.on("request", (request) => {
      if (request.url() === endpoint) webviewRequests.push(request.url());
    });
    await page.evaluate((href) => {
      window.__heronAgentExternalDefaultPrevented = null;
      document.addEventListener("click", (event) => {
        if (event.target.closest("a")?.href === href) {
          window.__heronAgentExternalDefaultPrevented = event.defaultPrevented;
        }
      });
    }, endpoint);
    const before = page.url();
    const pagesBefore = page.context().pages().length;
    assert.equal(requested, false, "fixture received a request before the click");
    await link.click();
    const deadline = Date.now() + 15000;
    while (!requested && Date.now() < deadline) {
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
    assert.equal(await page.evaluate(() => window.__heronAgentExternalDefaultPrevented), true, "agent link click was not prevented");
    assert.equal(page.url(), before, "agent link navigated the Tauri page");
    assert.equal(await page.locator(".unified-workspace").isVisible(), true, "workspace disappeared after the agent link click");
    assert.deepEqual(webviewRequests, [], "the WebView made the fixture request");
    if (process.env.HERON_E2E_SHOTS) {
      await shot(path.join(process.env.HERON_E2E_SHOTS, "agent-external-link.png"));
    }
    assert.equal(page.context().pages().length, pagesBefore, "agent link opened a new WebView page");
    assert.equal(requested, true, "the fixture did not receive a request from the system browser");
    console.log("agent-external-link: the system browser requested the fixture, Heron stayed in the workspace, and no new WebView page opened");
  } finally {
    // The system browser may keep its page connection alive; close those
    // sockets so server.close() resolves instead of hanging the scenario.
    server.closeAllConnections();
    await new Promise((resolve) => server.close(resolve));
  }
}
