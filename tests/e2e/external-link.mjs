import assert from "node:assert/strict";
import { createServer } from "node:http";

export default async function run({ page, setViewport, shot }) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1", "Use isolated application data and a disposable project");
  const endpoint = "http://127.0.0.1:8765/clicked";
  let requested = false;
  const server = createServer((request, response) => {
    if (request.method === "GET" && request.url === "/clicked") requested = true;
    response.writeHead(200, { "content-type": "text/plain" });
    response.end("Heron external link verification");
  });
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(8765, "127.0.0.1", resolve);
  });
  try {
    await setViewport(1440, 900);
    const recent = page.locator(".start-screen .recent-row").first();
    const workspace = page.locator(".unified-workspace");
    await recent.or(workspace).waitFor({ timeout: 30000 });
    if (await recent.isVisible()) await recent.click();
    const link = page.getByRole("link", { name: "external-audit", exact: true });
    await link.waitFor({ timeout: 30000 });
    assert.equal(await link.getAttribute("href"), endpoint);

    const webviewRequests = [];
    page.on("request", (request) => {
      if (request.url() === endpoint) webviewRequests.push(request.url());
    });
    await page.evaluate((href) => {
      window.__heronExternalDefaultPrevented = null;
      document.addEventListener("click", (event) => {
        if (event.target.closest("a")?.href === href) {
          window.__heronExternalDefaultPrevented = event.defaultPrevented;
        }
      });
    }, endpoint);
    const before = page.url();
    assert.equal(requested, false, "fixture received a request before the click");
    await link.click();
    const deadline = Date.now() + 15000;
    while (!requested && Date.now() < deadline) {
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
    assert.equal(await page.evaluate(() => window.__heronExternalDefaultPrevented), true, "external click was not prevented");
    assert.equal(page.url(), before, "external click navigated the Tauri page");
    assert.equal(await workspace.isVisible(), true, "workspace disappeared after external click");
    assert.deepEqual(webviewRequests, [], "the WebView made the fixture request");
    if (process.env.HERON_E2E_SHOTS) {
      await shot(`${process.env.HERON_E2E_SHOTS}/external-link.png`);
    }
    assert.equal(requested, true, "the fixture did not receive a request from the system browser");
    console.log("external-link: browser requested the fixture and Heron stayed in the workspace");
  } finally {
    await new Promise((resolve) => server.close(resolve));
  }
}
