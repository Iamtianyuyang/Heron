import assert from "node:assert/strict";
import path from "node:path";
import { readFileSync } from "node:fs";
import { seed } from "./research-resume.mjs";

export default async function run({ page, setViewport, sleep, shot }) {
  const { root, source } = seed();
  const initial = readFileSync(source, "utf8");
  const links = () => readFileSync(path.join(root,"theory/links.yaml"),"utf8");
  const original = links();
  const q = selector => page.locator(selector);
  const b = name => page.getByRole("button",{name,exact:true});
  const capture = name => shot(path.join(process.env.HERON_E2E_SHOTS,name+".png"));
  const sampler = q(".index-card").filter({hasText:"反向采样"}).first();
  const form = q(".wire-review[open]");
  const confirm = q(".wire-confirm input");
  const inspect = b("实现状态");
  const status = label => q(".pair-review").filter({hasText:label}).waitFor();
  const open = async () => {
    await q(".recent-row,.reading-desk").first().waitFor();
    if (await q(".recent-row").first().isVisible()) await q(".recent-row").first().click();
    await q(".reading-desk").waitFor();
    if (!await sampler.count()) await q(".index-document").filter({hasText:"ddpm.pdf"}).first().click();
    await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
    await sampler.click();
    await q(".pair-code").filter({hasText:"p_sample_loop"}).waitFor();
  };
  page.setDefaultTimeout(9000);
  await setViewport(1920,1009);
  await open();
  await inspect.click();
  await q(".wire-part").nth(1).waitFor();
  assert.equal(await q(".wire-part").count(),2);
  assert.match(await q(".wire-part").last().innerText(),/GaussianDiffusion.p_sample/);
  assert.ok(!await confirm.isChecked());
  const scope = q(".wire-scope select");
  await scope.selectOption({label:"向下检查三层"});
  await q(".wire-part").filter({hasText:"q_posterior"}).waitFor();
  await capture("review-call-depth");
  await scope.selectOption({label:"包括直接调用"});
  await q(".wire-part").nth(1).waitFor();
  await q(".wire-fields select").first().selectOption({label:"自定义改进"});
  await q(".wire-fields select").last().selectOption({label:"部分实现"});
  const reason = "保留采样过程，尝试改动噪声权重。";
  await form.locator("textarea").fill(reason);
  await confirm.check();
  await b("保存状态").click();
  await status("部分实现");
  await capture("review-saved");
  await b("下一条关联").click();
  await q(".pair-code").filter({hasText:"p_sample_loop"}).waitFor({state:"hidden"});
  assert.equal(await q(".pair-review").innerText(),"");
  await sampler.click();
  // The passage has two implementations. Revisiting the parent keeps the
  // active child. Only the loop target should show its personal review.
  await q(".index-target[data-link-id=lnk_step][aria-current]").waitFor();
  assert.equal(await q(".pair-review").innerText(),"");
  await q(".index-target[data-link-id=lnk_loop]").click();
  await q(".pair-code").filter({hasText:"p_sample_loop"}).waitFor();
  await status("部分实现");

  // Whitespace at the end of a line should not invalidate the structural check.
  const line = q(".view-line").filter({hasText:/return.model_mean.*nonzero_mask/}).first();
  await line.click();
  await page.keyboard.press("End");
  await page.keyboard.type("  ");
  await status("有草稿");
  await page.keyboard.press("Control+s");
  await status("部分实现");
  assert.ok(readFileSync(source,"utf8").includes("model_log_variance) * noise  "));
  // Modify the direct dependency, leaving the linked loop completely untouched.
  await line.click();
  await page.keyboard.press("End");
  await page.keyboard.type("* 0.9");
  await page.keyboard.press("Control+s");
  await status("待复核");
  const expected = initial.replace("model_log_variance) * noise", "model_log_variance) * noise  * 0.9");
  assert.equal(readFileSync(source,"utf8"),expected);
  await page.reload();
  await sleep(750);
  await open();
  await status("待复核");
  await inspect.click();
  await q(".wire-warning").filter({hasText:"p_sample 已变化"}).waitFor();
  assert.equal(await form.locator("textarea").inputValue(),reason);
  assert.equal(await q(".wire-fields select").first().inputValue(),"自定义改进");
  assert.equal(await q(".wire-fields select").last().inputValue(),"部分实现");
  assert.equal(await confirm.isChecked(),false);
  await capture("review-dependency");
  await setViewport(960,640);
  await q(".wire-part").last().click();
  const preview = q(".wire-inspection pre");
  await preview.scrollIntoViewIfNeeded();
  assert.match(await preview.innerText(),/noise  \* 0\.9/);
  const room=await form.evaluate(el=>{
    const box=s=>el.querySelector(s).getBoundingClientRect();
    return box('header').bottom<=box('.wire-scroll').top &&
      box('.wire-scroll').bottom<=box('.wire-confirm').top && box('footer').bottom<=innerHeight &&
      el.scrollWidth<=el.clientWidth+1 && el.scrollHeight<=el.clientHeight+1;
  });
  assert.ok(room,"header, scroll region, confirmation and footer must not overlap");
  await capture("review-compact");
  await page.keyboard.press("Escape");
  await form.waitFor({state:"hidden"});
  await status("待复核");
  assert.equal(links(),original,"personal review should not rewrite project mappings");
  console.log("Separate per-link intent, completion, dependency review, re-open and narrow detail view passed.");
}
