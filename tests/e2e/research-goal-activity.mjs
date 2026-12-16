import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { editSampling } from "./research-resume.mjs";

export default async function run({page,shot,setViewport}) {
  const {q,root,source,edited}=await editSampling({page,setViewport});
  const read=()=>["papers/ddpm.pdf","theory/links.yaml"].map(name=>readFileSync(path.join(root,name)));
  const originals=read();
  const b=name=>page.getByRole("button",{name,exact:true});
  const status=text=>q(".study [role=status]").filter({hasText:text}).waitFor();
  const capture=name=>shot(path.join(process.env.HERON_E2E_SHOTS,"goals-"+name+".png"));
  const task=q(".task-editor");
  const first="复现反向采样",second="审阅去噪条件";
  const goals=async()=>{await b("目标与复核").click();await q(".study input[placeholder*='复现反向采样']").waitFor();};
  const openActivity=async()=>{
    const panel=q(".goal-activity");
    await panel.waitFor();
    if(!await panel.evaluate(d=>d.open))await panel.locator(":scope > summary").click();
    await panel.locator(".activity-body").waitFor();
    return panel;
  };
  async function makeGoal(name,question){
    await q(".study input[placeholder*='复现反向采样']").fill(name);
    await q(".study").getByLabel("待解决的问题").fill(question);
    await b("保存目标").click();
    await status("目标已保存");
  }
  async function checkpoint(name,reason){
    await b("研究记录").click();
    await q(".study summary").filter({hasText:"创建研究快照"}).click();
    const goal=q(".study").getByLabel("所属研究目标",{exact:true});
    if(name===first)assert.match(await goal.locator("option:checked").innerText(),/复现反向采样/);
    await goal.selectOption({label:name});
    await q(".study").getByLabel("论文位置").selectOption({label:"第 4 页 · 算法 2 反向采样"});
    await q(".study").getByLabel("源码位置",{exact:true}).selectOption("lnk_loop");
    await q(".study textarea").first().fill(reason);
    await q('.study input[placeholder="下次要解决的问题"]').fill(name+"的下一步");
    await b("保存研究快照").click();
    await status("已固定研究位置");
  }
  try {
    await setViewport(1920,1080);
    await b("研究").click();
    await goals();
    await makeGoal(first,"如何计算方差？");
    await openActivity();
    await b("为此目标新建任务").click();
    await task.getByLabel("任务名称").fill("检查循环边界");
    assert.equal(await task.getByLabel("关联研究目标").locator("option:checked").innerText(),first);
    await task.getByLabel("将项目中后续手动保存").check();
    await task.locator(".save-option input").first().check();
    await b("保存研究记录").click();
    await status("已整理 1 次保存");
    await checkpoint(first,"保留第一步的推导");
    await goals();
    await b("＋ 新建").click();
    await makeGoal(second,"是否添加噪声？");
    await checkpoint(second,"保留最新位置");
    await goals();
    const details=await openActivity();
    await details.getByText("0 项任务 · 0 次修改 · 1 个断点",{exact:true}).waitFor();
    assert.ok(!(await details.innerText()).includes(first));
    await q(".study aside .study-item").filter({hasText:first}).click();
    await details.getByText("1 项任务 · 1 次修改 · 1 个断点",{exact:true}).waitFor();
    assert.ok(!(await details.innerText()).includes(second));
    await details.locator("details summary").click();
    await capture("linked");
    await details.locator("button.entry").filter({hasText:"检查循环边界"}).click();
    assert.equal(await task.getByLabel("任务名称").inputValue(),"检查循环边界");
    await goals();
    await details.locator("button.checkpoint").filter({hasText:first}).click();
    await q(".checkpoint-goal").filter({hasText:"如何计算方差"}).waitFor();
    await b("从此断点继续").click();
    const note=q(".return-note");
    await note.filter({hasText:"研究位置 · L190"}).waitFor();
    assert.match(await note.innerText(),/保留第一步的推导/);
    await capture("continued");
    await b("查看历史").click();
    await q(".checkpoint-goal").filter({hasText:first}).waitFor();
    await b("关闭研究").click();
    await b("收起研究断点").click();
    await q(".index-return").click();
    await note.filter({hasText:"保留最新位置"}).waitFor();
    assert.match(await note.innerText(),/审阅去噪条件/);
    assert.equal(readFileSync(source,"utf8"),edited);
    assert.deepEqual(read(),originals);
    console.log("Two goals, one card. Task, edits, chosen history, exact continuation and untouched latest pin verified.");
  } catch(e) {
    console.error((await q("body").innerText()).slice(-180));
    await capture("observed");
    throw e;
  }
}
