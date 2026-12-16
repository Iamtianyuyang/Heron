import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {readFileSync,realpathSync} from "node:fs";
import path from "node:path";
import oldVersion from "./library-blocks.mjs";

// Supply a locally downloaded https://arxiv.org/pdf/2006.11239v1 as
// HERON_E2E_DDPM_FIRST. The runner never downloads or executes a repository.
export default async function run(ctx){
  const v1=realpathSync(process.env.HERON_E2E_DDPM_FIRST);
  const sha=file=>createHash("sha256").update(readFileSync(file)).digest("hex");
  assert.equal(sha(v1),"4bd69fcbb4a9e794d38424d187b91d7e958461f5eaaa14cf2a578a2b6aac71be");
  await oldVersion(ctx,v1);
  const {page,shot,sleep,setViewport}=ctx;
  const q=s=>page.locator(s);
  const b=name=>page.getByRole("button",{name,exact:true});
  const take=n=>shot(path.join(process.env.HERON_E2E_SHOTS,"ddpm-editions-"+n+".png"));
  const root=realpathSync(path.join(process.env.HERON_DATA_DIR,"../project"));
  const v2=path.join(root,"papers/ddpm.pdf"),yaml=path.join(root,"theory/links.yaml");
  const snapshots=[v1,v2,yaml].map(sha);
  assert.equal(snapshots[1],"aee5e07a802e8dfd2a386374c94fd61d1d056cb7e1e0fec4f28e8120ff5d8505");
  const ready=()=>q(".editions .pages[aria-busy=false]").waitFor({timeout:45000});
  const jump=async(x,y)=>{
    await page.getByLabel("跳到变化页").selectOption({label:"旧 "+x+" · 新 "+y});
    await page.waitForFunction(([x,y])=>[...document.querySelectorAll(".edition-page header input")].map(el=>Number(el.value)).join(",")===[x,y].join(","),[x,y]);
    await sleep(450);
  };
  page.setDefaultTimeout(16000);
  try{
    await q("[data-tool=read]").click();
    await b("论文库").click();
    await q(".shelf input[multiple]").setInputFiles(v2);
    await q(".shelf .pdf-reader[data-text-ready=true]").waitFor({timeout:35000});
    await b("版本对比").click();
    await page.getByLabel("比较版本").selectOption({index:1});
    await b("左右对照两版原文").click();
    await ready();
    await q(".edition-old header").filter({hasText:"v1"}).waitFor();
    await q(".edition-new header").filter({hasText:"v2"}).waitFor();
    await page.getByLabel("旧版卡片").selectOption({label:"变分下界与去噪"});
    await q(".related code").filter({hasText:"diffusion_utils.py"}).waitFor();
    await sleep(480);
    await take("abstract");
    await jump(4,4);
    const diff=q(".page-comparison article");
    assert.ok(await diff.nth(0).locator("mark").count()>0);
    assert.ok(await diff.nth(1).locator("mark").count()>0);
    assert.ok(await q(".edition-new .edition-mark").count()>0);
    await q(".decision .off-page").filter({hasText:"第 1 页"}).waitFor();
    await take("formula");
    await page.getByLabel("原文标记").uncheck();
    assert.equal(await q(".edition-mark").count(),0);
    await page.getByLabel("原文标记").check();
    const mark=q(".edition-new .edition-mark").first();
    const r=await mark.boundingBox();
    assert.equal(await mark.evaluate(el=>getComputedStyle(el).pointerEvents),"none");
    const frame=async(x,y,x2,y2)=>{
      await page.mouse.move(x,y);
      await page.mouse.down();
      await page.mouse.move(x2,y2,{steps:20});
      await page.mouse.up();
    };
    const hit=await mark.evaluate(el=>{
      const box=el.getBoundingClientRect();
      const target=document.elementFromPoint(box.x+box.width/2,box.y+box.height/2);
      return {span:target?.tagName,cl:target?.className,len:target?.textContent?.length};
    });
    console.log("diff selection target",hit);
    await frame(r.x+Math.min(2,r.width/2),r.y+r.height/2,r.x+86,r.y+r.height/2);
    console.log("selected length",await page.evaluate(()=>window.getSelection()?.toString().length));
    await q(".decision .target").filter({hasText:"已选文字"}).waitFor();
    await b("框选原文").click();
    await frame(r.x-14,r.y-12,r.x+137,r.y+28);
    await q(".decision .target").filter({hasText:"第 4 页"}).waitFor();
    await take("box");
    await b("重选位置").click();
    await jump(16,17);
    await take("offset");
    await setViewport(960,700);
    await sleep(2100);
    await ready();
    await jump(4,4);
    await take("compact");
    assert.equal(await q(".editions").evaluate(el=>el.scrollWidth>el.clientWidth+1),false);
    await b("关闭论文库").click();
    assert.deepEqual([v1,v2,yaml].map(sha),snapshots);
    console.log("DDPM 2006.11239 v1 / v2: 24 / 25 pages, affected source, p4 text differences and p16/p17 alignment; bytes unchanged");
  }catch(e){
    console.log("comparison",(await q(".shelf header").first().innerText()).slice(0,150),await q(".decision").count());
    await take("failure");
    throw e;
  }
}
