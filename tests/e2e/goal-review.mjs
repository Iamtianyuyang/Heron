import assert from "node:assert/strict";
import {readFileSync,writeFileSync} from "node:fs";
import path from "node:path";
import {seed} from "./research-resume.mjs";

// A single example with two independent theory steps in the same Python file.
// Never touch the user's checkout even when the update happens outside Heron.
export default async function ({page:p,shot,setViewport}) {
  const {source}=seed();
  const original=readFileSync(source,"utf8");
  const q=s=>p.locator(s), b=name=>p.getByRole("button",{name,exact:true});
  const capture=name=>shot(path.join(process.env.HERON_E2E_SHOTS,name+".png"));
  const ready=()=>q(".study-pages:not([inert]) .study-grid").waitFor();
  const status=text=>q(".study [role='status']").filter({hasText:text}).waitFor();
  const stat=text=>q(".study-grid strong").filter({hasText:text}).waitFor();
  const review=name=>q(".study-grid section > details").filter({has:q("summary").filter({hasText:name})}).first();
  const toggle=async name=>{
    const el=review(name);
    if (!await el.evaluate(n=>n.open)) await el.locator("summary").first().click();
    return el;
  };
  p.setDefaultTimeout(12000);
  await setViewport(1620,940);
  await q(".recent-row").first().click();
  await q(".reading-desk").waitFor();
  await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
  await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
  if(await q(".return-note").isVisible()) await b("收起研究断点").click();
  await q(".index-card").filter({hasText:"后验分布"}).click();
  await b("研究").click();
  await b("目标与复核").click();await ready();
  await q('.study input[placeholder="例如，复现反向采样"]').fill("复核反向采样中的噪声项");
  for (const name of ["后验分布","反向采样"]) {
    await q(".study aside label").filter({hasText:name}).locator("input").check();
    await ready();
  }
  await stat("已定位 2/2");
  for (const name of ["后验分布","反向采样"]) {
    const step=await toggle(name);
    if(name==="反向采样") {
      assert.match(await step.innerText(),/noise_like/);
      await step.getByLabel("实现意图").selectOption("自定义改进");
      await step.getByLabel("差异与理由").fill("先核对独立噪声和共享噪声");
      await step.getByLabel("复核范围").selectOption({label:"只看当前块"});await ready();
      assert.doesNotMatch(await step.innerText(),/一并核对/);
      await step.getByLabel("复核范围").selectOption({label:"含直接调用"});await ready();
      assert.match(await step.innerText(),/一并核对.*noise_like/);
    }
    await step.getByLabel("完成程度").selectOption("已实现");
    await step.getByRole("button",{name:"确认已复核"}).click();
    await step.getByLabel("外部验证依据").fill(name+" · 测试示例 A");
    await step.locator("summary").first().click();
  }
  await stat("结果 2/2");
  await q(".study-grid").getByLabel("结论",{exact:true}).fill("仅供界面回归测试，未训练模型");
  await b("确认完成并保存里程碑").click();await status("已保留研究里程碑");
  await capture("goal-verified");
  writeFileSync(source,"# move both ranges\n"+original);
  await b("重新核对磁盘").click();await ready();
  await stat("已复核 2/2");await stat("结果 2/2");
  const updated=original.replace("if repeat else noise()","if repeat else noise() * 2.0");
  assert.notEqual(updated,original);
  writeFileSync(source,updated);
  await b("重新核对磁盘").click();await ready();
  await stat("已复核 1/2");await stat("结果 1/2");
  await b("只看受影响的 1 项").click();
  assert.equal(await review("后验分布").isVisible(),false);
  await b("显示全部步骤").click();
  await q(".study-grid").getByLabel("完成后跟踪").selectOption("reopen");
  await stat("已重开 · 1 项需复核");
  const step=await toggle("反向采样");
  assert.match(await step.locator("summary").first().innerText(),/待复核/);
  assert.equal(await step.getByLabel("实现意图").inputValue(),"自定义改进");
  assert.equal(await step.getByLabel("外部验证依据").isDisabled(),true);
  assert.match(await step.locator(".goal-change").innerText(),/noise_like 已变化/);
  await capture("goal-changed");
  await step.getByRole("button",{name:"确认已复核"}).click();
  assert.equal(await step.getByLabel("外部验证依据").inputValue(),"");
  await stat("结果 1/2");
  await step.getByText(/历史依据/).click();
  assert.match(await step.innerText(),/反向采样 · 测试示例 A/);
  await b("保存目标").click();await status("目标已保存");
  await b("关闭研究").click();
  await b("研究").click();await b("目标与复核").click();await ready();
  await stat("已复核 2/2");await stat("结果 1/2");
  await toggle("反向采样");
  await review("反向采样").getByText(/历史依据/).click();
  assert.match(await review("反向采样").innerText(),/反向采样 · 测试示例 A/);
  assert.equal(await b("确认完成并保存里程碑").isDisabled(),true);
  await review("反向采样").getByLabel("外部验证依据").fill("反向采样 · 测试示例 B");
  await q(".study-grid").getByLabel("结论",{exact:true}).fill("第二版示例 · 未训练模型");
  await b("确认完成并保存里程碑").click();await status("已保留研究里程碑");
  const history=q(".milestones");
  await history.getByLabel("对比基准").selectOption({index:1});
  assert.match(await history.innerText(),/源码变化 1/);
  await history.getByLabel("实现差异").selectOption({index:1});
  await history.locator(".goal-diff .monaco-diff-editor").waitFor();
  await history.locator(".goal-diff .view-line").filter({hasText:"repeat_noise"}).first().waitFor();
  await history.locator(".version-changes").evaluate(el=>el.scrollIntoView({block:"start"}));
  await capture("goal-versions");
  await b("研究演变报告").click();
  const report=await history.locator(".report").innerText();
  assert.ok(report.indexOf("反向采样 · 测试示例 A")>=0);
  assert.ok(report.indexOf("反向采样 · 测试示例 A")<report.indexOf("反向采样 · 测试示例 B"));
  await history.getByLabel("查看版本").selectOption({index:1});
  await b("另起研究目标").click();await status("已另起研究目标");
  assert.match(await q('.study input[placeholder="例如，复现反向采样"]').inputValue(),/新方向/);
  await stat("已复核 1/2");
  assert.equal(await q(".study-grid").getByLabel("结论",{exact:true}).inputValue(),"仅供界面回归测试，未训练模型");
  await b("关闭研究").click();
  console.log("Direct calls, scope choice, separate intent, historical evidence and re-opening verified.");
}
