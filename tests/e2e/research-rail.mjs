import assert from "node:assert/strict";
import path from "node:path";
import { readFileSync } from "node:fs";
import { seed } from "./research-resume.mjs";

// Reading-mode wire actions are confined to the gutter. Horizontal drags
// starting on the same stroke still resize, with no change to the document.
export default async function run({ page, setViewport, sleep, shot }) {
  const { root, source } = seed();
  const files = [source, path.join(root, "theory/links.yaml"), path.join(root, "papers/ddpm.pdf")];
  const initial = files.map(file => readFileSync(file));
  const q = s => page.locator(s);
  const button = name => page.getByRole("button", { name, exact:true });
  const divider = q(".unified-divider");
  const curve = q('.unified-connectors path[data-link-id="lnk_loop"]');
  const target = q('.rail-wire[data-link-id="lnk_loop"]');
  const hoverPoint = () => curve.evaluate(el => {
    const box = document.querySelector(".unified-rail").getBoundingClientRect();
    let best;
    for (let i=0, n=el.getTotalLength(); i<n; i+=.5) {
      const p = el.getPointAtLength(i).matrixTransform(el.getScreenCTM());
      if (p.x < box.x+1 || p.x > box.right-1) continue;
      const dist = Math.abs(p.x-box.x-box.width/2);
      if (!best || dist<best.dist) best={x:p.x,y:p.y,dist};
    }
    if (!best) throw Error("Missing rail crossing");
    return best;
  });
  page.setDefaultTimeout(9000);
  await setViewport(1920,1080);
  await q(".recent-row").first().click();
  await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
  await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
  await q(".index-card").filter({hasText:"反向采样"}).first().click();
  await curve.waitFor();
  await sleep(550);
  const hit = await hoverPoint();
  const initialWidth = await divider.getAttribute("aria-valuenow");
  await page.mouse.move(hit.x,hit.y);
  await page.mouse.down();
  await page.keyboard.press("Escape");
  await page.mouse.up();
  await sleep(160);
  assert.equal(await button("改接").count(),0,"Escape cancels a pending tap before a wire is selected");
  await page.mouse.down();
  await page.mouse.move(hit.x+84,hit.y+3,{steps:10});
  await page.keyboard.press("Escape");
  await page.mouse.up();
  await sleep(320);
  assert.equal(await divider.getAttribute("aria-valuenow"),initialWidth,"Escape restores the split before commit");
  await page.mouse.move(hit.x,hit.y);
  assert.equal(await page.evaluate(({x,y})=>document.elementFromPoint(x,y)?.getAttribute("data-link-id"),hit),"lnk_loop",
    "Reading mode must let a new user pick the actual line between panels");
  await q(".unified-connectors path.is-inspected").waitFor();
  await shot(path.join(process.env.HERON_E2E_SHOTS,"wire-hover.png"));
  await page.mouse.click(hit.x,hit.y);
  await button("改接").waitFor();
  assert.equal(await q('[data-tool="read"]').getAttribute("aria-pressed"),"true");
  assert.match(await q(".block-context").innerText(),/反向采样/);
  assert.match(await q(".block-context").innerText(),/p_sample_loop/);
  assert.match(await q(".block-context").innerText(),/190/);
  await shot(path.join(process.env.HERON_E2E_SHOTS,"wire-edit.png"));
  await button("改接").click();
  await page.keyboard.press("Escape");
  await button("改接").waitFor({state:"hidden"});
  await target.press("Enter");
  await button("断开连线").waitFor();
  await page.keyboard.press("Escape");
  await button("断开连线").waitFor({state:"hidden"});
  const oldRatio = Number(await divider.getAttribute("aria-valuenow"));
  const anchor = await hoverPoint();
  await page.mouse.move(anchor.x,anchor.y);
  await page.mouse.down();
  await page.mouse.move(anchor.x-96,anchor.y+3,{steps:12});
  await page.mouse.up();
  await sleep(500);
  assert.ok(Number(await divider.getAttribute("aria-valuenow"))<oldRatio-2,"dragging across a wire resizes the split");
  assert.equal(await button("断开连线").count(),0);
  for (const w of [1920,1150,960,2560]) {
    await setViewport(w, w===960?650:Math.round(w*.605));
    await sleep(550);
    await curve.waitFor();
    assert.equal(await curve.evaluate(path=>{
      const rail=document.querySelector(".unified-rail").getBoundingClientRect();
      const matrix=path.getScreenCTM();
      let inside=0,outside=0;
      for(let i=0,n=path.getTotalLength();i<n;i++){
        const p=path.getPointAtLength(i).matrixTransform(matrix);
        const e=document.elementFromPoint(p.x,p.y);
        if(!e?.matches(".rail-wire"))continue;
        if(p.x>rail.x-1 && p.x<rail.right+1)inside++;
        else outside++;
      }
      return inside>0 && outside===0;
    }),true,"click targets must stay inside the rail at "+w);
    const p = await hoverPoint();
    await page.mouse.click(p.x,p.y);
    await button("改接").waitFor();
    assert.ok(await button("断开连线").evaluate(el=>el.getBoundingClientRect().right<=innerWidth));
    await page.keyboard.press("Escape");
  }
  await q("[data-tool=draw]").click();
  assert.equal(await target.count(),0);
  await page.keyboard.press("Escape");
  await q("[data-tool=wire]").click();
  assert.equal(await target.count(),0);
  await q('.wire-hit[data-link-id="lnk_loop"]').waitFor();
  await page.keyboard.press("Escape");
  files.forEach((file,i)=>assert.ok(readFileSync(file).equals(initial[i]),file));
  console.log("research-rail: pick, inspect, cancel, keyboard, drag-to-resize and bounded hit areas on four widths passed");
}
