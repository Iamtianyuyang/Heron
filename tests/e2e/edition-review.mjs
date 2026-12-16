import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync,realpathSync} from "node:fs";
import oldVersion from "./library-blocks.mjs";

function pageLogger(page){
  page.on("pageerror",error=>console.log("page error",error.stack?.slice(0,1150)));
}
// A second local copy of the same paper with a harmless trailing PDF
// comment tests two digests without claiming the author changed the study.
export default async function run(ctx){
  pageLogger(ctx.page);
  await oldVersion(ctx);
  const {page,shot,sleep,setViewport}=ctx;
  const q=s=>page.locator(s);
  const b=name=>page.getByRole("button",{name,exact:true});
  const folder=path.join(process.env.HERON_E2E_SHOTS);
  const take=n=>shot(path.join(folder,"edition-"+n+".png"));
  const root=realpathSync(path.join(process.env.HERON_DATA_DIR,"../project"));
  const pdf=path.join(root,"papers/ddpm.pdf");
  const file=path.join(root,"theory/links.yaml");
  const version=Buffer.concat([readFileSync(pdf),Buffer.from("\n% local edition review fixture\n")]);
  const before=readFileSync(file);
  const title="变分下界与去噪";
  const ready=()=>q(".shelf .pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
  const waitPair=async()=>{
    await b("左右对照两版原文").click();
    await q(".editions .pages[aria-busy=false]").waitFor({timeout:45000});
    await q(".edition-new .pdf-page canvas").first().waitFor();
    await page.getByLabel("旧版卡片").selectOption({label:title});
    await q(".decision .related code").filter({hasText:"diffusion_utils.py"}).waitFor();
    await sleep(650);
  };
  const edit=async value=>{
    await q(".shelf .library-row").filter({hasText:title}).getByRole("button",{name:"编辑与共享范围"}).click();
    await q(".shelf .edition-shared").waitFor();
    await q(".shelf aside form textarea").fill(value);
    await b("保存卡片设置").click();
    await q(".shelf .notice").filter({hasText:"已更新论文库卡片"}).waitFor();
  };
  page.setDefaultTimeout(11000);
  await q("[data-tool=read]").click();
  await b("论文库").click();
  await q(".shelf input[multiple]").setInputFiles({name:"ddpm-review-draft.pdf",mimeType:"application/pdf",buffer:version});
  await ready();
  await b("版本对比").click();
  await page.getByLabel("比较版本").selectOption({index:1});
  try{
    await waitPair();
    const offset=async side=>q(side+" .pdf-text span").filter({hasText:"Abstract"}).first().boundingBox();
    const delta=Math.abs((await offset(".edition-old")).y-(await offset(".edition-new")).y);
    assert.ok(delta<3,"Aligned text should match within 3 CSS pixels; delta="+delta);
    await take("wide");
    await q(".decision .target").filter({hasText:"已核对整段文字"}).waitFor();
    await b("含义相同，共享解释").click();
    await b("确认共享").click();
    await q(".decision .message").filter({hasText:"已共享解释"}).waitFor();
    await q(".decision .timeline summary").click();
    await take("shared");
    await setViewport(960,685);
    await q(".editions .pages[aria-busy=false]").waitFor({timeout:45000});
    await sleep(1700);
    await q(".decision h4").filter({hasText:"两版共享解释"}).waitFor({timeout:30000});
    await q(".editions .pages[aria-busy=false]").waitFor({timeout:30000});
    await take("narrow");
    assert.equal(await q(".editions").evaluate(el=>el.scrollWidth>el.clientWidth+1),false);
    await setViewport(1920,1009);
    await page.getByLabel("旧版卡片").selectOption({index:0});
    await b("新版未找到，留待复核").click();
    await b("确认标记").click();
    await q(".decision h4").filter({hasText:"待复核"}).waitFor();
    await b("框选原文").click();
    const sheet=await q(".edition-new .pdf-page").first().boundingBox();
    const x=t=>sheet.x+sheet.width*t, y=t=>sheet.y+sheet.height*t;
    await page.mouse.move(x(.21),y(.30));
    await page.mouse.down();
    await page.mouse.move(x(.81),y(.46),{steps:22});
    await page.mouse.up();
    await q(".decision .target").filter({hasText:"新框"}).waitFor();
    await b("另写新版解释").click();
    await q(".confirm textarea").fill("新稿的独立笔记，不传回旧版。");
    await b("确认保存新版").click();
    await q(".decision .message").filter({hasText:"已独立保存"}).waitFor();
    await take("independent");
    await b("← 返回").click();
    await b("← 返回").click();
    await edit("只改解释，保留两版自己的位置");
    await b("关闭论文库").click();
    await b("论文库").click();
    await q(".paper-row .paper-entry").filter({hasText:"ddpm.pdf"}).click();
    await ready();
    await q(".shelf .library-row").filter({hasText:"只改解释"}).waitFor();
    assert.equal(await q(".library-row").filter({hasText:"新稿的独立笔记"}).count(),0);
    assert.equal(await q(".shelf .library-mark").count(),2);
    await b("← 论文库").click();
    await q(".paper-row .paper-entry").filter({hasText:"ddpm-review-draft.pdf"}).click();
    await ready();
    await b("版本对比").click();
    await page.getByLabel("比较版本").selectOption({index:1});
    await waitPair();
    await b("停止共享解释").click();
    await b("确认分开").click();
    await q(".decision .message").filter({hasText:"现已独立保留"}).waitFor();
    await q(".timeline summary").click();
    await q(".timeline").filter({hasText:"之前"}).waitFor();
    await take("timeline");
    await b("关闭论文库").click();
    assert.deepEqual(readFileSync(file),before);
    assert.deepEqual(readFileSync(pdf),version.subarray(0,-Buffer.byteLength("\n% local edition review fixture\n")));
    console.log("edition-review: full text, per-edition anchors, sharing, missing, manual box, separation and unchanged code links passed");
  }catch(e){
    console.log("edition state",(await q(".shelf").innerText()).slice(-420),ctx.getEvents().slice(-5));
    await take("failure");
    throw e;
  }
}
