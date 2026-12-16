import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync,writeFileSync} from "node:fs";
import {seed} from "./research-resume.mjs";

export default async function run({page,shot,sleep,setViewport}){
  const {root,source}=seed();
  const before=readFileSync(source,"utf8");
  const q=s=>page.locator(s);
  const b=name=>page.getByRole("button",{name,exact:true});
  const take=name=>shot(path.join(process.env.HERON_E2E_SHOTS,"external-"+name+".png"));
  const note=path.join(root,"theory/采样说明.md"),other=path.join(root,"theory/采样说明（我的修改）.md");
  const status=q(".study > [role=status]");
  const panel=q(".external-note");
  const save=async()=>{
    await b("保存到项目").click();
    await status.filter({hasText:"已保存"}).waitFor();
  };
  page.setDefaultTimeout(14000);
  await setViewport(1920,1000);
  await q(".recent-row").first().click();
  await q(".reading-desk").waitFor();
  try{
    await b("研究").click();await b("写作").click();
    await q(".writer-sources button").filter({hasText:"反向采样"}).first().click();
    await page.getByLabel("文档标题").fill("采样说明");
    await b("＋ 段落").click();
    const edit=q(".writer article textarea");
    await edit.fill("## 我的说明\n\n按原文，从第 T 步开始。");
    await save();
    const original=readFileSync(note,"utf8");
    assert.ok(original.includes("第 T 步"));
    const updated=original.replace("第 T 步","第 T−1 步");
    writeFileSync(note,updated);
    await b("载入外部版本").waitFor();
    assert.equal(await b("保存到项目").isDisabled(),true);
    await panel.locator("summary").click();
    assert.ok((await panel.locator("pre").textContent()).includes("第 T−1 步"));
    await take("reload");
    await b("载入外部版本").click();await status.filter({hasText:"已载入"}).waitFor();
    await q(".writer article").last().getByRole("button").filter({hasText:"我的说明"}).click();
    await edit.fill("我想保留这条草稿");
    const newer=updated.replace("第 T−1 步","第 T−2 步");
    writeFileSync(note,newer);
    await panel.filter({hasText:"你的改动已保留"}).waitFor();
    assert.equal(await b("载入外部版本").count(),0);
    await edit.press("Control+s");await status.filter({hasText:"未覆盖"}).waitFor();
    assert.equal(readFileSync(note,"utf8"),newer);
    await setViewport(960,700);await sleep(250);await take("conflict");
    await b("换个标题另存").click();await save();
    const mine=readFileSync(other,"utf8");
    assert.ok(mine.includes("我想保留这条草稿")&&!mine.includes("第 T−2 步"));
    assert.equal(readFileSync(note,"utf8"),newer);
    writeFileSync(other,mine.replace(/^<!-- heron:refs [^\n]+\n/,""));
    await panel.filter({hasText:"无法可靠恢复"}).waitFor();
    assert.equal(await b("载入外部版本").count(),0);
    writeFileSync(other,mine);await b("重新检查").click();
    await panel.waitFor({state:"hidden"});
    const side=other+"."+mine.match(/heron:refs ([a-f0-9]{20})/)[1]+".refs.json";
    writeFileSync(side,'{"version":1,"blocks":[]}');
    await panel.filter({hasText:"引用文件已变化"}).waitFor();
    await take("metadata");
    assert.equal(readFileSync(other,"utf8"),mine);
    assert.equal(readFileSync(source,"utf8"),before);
    console.log("writing-external: disk diff, guarded reload, local save-as, missing and modified sidecars OK");
  }catch(e){
    console.log("writer state",(await q(".study").count())?(await q(".study").innerText()).slice(-520):"closed");
    await take("failure");throw e;
  }
}
