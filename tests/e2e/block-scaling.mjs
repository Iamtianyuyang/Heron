import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { seed } from "./research-resume.mjs";
import { checkReadingMetrics } from "./reading-metrics.mjs";

// The paper bitmap uses device pixels. Rectangles, pointer events and the
// SVG route use logical pixels throughout a move between scaled displays.
export default async function run({ page, setViewport, sleep }) {
  const { root, source } = seed();
  const files = [path.join(root, "papers/ddpm.pdf"), source];
  const before = files.map(file => readFileSync(file));
  const links = () => readFileSync(path.join(root, "theory/links.yaml"), "utf8").replaceAll("\r\n","\n");
  const q = selector => page.locator(selector);
  const parent = q(".region-frame.is-theory[data-region-id=reg_sampling]");
  const paper = q('.region-frame.is-theory[data-region-id^="paper_"]');
  const code = q('.region-frame.is-code[data-link-id^="wire_"]');
  const pathEl = q('.unified-connectors path[data-link-id^="wire_"]');
  const row = q(".index-card").filter({ hasText: "步骤 2–4" });
  const line = text => q(".source-editor-root .view-line").filter({hasText:text}).first();
  const point = async (locator, x=.5, y=.5) => {
    await locator.waitFor();
    const box = await locator.boundingBox();
    return [box.x + x * box.width, box.y + y * box.height];
  };
  const drag = async (start, end) => {
    await page.mouse.move(...start);
    await page.mouse.down();
    await page.mouse.move(...end,{steps:14});
    await page.mouse.up();
    await sleep(350);
  };
  page.setDefaultTimeout(11000);
  await setViewport(1920,1080);
  await q(".recent-row").first().click();
  await q(".reading-desk").waitFor();
  if (!await q(".index-card").filter({hasText:"反向采样"}).count()) {
    await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
  }
  const ready = () => q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
  await ready();
  await q(".index-card").filter({hasText:"反向采样"}).first().click();
  await parent.waitFor();
  await line("img_final = tf.while_loop(").waitFor();
  const session = await page.context().newCDPSession(page);
  const scale = async (width, height, factor) => {
    await session.send("Emulation.setDeviceMetricsOverride", {
      width, height, deviceScaleFactor:factor, mobile:false,
    });
    await page.waitForFunction(([w,h,d]) => innerWidth===w && innerHeight===h &&
      Math.abs(devicePixelRatio-d)<.001,[width,height,factor]);
    await sleep(620);
    await ready();
  };
  const measure = async (width,height,factor) => {
    await pathEl.waitFor();
    await page.mouse.move(6,118);
    await sleep(380);
    const result = await pathEl.evaluate(curve => {
      const rect = selector => document.querySelector(selector).getBoundingClientRect();
      const start = rect('.is-theory[data-region-id^="paper_"] .region-frame-tab');
      const end = rect('.is-code[data-link-id^="wire_"] .region-frame-tab');
      const distance = (along,port) => {
        const p = curve.getPointAtLength(along).matrixTransform(curve.getScreenCTM());
        return Math.hypot(p.x-port.left-port.width/2, p.y-port.top-port.height/2);
      };
      const outer = rect(".region-frame.is-theory[data-region-id=reg_sampling]");
      const inner = rect('.region-frame.is-theory[data-region-id^="paper_"]');
      const editor = rect('.region-frame.is-code[data-link-id^="wire_"]');
      return {
        gaps:[distance(0,start),distance(curve.getTotalLength(),end)],
        inside:inner.top>=outer.top-1 && inner.bottom<=outer.bottom+1 &&
          inner.left>=outer.left-1 && inner.right<=outer.right+1,
        visible:Math.min(inner.top,editor.top)>0 && Math.max(inner.bottom,editor.bottom)<innerHeight,
        selected:curve.classList.contains("is-current"),
      };
    });
    console.log("Scaled selection",width,height,factor,result);
    assert.ok(result.visible && result.inside && result.selected);
    assert.ok(result.gaps.every(px=>px < 1.25));
    await checkReadingMetrics(page);
    const {data} = await session.send("Page.captureScreenshot",{format:"png"});
    const png = Buffer.from(data,"base64");
    assert.deepEqual([png.readUInt32BE(16),png.readUInt32BE(20)],[width*factor,height*factor]);
    writeFileSync(path.join(process.env.HERON_E2E_SHOTS,"scaled-"+width+"-"+factor*100+".png"),png);
  };
  try {
    await scale(1536,864,1.25);
    await q("[data-tool=draw]").click();
    await drag(await point(parent,.04,.41),await point(parent,.95,.746));
    await paper.waitFor();
    await row.waitFor();
    assert.match(links(),/parent_id: reg_sampling/);
    await drag(await point(line("img_final = tf.while_loop("),.04),
      await point(line("self.p_sample(denoise_fn="),.58));
    const loose=q(".region-frame.is-code.is-loose.is-picked");
    await loose.waitFor();
    assert.match(links(),/start: 197\n\s+end: 201/);
    await drag(await point(paper.locator(".region-frame-tab")),await point(loose,.4));
    await code.waitFor();
    await page.keyboard.press("Escape");
    const saved = links();
    const id = await code.getAttribute("data-link-id");
    assert.equal(await paper.getAttribute("data-region-id"),await code.getAttribute("data-region-id"));
    await measure(1536,864,1.25);
    for (const [width,height,factor] of [[2560,1440,1.5],[1920,1080,2],[1280,720,1.5],[1536,864,1.25]]) {
      await scale(width,height,factor);
      await parent.waitFor();
      await paper.waitFor();
      await code.waitFor();
      await measure(width,height,factor);
      assert.equal(await code.getAttribute("data-link-id"),id);
      assert.equal(links(),saved);
    }
    await q("[data-tool=wire]").click();
    const hit = q('.wire-hit[data-link-id^="wire_"]');
    const xy = await hit.evaluate(el => {
      const p = el.getPointAtLength(el.getTotalLength()*.55).matrixTransform(el.getScreenCTM());
      return [p.x,p.y];
    });
    await page.mouse.click(...xy);
    await page.getByRole("button",{name:"断开连线",exact:true}).waitFor();
    await page.keyboard.press("Escape");
    assert.equal(links(),saved);
    files.forEach((file,i) => assert.ok(readFileSync(file).equals(before[i]),file));
  } finally {
    await session.send("Emulation.clearDeviceMetricsOverride");
    await session.detach();
  }
}

