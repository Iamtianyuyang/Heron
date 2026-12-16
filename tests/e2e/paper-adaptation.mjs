import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync,realpathSync,existsSync} from "node:fs";
import oldVersion from "./library-blocks.mjs";

// An explicit synthetic revision, never represented as an author's update.
function changedPaper() {
  const content="BT /F1 17 Tf 72 672 Td (Changed draft: KL loss with scale k) Tj ET\n";
  const objects=[
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    "<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 4 0 R >> >> /MediaBox [0 0 612 792] /Contents 5 0 R >>",
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    "<< /Length "+content.length+" >>\nstream\n"+content+"endstream",
  ];
  let raw="%PDF-1.4\n", xref="xref\n0 6\n0000000000 65535 f \n";
  objects.forEach((obj,i)=>{
    xref+=String(raw.length).padStart(10,"0")+" 00000 n \n";
    raw+=(i+1)+" 0 obj\n"+obj+"\nendobj\n";
  });
  return Buffer.from(raw+xref+"trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n"+raw.length+"\n%%EOF\n");
}

export default async function run(ctx) {
  await oldVersion(ctx);
  const {page,shot,sleep,setViewport}=ctx;
  const root=realpathSync(path.resolve(process.env.HERON_DATA_DIR,"../project"));
  const source=path.join(root,"code/diffusion_tf/diffusion_utils.py");
  const copy=path.join(root,"code/diffusion_tf/diffusion_utils_v2.py");
  const before=readFileSync(source,"utf8");
  const registry=()=>readFileSync(path.join(root,"theory/links.yaml"),"utf8");
  const count=()=>registry().match(/region_id: /g)?.length;
  const q=s=>page.locator(s);
  const b=name=>page.getByRole("button",{name,exact:true});
  const take=name=>shot(path.join(process.env.HERON_E2E_SHOTS,"adapt-"+name+".png"));
  page.setDefaultTimeout(12000);
  await q("[data-tool=read]").click();
  await b("论文库").click();
  await q(".shelf input[multiple]").setInputFiles({name:"draft-v2.pdf",mimeType:"application/pdf",buffer:changedPaper()});
  await q(".shelf .pdf-reader[data-text-ready=true]").waitFor();
  await b("版本对比").click();
  await page.getByLabel("比较版本").selectOption({index:1});
  const span=q(".shelf .pdf-text span").filter({hasText:"Changed draft"}).first();
  await span.scrollIntoViewIfNeeded();
  const r=await span.boundingBox();
  await page.mouse.move(r.x+1,r.y+r.height/2);
  await page.mouse.down();
  await page.mouse.move(r.x+r.width-1,r.y+r.height/2,{steps:18});
  await page.mouse.up();
  const candidate=q(".shelf aside h3").filter({hasText:"变分下界与去噪"}).locator("..");
  await candidate.getByRole("button",{name:"迁至当前选区",exact:true}).click();
  await q(".shelf .notice").filter({hasText:"已迁入"}).waitFor();
  await b("← 返回").click();
  await b("添加到当前项目").click();
  await q(".shelf .option input").first().check();
  await b("确认添加论文和所选卡片").click();
  await q(".shelf").waitFor({state:"hidden"});
  await q(".pdf-reader[data-text-ready=true]").waitFor();
  await q(".index-card").filter({hasText:"变分下界与去噪"}).click();
  await q(".previous-code").filter({hasText:"参考 · 待适配"}).waitFor();
  await q(".previous-code .snippet .view-line").filter({hasText:"normal_kl"}).first().waitFor();
  assert.equal(count(),1);
  await take("prior");
  await b("新建适配草稿").click();
  const formula=q(".edit-draft .modified .view-line").filter({hasText:"def normal_kl"}).first();
  await formula.click();
  await page.keyboard.press("End");
  await page.keyboard.type("  # pending v2");
  await b("保存本机草稿").click();
  await q(".previous-code dialog header").filter({hasText:"已存到本机"}).waitFor();
  await take("draft");
  await b("关闭适配").click();
  await b("继续适配草稿").click();
  await q(".edit-draft .modified").filter({hasText:"pending v2"}).waitFor();
  assert.equal(readFileSync(source,"utf8"),before);
  assert.ok(!existsSync(copy));
  await setViewport(960,640);
  await sleep(320);
  await take("narrow");
  await b("另存为新文件…").click();
  const name=page.getByLabel("同目录新文件");
  await name.fill("diffusion_utils.py");
  await b("确认创建文件副本").click();
  await q(".previous-code dialog [role=alert]").filter({hasText:"同名"}).waitFor();
  assert.equal(readFileSync(source,"utf8"),before);
  await name.fill("diffusion_utils_v2.py");
  await b("确认创建文件副本").click();
  await b("连到新版原文").waitFor();
  assert.equal(count(),1);
  assert.equal(readFileSync(copy,"utf8").replace("  # pending v2",""),before);
  await setViewport(1920,1080);
  await b("连到新版原文").click();
  await q(".previous-code").waitFor({state:"hidden"});
  await q(".source-editor-root .view-line").filter({hasText:"pending v2"}).first().waitFor();
  await q(".unified-connectors path").first().waitFor();
  await take("connected");
  assert.equal(count(),2);
  assert.match(registry(),/diffusion_utils_v2\.py/);
  assert.equal(readFileSync(source,"utf8"),before);
}

