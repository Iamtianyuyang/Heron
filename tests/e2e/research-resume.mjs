import assert from "node:assert/strict";
import path from "node:path";
import { mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";

// Supply the prepared DDPM example. Only copy the four files this scenario
// needs. The user's project is never opened by the test desktop.
export function seed({ withLinks = true } = {}) {
  assert.equal(process.env.HERON_E2E_ISOLATED, "1");
  assert.ok(process.env.HERON_DDPM_PROJECT, "Set HERON_DDPM_PROJECT to the DDPM paper fixture");
  const input = realpathSync(process.env.HERON_DDPM_PROJECT);
  const parent = path.dirname(realpathSync(process.env.HERON_DATA_DIR));
  assert.equal(path.dirname(parent), realpathSync("tmp/dev"));
  assert.match(path.basename(parent), /^e2e-[a-zA-Z0-9_-]+$/);
  const root = realpathSync(path.join(parent,"project"));
  assert.equal(root, path.join(parent,"project"));
  const program = "code/diffusion_tf/diffusion_utils.py";
  for (const file of ["papers/ddpm.pdf","theory/links.yaml",program,"code/diffusion_tf/diffusion_utils_2.py"]) {
    if (!withLinks && file === "theory/links.yaml") continue;
    const target = path.join(root,file);
    mkdirSync(path.dirname(target),{recursive:true});
    assert.equal(realpathSync(path.dirname(target)),path.dirname(target));
    const from = path.join(input,file);
    assert.equal(realpathSync(from),from);
    writeFileSync(target, readFileSync(from), {flag:"wx"});
  }
  return { root, source:path.join(root,program) };
}

export async function editSampling({page,setViewport}, selectChange=false) {
  const { root, source }=seed();
  const q=s=>page.locator(s);
  page.setDefaultTimeout(12000);
  await setViewport(1440,900);
  const enter=async()=>{
    await q(".recent-row").first().click();
    await q(".reading-desk").waitFor();
    assert.equal(realpathSync((await q(".project-switcher-path").innerText()).trim()),root);
  };
  await enter();
  await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
  await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
  await q(".index-card").filter({hasText:"反向采样"}).click();
  const before=readFileSync(source,"utf8");
  const initial="i_0 = tf.constant(self.num_timesteps - 1, dtype=tf.int32)";
  const edited=before.replace(initial,initial.replace(" - 1"," - 2"));
  assert.notEqual(before,edited);
  await q(".source-editor-root .view-line").filter({hasText:"self.num_timesteps - 1, dtype=tf.int32"}).first().click();
  await page.keyboard.press("End");
  for (let i=0;i<", dtype=tf.int32)".length;i++) await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("Backspace");
  await page.keyboard.type("2");
  if (selectChange) await page.keyboard.press("Shift+ArrowLeft");
  await page.keyboard.press("Control+s");
  await page.getByText("已保存",{exact:true}).first().waitFor();
  assert.equal(readFileSync(source,"utf8"),edited);
  return {q,enter,root,source,edited};
}

export default async function run({page,setViewport,sleep,shot}) {
  const {q,enter,source,edited}=await editSampling({page,setViewport});
  const button=name=>page.getByRole("button",{name,exact:true});
  const capture=name=>shot(path.join(process.env.HERON_E2E_SHOTS,name+".png"));
  await button("研究").click();
  await q(".study .history-diff").waitFor();
  await q(".study summary").filter({hasText:"创建研究快照"}).click();
  await q(".study").getByLabel("论文位置").selectOption({label:"第 4 页 · 算法 2 反向采样"});
  const destination=q(".study").getByLabel("源码位置",{exact:true});
  assert.equal(await destination.inputValue(),"lnk_loop");
  await destination.selectOption("lnk_step");
  assert.equal(await destination.inputValue(),"lnk_step");
  await destination.selectOption("lnk_loop");
  await q(".study textarea").first().fill("从倒数第二步开始采样，观察少一步去噪的影响。");
  await q('.study input[placeholder="下次要解决的问题"]').fill("检查后验方差的计算。");
  await q('.study input[type=checkbox]').last().check();
  await button("保存研究快照").click();
  const savedNotice=q(".study [role=status]").filter({hasText:"已追加到原文卡片"});
  await savedNotice.waitFor();
  assert.match(await savedNotice.first().innerText(),/已固定研究位置/);
  const checkpoint=await page.evaluate(async()=>{
    const request=indexedDB.open("heron.research");
    await new Promise((ok,fail)=>{request.onsuccess=ok;request.onerror=fail;});
    const db=request.result;
    const tx=db.transaction("history","readonly");
    const entries=tx.objectStore("history").getAll();
    await new Promise((ok,fail)=>{tx.oncomplete=ok;tx.onabort=fail;});
    db.close();
    return entries.result.filter(row=>row.status==="saved").map(({kind,card,link,line,range})=>({kind,card,link,line,range}));
  });
  assert.deepEqual(checkpoint,["save","snapshot"].map(kind=>({
    kind,card:"reg_sampling",link:"lnk_loop",line:194,range:{start:190,end:207}
  })));
  await button("关闭研究").click();
  await q(".index-card").filter({hasText:"前向加噪"}).click();
  await page.waitForFunction(()=>parseInt(document.querySelector(".doc-page-indicator")?.innerText)===2);
  await sleep(650);
  await q("#project-switcher-button").click();
  await page.getByRole("menuitem",{name:"关闭项目"}).click();
  await enter();
  await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
  await page.waitForFunction(()=>parseInt(document.querySelector(".doc-page-indicator")?.innerText)===2);
  async function check(name, body, expected) {
    if (await q(".return-note").isVisible()) await button("收起研究断点").click();
    if (body!==edited) writeFileSync(source,body);
    if (!await q(".index-return").isVisible()) await page.keyboard.press("Control+b");
    const entry=q(".index-return");
    await entry.waitFor();
    assert.match(await entry.innerText(),/继续研究/);
    await entry.click();
    try {await q(".return-note").filter({hasText:expected}).waitFor();}
    catch(error) {
      await capture("failed-"+name);
      console.log("Resume status",await q(".return-note").allInnerTexts(),await entry.allInnerTexts());
      throw error;
    }
    assert.match(await q(".return-note").innerText(),/后验方差/);
    await page.waitForFunction(()=>parseInt(document.querySelector(".doc-page-indicator")?.innerText)===4);
    await sleep(450);
    const marker=q(".return-outline");
    if(name==="resumed"||name==="moved"){
      await marker.waitFor();
      assert.equal(await marker.getAttribute("data-lines"),name==="resumed"?"190-207":"191-208");
      assert.equal(await marker.getAttribute("data-checkpoint"),"lnk_loop");
    } else assert.equal(await marker.count(),0);
    await capture(name);
    assert.equal(readFileSync(source,"utf8"),body);
  }
  await check("resumed",edited,/研究位置 · L190/);
  await setViewport(960,640);
  await check("moved","# shifted\n"+edited,/研究位置 · L191/);
  await check("changed",edited.replace("i_0 = tf.constant(self.num_timesteps - 2","i_0 = tf.constant(self.num_timesteps - 3"),/源码已变化/);
  await check("ambiguous",edited+"\n"+edited,/多处相同代码/);
  assert.equal(await q(".return-note > button").count(),2);
  await button("收起研究断点").click();
  await setViewport(1440,900);
  writeFileSync(source,edited);
  for (const mode of ["last","pinned"]) {
    await button("研究").click();
    await page.getByLabel("重新打开项目时",{exact:true}).selectOption(mode);
    await button("关闭研究").click();
    await q(".index-card").filter({hasText:"前向加噪"}).click();
    await page.waitForFunction(()=>parseInt(document.querySelector(".doc-page-indicator")?.innerText)===2);
    await sleep(650);
    await q("#project-switcher-button").click();
    await page.getByRole("menuitem",{name:"关闭项目"}).click();
    await enter();
    await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
    if (mode==="pinned") {
      await q(".return-note").filter({hasText:"研究位置 · L190"}).waitFor();
      await page.waitForFunction(()=>parseInt(document.querySelector(".doc-page-indicator")?.innerText)===4);
    } else {
      await page.waitForFunction(()=>parseInt(document.querySelector(".doc-page-indicator")?.innerText)===2);
      assert.equal(await q(".index-return").count(),0);
    }
    await capture("startup-"+mode);
    assert.equal(readFileSync(source,"utf8"),edited);
    const persisted=await page.evaluate(async root=>{
      const request=indexedDB.open("heron.research");
      await new Promise((ok,fail)=>{request.onsuccess=ok;request.onerror=fail;});
      const db=request.result;
      const tx=db.transaction("study","readonly");
      const table=tx.objectStore("study");
      const pref=table.get(["reading-modes",root]);
      const record=table.get(["reading-pin",root,"papers/ddpm.pdf"]);
      await new Promise((ok,fail)=>{tx.oncomplete=ok;tx.onabort=fail;});
      db.close();
      return {startup:pref.result?.startup,card:record.result?.pin?.card};
    },realpathSync(path.join(process.env.HERON_DATA_DIR,"../project")));
    assert.deepEqual(persisted,{startup:mode,card:"reg_sampling"});
  }
  // Save a real page-relative placement before the desktop process exits.
  const {savedMargin}=await import("./research-next-day.mjs");
  await setViewport(1920,1080);
  const paper=q('.pdf-page[data-page="3"]');
  const link=q('.margin-note[data-note-id="link-note:lnk_step"]');
  await paper.locator("canvas[data-paper-ready=true]").waitFor();
  await link.waitFor();
  await page.waitForFunction(()=>document.querySelector('.pdf-page[data-page="3"]')?.getBoundingClientRect().width>700);
  await capture("margin-ready");
  await link.locator(".margin-note-body").hover();
  const sheet=await paper.boundingBox();
  await page.mouse.down();
  await page.mouse.move(sheet.x+sheet.width*.90,sheet.y+sheet.height*.59,{steps:14});
  try { await q(".margin-landing").waitFor(); }
  catch(error){ await capture("margin-drag-failed"); throw error; }
  await page.mouse.up();
  await page.mouse.move(25,24);
  const margin=await savedMargin(page);
  assert.ok(margin.x>.75 && margin.y>.45,JSON.stringify(margin));
  await capture("margin-before-restart");
  const saved=await page.evaluate(async root=>{
    const request=indexedDB.open("heron.research");
    await new Promise((ok,fail)=>{request.onsuccess=ok;request.onerror=fail;});
    const db=request.result;
    const tx=db.transaction("study","readonly");
    const read=tx.objectStore("study").get(["reading-margins",root+"::papers/ddpm.pdf"]);
    await new Promise((ok,fail)=>{tx.oncomplete=ok;tx.onabort=fail;});
    db.close();
    return read.result?.margins?.find(([id])=>id==="link-note:lnk_step")?.[1];
  },realpathSync(path.join(process.env.HERON_DATA_DIR,"../project")));
  assert.ok(saved?.page===4 && Math.abs(saved.x-margin.x)<.002 && Math.abs(saved.y-margin.y)<.002);
  const profile=path.basename(path.dirname(realpathSync(process.env.HERON_DATA_DIR)));
  writeFileSync(path.join(process.env.HERON_E2E_SHOTS,"restart.json"),JSON.stringify({
    profile,scenario:"research-resume",mode:"pinned",version:1,margin
  }),{flag:"wx"});
}
