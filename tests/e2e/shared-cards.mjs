import assert from "node:assert/strict";
import {readFileSync,realpathSync} from "node:fs";
import path from "node:path";
import oldVersion from "./library-blocks.mjs";

export default async function sharedCards(ctx) {
  await oldVersion(ctx);
  const {page,shot,sleep,setViewport}=ctx;
  const q=s=>page.locator(s);
  const b=name=>page.getByRole("button",{name,exact:true});
  const take=n=>shot(path.join(process.env.HERON_E2E_SHOTS,"shared-"+n+".png"));
  const root=realpathSync(path.join(process.env.HERON_DATA_DIR,"../project"));
  const registry=(r=root)=>readFileSync(path.join(r,"theory/links.yaml"),"utf8");
  const before=registry();
  const pdf=await q(".index-document[aria-current]").getAttribute("title");
  const title="变分下界与去噪";
  const alert=page.getByRole("button",{name:/共享卡片有变化/});
  const open=async()=>{
    await b("论文库").click();
    await q(".paper-row .paper-entry").first().click();
    await q(".shelf .pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
  };
  async function change(summary){
    await open();
    const row=q(".shelf .library-row").filter({hasText:title});
    await row.getByRole("button",{name:"编辑与共享范围"}).click();
    await q(".shelf aside form textarea").fill(summary);
    await b("保存卡片设置").click();
    await q(".shelf .notice").filter({hasText:"已更新论文库卡片"}).waitFor();
    await b("关闭论文库").click();
  }
  const reopen=async()=>{
    await q("#project-switcher-button").click();
    await page.getByRole("menuitem",{name:"关闭项目"}).click();
    await q(".recent-row").first().click();
    await q(".reading-desk").waitFor();
    const current=await q(".index-document[aria-current]").first().getAttribute("title");
    if(current!==pdf)await q('.index-document[title="'+pdf+'"]').click();
    await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
    await sleep(750);
  };
  await q("[data-tool=read]").click();
  await change("同一理论的第二版解释");
  await alert.waitFor();
  await take("pending");
  assert.equal(registry(),before);
  await reopen();
  await q(".index-card").filter({hasText:title}).waitFor();
  assert.match(registry(),/同一理论的第二版解释/);
  assert.equal((registry().match(/region_id:/g)||[]).length,1);
  assert.equal(await alert.count(),0);

  await change("这一条仅留在库内供人工查看");
  await alert.click();
  const mode=q(".library-diff label").filter({hasText:title}).locator("select");
  assert.equal(await mode.inputValue(),"follow");
  await mode.selectOption("pin");
  await q(".shelf .notice").filter({hasText:"已固定"}).waitFor();
  await take("pinned");
  await b("关闭论文库").click();
  const pinned=registry();
  await reopen();
  assert.equal(registry(),pinned);
  assert.equal(await alert.count(),0);

  await open();
  await b("添加到当前项目").click();
  await q(".library-diff summary").click();
  await b("检查卡片更新").click();
  await mode.selectOption("review");
  await q(".shelf .notice").filter({hasText:"已更新这张卡片的同步方式"}).waitFor();
  await b("关闭论文库").click();
  await alert.waitFor();
  await b("研究").click();
  await q(".study").getByLabel("论文位置").selectOption({label:title});
  await q(".study textarea").first().fill("留存现有共享解释的副本");
  await b("保存研究快照").click();
  await q(".study [role=status]").filter({hasText:"已保存项目快照"}).waitFor();
  await b("从快照另建项目").click();
  await q(".snapshot-view").getByLabel("新项目目录名").fill("卡片共享验收");
  await b("创建研究副本").click();
  await b("打开研究副本").click();
  await q(".project-switcher-path").filter({hasText:"卡片共享验收"}).waitFor();
  const fork=realpathSync((await q(".project-switcher-path").innerText()).trim());
  assert.notEqual(fork,root);
  await q('.index-document[title="'+pdf+'"]').click();
  await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
  await alert.click();
  assert.equal(await mode.inputValue(),"review");
  await setViewport(1440,900);
  await q(".shelf .pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
  assert.equal(await q(".shelf .paper-repositories, .shelf .copy-notes, .shelf nav").count(),0);
  await b("定位原文 ↗").click();
  await q(".shelf .copy-pair.is-current").waitFor();
  await q(".shelf .library-surface .is-picked").waitFor();
  await q(".shelf .pdf-page canvas").first().waitFor();
  await sleep(650);
  await take("fork");
  await b("采用论文库版本").click();
  assert.equal((await q(".shelf .sync-target").innerText()).trim(),"写入项目 · "+fork);
  await take("target");
  await b("确认替换当前项目的标题和正文").click();
  await q(".shelf .notice").filter({hasText:"已同步"}).waitFor();
  assert.match(registry(fork),/仅留在库内供人工查看/);
  assert.doesNotMatch(registry(root),/仅留在库内供人工查看/);
  assert.match(registry(root),/同一理论的第二版解释/);
  assert.deepEqual(readFileSync(path.join(fork,pdf)),readFileSync(path.join(root,pdf)));
}

