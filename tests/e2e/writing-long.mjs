import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync} from "node:fs";
import {seed} from "./research-resume.mjs";

export default async function run({page,shot,setViewport,sleep}){
  const {root,source}=seed();
  const before=readFileSync(source,"utf8");
  const q=s=>page.locator(s);
  const b=name=>page.getByRole("button",{name,exact:true});
  const take=name=>shot(path.join(process.env.HERON_E2E_SHOTS,"long-note-"+name+".png"));
  const title="反向扩散研究手记";
  const pathInProject="theory/"+title+".md";
  const open=async()=>{
    await q(".recent-row").first().click();
    await q(".reading-desk").waitFor();
    await b("研究").click();await b("写作").click();
  };
  const clip=q(".writer .code-excerpt");
  const edit=q(".writer article textarea");
  const content=(n)=>"## "+n+" · 对照记录\n\n"+
    "从后验分布回到采样代码，核对时间参数和形状。\n\n"+
    "$$\\alpha_t=1-\\beta_t$$\n\n~~~python\nx = tf.sqrt(alpha_t) * x_prev + tf.sqrt(1-alpha_t) * noise\n~~~\n\n"+
    "| 名称 | 含义 |\n|---|---|\n| alpha_t | 当前时间步 |\n";
  const chapters=Array.from({length:128},(_,i)=>content(i+1));
  const note=chapters.join("\n");
  page.setDefaultTimeout(18000);
  await setViewport(2560,1440);
  try{
    await open();
    await q(".writer-sources button").first().waitFor();
    await page.getByLabel("文档标题").fill(title);
    await b("＋ 公式").click();
    await edit.fill("$$\n\\alpha_t = 1 - \\beta_t\n$$");
    await q(".writer article .katex").first().waitFor();
    await edit.press("Control+Enter");
    await b("＋ 图表").click();
    await q(".figure-editor").getByLabel("图题").fill("对照数值");
    await q(".figure-editor").getByLabel("图表数值").fill("1,0.5\n2,0.3");
    await b("插入文档").click();
    await b("＋ 段落").click();
    await edit.fill(note);
    await edit.press("Control+Enter");
    await q(".writer .katex").nth(128).waitFor();
    await b("保存到项目").click();
    await q(".study > [role=status]").filter({hasText:"已保存"}).waitFor();
    const saved=readFileSync(path.join(root,pathInProject),"utf8");
    assert.ok(saved.includes(chapters[0])&&saved.includes(chapters.at(-1)));
    await b("源码").click();
    await b("浏览源码").click();
    await page.getByLabel("写作参考源码").selectOption("code/diffusion_tf/diffusion_utils.py");
    await clip.waitFor();
    const box=await clip.boundingBox();
    await page.mouse.move(box.x+150,box.y+210);await page.mouse.wheel(0,1762);await sleep(450);
    const top=await clip.evaluate(el=>el.scrollTop);
    assert.ok(top>1000);
    const check=async()=>{
      const rect=await q(".writer").boundingBox();
      const left=await q(".writer > aside").boundingBox();
      assert.ok(Math.abs(left.width/rect.width-.42)<.01);
      assert.ok(await q(".writer > section").evaluate(el=>el.scrollWidth<=el.clientWidth+1));
    };
    await check();await take("large");
    await b("关闭研究").click();
    await q("#project-switcher-button").click();
    await page.getByRole("menuitem",{name:"关闭项目"}).click();
    await q(".start-screen").waitFor();
    await page.reload({waitUntil:"domcontentloaded"});
    await setViewport(1280,800);
    await open();await clip.waitFor();await sleep(450);
    assert.ok(Math.abs(top-await clip.evaluate(el=>el.scrollTop))<=2,"lost scroll after reload");
    assert.equal(await page.getByLabel("文档标题").inputValue(),title);
    await b("预览").click();
    await q(".writer .katex").nth(128).waitFor();
    await q(".writer img.writing-figure").waitFor();
    await q(".writer h2").filter({hasText:"128 · 对照记录"}).scrollIntoViewIfNeeded();
    await check();
    for(const name of ["保存到项目","预览","内容块"]){
      const control=await b(name).boundingBox();
      assert.ok(control.y>=0&&control.y<245,name+" scrolled out of view");
    }
    await take("last");
    assert.equal(readFileSync(path.join(root,pathInProject),"utf8"),saved);
    assert.equal(readFileSync(source,"utf8"),before);
    console.log("writing-long: 129 formulas and chart, 128 code samples, 128 tables, pane and reading position restored after reload at changed display size");
  }catch(e){
    console.log("long-note state",await q(".writer .katex").count(),await q(".study > [role=status]").allTextContents());
    await take("failure");throw e;
  }
}
