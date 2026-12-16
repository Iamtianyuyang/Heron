import assert from "node:assert/strict";
import path from "node:path";
import { readFileSync } from "node:fs";
import { seed } from "./research-resume.mjs";
import { checkReadingMetrics } from "./reading-metrics.mjs";

// Real pointer and keyboard input. Opening another branch is navigation only.
export default async function run({ page, setViewport, sleep, shot }) {
  const {root, source}=seed();
  const local=[source,path.join(root,"theory/links.yaml"),path.join(root,"papers/ddpm.pdf")];
  const before=local.map(file=>readFileSync(file));
  const q=sel=>page.locator(sel);
  const b=name=>page.getByRole("button",{name,exact:true});
  const capture=async name=>{
    await sleep(240);
    await shot(path.join(process.env.HERON_E2E_SHOTS,name+".png"));
  };
  page.setDefaultTimeout(9000);
  await setViewport(1920,1080);
  await q(".recent-row").first().waitFor();
  await capture("intro");
  await q(".recent-row").first().click();
  await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
  await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
  const block=q(".index-card").filter({hasText:"反向采样"});
  await block.click();
  const branch=id=>q('.index-target[data-link-id="'+id+'"]');
  const focused=async (id,label)=>{
    await q('.index-target[data-link-id="'+id+'"][aria-current=true]').waitFor();
    await q('.region-frame.is-code.is-current[data-link-id="'+id+'"]').waitFor();
    await q(".pair-code strong").filter({hasText:new RegExp("^"+label+"$")}).waitFor();
    assert.equal(await q(".index-target[aria-current=true]").count(),1);
  };
  await q(".region-frame.is-code.is-current").first().waitFor();
  await capture("two-implementations");
  assert.equal(await q(".index-target").count(),2,"Both connected functions must be reachable without opening a popover");
  await focused("lnk_loop","p_sample_loop");
  await branch("lnk_step").click();
  await focused("lnk_step","p_sample");
  await capture("single-step");
  await branch("lnk_step").press("ArrowLeft");
  assert.ok(await block.evaluate(el=>el===document.activeElement));
  await page.keyboard.press("ArrowLeft");
  assert.equal(await q(".index-target").count(),0);
  assert.equal(await block.getAttribute("aria-current"),"location");
  await b("展开对应实现").click();
  await focused("lnk_step","p_sample");
  await b("收起对应实现").click();
  await block.press("ArrowRight");
  assert.ok(await branch("lnk_step").evaluate(el=>el===document.activeElement));
  await page.keyboard.press("Home");
  await page.keyboard.press("Enter");
  await focused("lnk_loop","p_sample_loop");
  await b("筛选文中卡片").click();
  await page.getByLabel("筛选当前文档的卡片").fill("179");
  await page.keyboard.press("Enter");
  await focused("lnk_step","p_sample");
  await page.keyboard.press("Escape");
  await b("全部文件").click();
  await q(".explorer-tree").waitFor();
  await b("对照目录").click();
  await focused("lnk_step","p_sample");
  await branch("lnk_loop").click();
  await focused("lnk_loop","p_sample_loop");
  await page.mouse.move(4,80);
  for(const [w,h] of [[2560,1440],[1440,900],[1150,740],[960,640]]){
    await setViewport(w,h);
    await sleep(550);
    if(w===960)await b("显示或隐藏项目导航").click();
    await focused("lnk_loop","p_sample_loop");
    for (const id of ["lnk_loop","lnk_step"]){
      assert.ok(await branch(id).evaluate(el=>{
        const r=el.getBoundingClientRect();
        return r.height>=24 && r.width>110 && r.left>=0 && r.right<=innerWidth && r.top>=0 && r.bottom<innerHeight;
      }));
    }
    await capture("branches-"+w);
    if(w===960)await page.keyboard.press("Escape");
    await checkReadingMetrics(page);
  }
  for (const [i,file] of local.entries())assert.ok(before[i].equals(readFileSync(file)),"navigation must not edit "+path.basename(file));
}
