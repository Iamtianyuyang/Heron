import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync,writeFileSync} from "node:fs";
import {seed} from "./research-resume.mjs";

export default async function run({page,shot,setViewport,sleep}){
  const {source,root}=seed();
  const paper=path.join(root,"papers/ddpm.pdf");
  const wires=path.join(root,"theory/links.yaml");
  const data=[source,paper,wires].map(f=>readFileSync(f));
  const q=s=>page.locator(s),b=name=>page.getByRole("button",{name,exact:true});
  const capture=name=>shot(path.join(process.env.HERON_E2E_SHOTS,"occurrences-"+name+".png"));
  const show=async()=>{
    await b("研究").click();await b("关联与符号").click();
  };
  const trace=async()=>{
    await b("查找全文与源码").click();
    await q(".term-locations small").waitFor();
  };
  const codeTab=()=>q(".term-locations header button").filter({hasText:"源码 t"});
  const results=q(".occurrence");
  page.setDefaultTimeout(11000);
  try{
    await setViewport(1680,943);
    await q(".recent-row").first().click();
    await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
    await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
    await show();
    const origin=q(".matrix-card").filter({hasText:"反向采样"});
    await origin.locator("input").check();
    await q(".study summary").filter({hasText:"添加释义"}).click();
    const form=q(".study form").filter({hasText:"保存释义"});
    await form.getByLabel("符号",{exact:true}).fill("t");
    await form.getByLabel("变量",{exact:true}).fill("t");
    await form.locator("textarea").fill("采样步骤，先核对上下文。");
    await b("保存释义").click();
    await trace();
    assert.ok(await results.count()>2);
    const filter=page.getByLabel("在结果中筛选");
    await filter.fill("第 3 页");
    const row=results.first();
    await row.waitFor();
    await capture("paper");
    await row.click();
    await page.waitForFunction(()=>CSS.highlights.has("partition-preview"));
    const detail=await page.evaluate(()=>{
      const [mark]=CSS.highlights.get("partition-preview"),box=mark.getBoundingClientRect();
      const pos=mark.startContainer.parentElement.closest(".pdf-page");
      return [mark.toString(),pos?.dataset.page,box.width>0&&box.top>0&&box.bottom<innerHeight];
    });
    assert.deepEqual(detail,["t","2",true]);
    await capture("located");
    await setViewport(1190,727);
    await show();await trace();await codeTab().click();
    await filter.fill("diffusion_utils.py");
    await row.waitFor();await row.scrollIntoViewIfNeeded();
    await capture("source");
    assert.equal(await row.evaluate(el=>el.clientWidth>=el.scrollWidth-1),true);
    const text=data[0].toString();
    writeFileSync(source,"# reloaded\n"+text);
    await row.click();
    await q(".term-locations [role=alert]").filter({hasText:"重新查找"}).waitFor();
    writeFileSync(source,text);
    await b("重新查找").click();
    await q(".term-locations small").waitFor();
    await codeTab().click();await filter.fill("diffusion_utils.py");
    await row.click();
    await q(".source-editor-root .selected-text").first().waitFor();
    await sleep(250);
    await capture("variable");
    await show();
    await b("用选中的变量「t」反查").click();
    await q(".term-entry").filter({hasText:"采样步骤"}).waitFor();
    assert.deepEqual([source,paper,wires].map(f=>readFileSync(f)),data);
    console.log("Exact DDPM p3 mark and variable jump, reverse lookup, narrow width and externally edited file check passed.");
  }catch(e){
    console.log((await q(".study [role=alert],.term-locations small,.term-locations header").allInnerTexts()).join(" "));
    await capture("failure");throw e;
  }
}
