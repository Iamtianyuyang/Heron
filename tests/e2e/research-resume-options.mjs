import assert from "node:assert/strict";
import path from "node:path";
import { existsSync, readFileSync, renameSync, writeFileSync } from "node:fs";

import { editSampling } from "./research-resume.mjs";

// All external edits in this scenario target the files freshly copied by seed().
export default async function run({page,setViewport,shot}) {
  const {q,root,source,edited}=await editSampling({page,setViewport},true);
  const button=name=>page.getByRole("button",{name,exact:true});
  const capture=name=>shot(path.join(process.env.HERON_E2E_SHOTS,name+".png"));
  const originalLinks=readFileSync(path.join(root,"theory/links.yaml"));
  const status=q(".return-note");
  const close=()=>button("收起研究断点").click();
  const resume=async expected=>{
    await q(".index-return").click();
    await status.filter({hasText:expected}).waitFor();
  };
  const changeMode=async mode=>{
    await button("研究").click();
    await page.getByLabel("断点代码有变化时").selectOption(mode);
    await button("关闭研究").click();
  };
  await q(".index-return").filter({hasText:"继续最近修改"}).waitFor();
  await q(".index-card").filter({hasText:"前向加噪"}).click();
  await resume("最近修改 · L190");
  await q(".source-editor-root .selected-text").first().waitFor();
  await capture("resume-selection");
  await close();
  const modified=edited.replace("tf.exp(0.5 * model_log_variance)","tf.exp(0.7 * model_log_variance)");
  assert.notEqual(modified,edited);
  writeFileSync(source,modified);
  for(const mode of ["diff","snapshot","notice"]){
    if(mode!=="diff")await changeMode(mode);
    await resume(/直接调用 .*p_sample 已变化/);
    if(mode==="notice"){
      assert.equal(await q(".return-note .return-change").count(),0);
      await capture("resume-notice");
      await button("查看原处").click();
    }
    if(mode==="snapshot"){
      await q(".return-note .snippet .view-line").filter({hasText:"0.5"}).first().waitFor();
      await capture("resume-snapshot");
      await button("对比最新版").click();
    }
    await q(".return-change .modified .view-line").filter({hasText:"0.7"}).first().waitFor();
    if(mode==="diff")await capture("resume-helper");
    await button("继续到最新版").click();
    await close();
    assert.equal(readFileSync(source,"utf8"),modified);
  }
  await changeMode("diff");
  const moved=path.join(path.dirname(source),"renamed_loop.py");
  assert.ok(!existsSync(moved));
  writeFileSync(source,edited);
  renameSync(source,moved);
  await resume("已定位到");
  assert.match(await status.innerText(),/renamed_loop\.py/);
  await capture("resume-moved");
  await close();
  const copy=path.join(path.dirname(source),"second_loop.py");
  writeFileSync(copy,edited,{flag:"wx"});
  await resume("选择可能的新位置");
  assert.equal(await q(".moved-choices button").count(),2);
  await capture("resume-choice");
  await q(".moved-choices button").filter({hasText:"second_loop.py"}).click();
  await status.filter({hasText:"已定位到"}).waitFor();
  assert.equal(await q(".moved-choices button").count(),0);
  assert.equal(readFileSync(copy,"utf8"),edited);
  assert.equal(readFileSync(moved,"utf8"),edited);
  assert.deepEqual(readFileSync(path.join(root,"theory/links.yaml")),originalLinks);
}

