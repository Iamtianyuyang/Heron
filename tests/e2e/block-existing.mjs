import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync} from "node:fs";
import {seed} from "./research-resume.mjs";

// The original DDPM project stores text quotes and line links only, with
// neither drawn PDF areas nor standalone code blocks.
export default async function run({page, setViewport, sleep, shot}) {
  const {root,source}=seed();
  const files=[source,path.join(root,"papers/ddpm.pdf")];
  const originals=files.map(f=>readFileSync(f));
  const registry=()=>readFileSync(path.join(root,"theory/links.yaml"),"utf8").replaceAll("\r\n","\n");
  const q=s=>page.locator(s);
  const b=name=>page.getByRole("button",{name,exact:true});
  const paper=q(".region-frame.is-theory[data-region-id=reg_sampling]");
  const code=q(".region-frame.is-code[data-link-id=lnk_loop]");
  const take=name=>shot(path.join(process.env.HERON_E2E_SHOTS,name+".png"));
  const center=async el=>{
    const box=await el.boundingBox();
    assert.ok(box);
    return [box.x+box.width/2,box.y+box.height/2];
  };
  const drag=async (handle,dx,dy,check)=>{
    const [x,y]=await center(handle);
    await page.mouse.move(x,y);
    await page.mouse.down();
    await page.mouse.move(x+dx,y+dy,{steps:14});
    await q(".block-preview canvas").waitFor();
    if(check)await check();
    await page.mouse.up();
    await sleep(500);
  };
  page.setDefaultTimeout(8500);
  try {
    await setViewport(1920,1080);
    await q(".recent-row").first().click();
    await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
    await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
    await q(".index-card").filter({hasText:"反向采样"}).first().click();
    await paper.waitFor();
    await code.waitFor();
    await sleep(530);
    const before=registry();
    const initial=await paper.boundingBox();
    const handle=paper.locator(".region-frame-handle.is-se");
    await page.mouse.move(...await center(paper));
    await sleep(190);
    assert.equal(await handle.evaluate(el=>getComputedStyle(el).pointerEvents),"auto");
    await drag(handle,18,12,async()=>{
      assert.equal(before,registry(),"drag previews never write");
      await page.keyboard.press("Escape");
    });
    assert.equal(before,registry());
    await q("[data-tool=draw]").click();
    await page.mouse.click(...await center(paper));
    await q(".region-frame.has-grips.is-theory").waitFor();
    await take("existing-selected");
    const line=q('.unified-connectors path[data-link-id=lnk_loop]');
    await drag(paper.locator("[data-resize-edge=w]"),-28,12,async()=>{
      await take("existing-resizing");
    });
    const moved=await paper.boundingBox();
    assert.ok(Math.abs(moved.x-initial.x+28)<1 && Math.abs(moved.y-initial.y)<1);
    assert.ok(Math.abs(moved.width-initial.width-28)<1);
    const withArea=registry();
    assert.match(withArea,/area:\s+page: 4/);
    assert.match(withArea,/从高斯噪声开始/);
    assert.equal(withArea.match(/region_id: reg_sampling/g)?.length,2);
    await page.keyboard.press("Escape");
    await page.mouse.move(...await center(code));
    await sleep(210);
    const end=code.locator(".region-frame-handle.is-se");
    const savedD=await line.getAttribute("d");
    await drag(end,-7,18,async()=>{
      assert.match(await q(".draft-caption").innerText(),/L190–208/);
      assert.notEqual(await line.getAttribute("d"),savedD,"the endpoint follows the live code grip");
      await take("existing-code-range");
    });
    assert.match(registry(),/start: 190\n\s+end: 208/);
    assert.match(registry(),/symbol: p_sample_loop/);
    assert.match(registry(),/start: 179\n\s+end: 188/);
    await b("撤销标注").click();
    await sleep(450);
    assert.equal(registry(),withArea);
    await b("撤销标注").click();
    await sleep(450);
    assert.ok(!registry().includes("area:"));
    assert.ok(Math.abs((await paper.boundingBox()).width-initial.width)<1);
    // A quoted passage can be refined directly without converting its anchor.
    const beforeDetail=registry();
    await q("[data-tool=draw]").click();
    await page.mouse.click(...await center(paper));
    await b("细分").click();
    const modal=q(".detail-dialog[open]");
    const title=modal.locator('input[type="text"]');
    const canvas=modal.locator("canvas");
    await modal.getByText("吸附文字",{exact:true}).waitFor();
    assert.equal(registry(),beforeDetail);
    await canvas.press("Home");
    let keys=0;
    while(await title.getAttribute("placeholder")!=="T" && ++keys<80) await canvas.press("ArrowRight");
    assert.ok(keys<80);
    await title.fill("原文里的 T");
    await take("existing-direct-detail");
    await b("添加子块").click();
    await modal.waitFor({state:"hidden"});
    const sub=q(".region-frame.is-theory.is-glyph.is-picked");
    await sub.waitFor();
    assert.match(registry(),/parent_id: reg_sampling/);
    assert.equal(registry().match(/area:\s+page: 4/g)?.length,1);
    await b("细分").click();
    await b("上一级").click();
    await modal.getByRole("button",{name:"原文里的 T"}).waitFor();
    await page.keyboard.press("Escape");
    await b("撤销标注").click();
    await sub.waitFor({state:"hidden"});
    await sleep(470);
    assert.equal(registry(),beforeDetail);
    files.forEach((f,i)=>assert.deepEqual(readFileSync(f),originals[i]));
    console.log("Imported quote + link-only anchor resized with live previews, exact undo, other links, notes, PDF and source preserved.");
  } catch(error) {
    await take("existing-failure");
    throw error;
  }
}
