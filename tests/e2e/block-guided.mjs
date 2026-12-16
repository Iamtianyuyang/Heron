import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { seed } from "./research-resume.mjs";

// Both sides are user-selected blocks in the disposable desktop fixture.
export default async function run({ page, setViewport, shot, sleep }) {
  const { root,source } = seed();
  const paper = path.join(root,"papers/ddpm.pdf");
  const savedPaper = readFileSync(paper);
  const code = readFileSync(source,"utf8");
  const records = () => readFileSync(path.join(root,"theory/links.yaml"),"utf8");
  const q = selector => page.locator(selector);
  const b = name => page.getByRole("button",{name,exact:true});
  const draw = q("[data-tool=draw]");
  const start = b("开始关联");
  const preview = q(".block-pair-preview[open]");
  const confirm = preview.getByRole("button",{name:"确认连线"});
  const paperParent = q(".region-frame.is-theory[data-region-id=reg_sampling]");
  const child = q(".region-frame.is-theory[data-region-id^=paper_]");
  const linked = q('.unified-connectors path[data-link-id^="wire_"]');
  const loose = q(".region-frame.is-code.is-loose");
  const line = text => q(".source-editor-root .view-line").filter({hasText:text}).first();
  const capture = async name => {
    await sleep(220);
    await shot(path.join(process.env.HERON_E2E_SHOTS,"guided-"+name+".png"));
  };
  const at = async (el,dx=.5,dy=.5) => {
    await el.waitFor();
    const r = await el.boundingBox();
    return [r.x+dx*r.width, r.y+dy*r.height];
  };
  const drag = async (a,end) => {
    await page.mouse.move(...a);
    await page.mouse.down();
    await page.mouse.move(...end,{steps:12});
    await page.mouse.up();
    await sleep(450);
  };
  const checkPreview = async () => {
    await preview.waitFor();
    await preview.locator(".paper-crop canvas").waitFor();
    await preview.locator(".view-line").filter({hasText:"tf.while_loop"}).first().waitFor();
    await preview.locator(".line-numbers").filter({hasText:"197"}).first().waitFor();
    const text=await preview.innerText();
    assert.match(text,/第 4 页/);
    assert.match(text,/diffusion_utils\.py/);
    assert.match(text,/L197–201/);
    assert.match(text,/步骤 2–4/);
    assert.doesNotMatch(text,/do3:/);
    assert.match(text,/tf\.while_loop/);
    assert.equal((await preview.locator(".view-line").count()) > 0,true);
    assert.equal(await preview.evaluate(d=>d.scrollWidth>d.clientWidth+1),false);
    assert.equal(await confirm.isEnabled(),true);
  };
  const checkToolbar = async () => {
    await start.waitFor();
    const missing=await q(".block-context button").evaluateAll(buttons=>buttons.filter(button=>{
      const b=button.getBoundingClientRect(),p=button.closest(".block-context").getBoundingClientRect();
      return b.top<p.top-1||b.bottom>p.bottom+1||b.left<p.left-1||b.right>p.right+1||
        b.height>p.height+1||button.scrollWidth>button.clientWidth+1;
    }).map(button=>button.textContent.trim()));
    assert.deepEqual(missing,[]);
  };
  page.setDefaultTimeout(10000);
  try {
    await setViewport(1920,1080);
    await q(".recent-row").first().click();
    await q(".reading-desk").waitFor();
    if(!await q(".index-card").filter({hasText:"反向采样"}).count()){
      await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
    }
    await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
    await q(".index-card").filter({hasText:"反向采样"}).click();
    await paperParent.waitFor();
    await line("img_final = tf.while_loop(").waitFor();
    await sleep(650);
    await draw.click();
    await drag(await at(paperParent,.04,.41),await at(paperParent,.95,.746));
    await child.waitFor();
    await checkToolbar();
    await q(".index-card").filter({hasText:"步骤 2–4"}).waitFor();
    await capture("origin");
    await start.click();
    await drag(await at(line("img_final = tf.while_loop("),.04), await at(line("self.p_sample(denoise_fn="),.58));
    await checkPreview();
    const both=records();
    assert.doesNotMatch(both,/id: wire_/);
    await capture("preview");
    await b("重选终点").click();
    await preview.waitFor({state:"hidden"});
    assert.equal(await child.evaluate(n=>n.classList.contains("is-picked")),true);
    await page.mouse.click(...await at(loose));
    await checkPreview();
    await page.keyboard.press("Escape");
    await preview.waitFor({state:"hidden"});
    assert.equal(records(),both);
    assert.equal(await q(".region-frame.is-picked").count(),0);

    // Change the current file and come back without losing the first endpoint.
    await draw.click();
    await page.mouse.click(...await at(child));
    await start.click();
    await q(".index-source").filter({hasText:"diffusion_utils_2.py"}).click();
    await q(".file-tab-main").filter({hasText:"diffusion_utils_2.py"}).waitFor();
    await q(".block-context").filter({hasText:"原文已选"}).waitFor();
    await sleep(460);
    await child.waitFor();
    assert.match(await q(".outline-trigger").innerText(),/4\s*\/\s*25/);
    await capture("away");
    await q(".file-tab-main").filter({hasText:"diffusion_utils.py"}).click();
    await loose.waitFor();
    await page.mouse.click(...await at(loose));
    await checkPreview();
    assert.equal(records(),both);
    const altered=code.replace("img_final = tf.while_loop(","img_final = tf.while_loop(  # updated");
    assert.notEqual(altered,code);
    writeFileSync(source,altered);
    await confirm.click();
    await preview.getByRole("alert").filter({hasText:"磁盘源码已变化"}).waitFor();
    assert.equal(records(),both);
    assert.equal(readFileSync(source,"utf8"),altered);
    await capture("changed");
    writeFileSync(source,code);
    await confirm.click();
    await preview.waitFor({state:"hidden"});
    await linked.waitFor();
    assert.equal(records().match(/id: wire_/g)?.length,1);
    await capture("joined");
    await b("撤销标注").click();
    await loose.waitFor();
    assert.equal(records(),both);
    await page.keyboard.press("Escape");

    // Begin on the other side and use just the keyboard to choose the target.
    await setViewport(960,640);
    await sleep(700);
    if(await draw.getAttribute("aria-pressed")!=="true")await draw.click();
    await child.locator(".region-frame-tab").press("Enter");
    await checkToolbar();
    await capture("narrow");
    await loose.locator(".region-frame-tab").press("Enter");
    await start.press("Enter");
    await q(".block-context").filter({hasText:"代码已选"}).waitFor();
    await child.locator(".region-frame-tab").press("Enter");
    await checkPreview();
    await capture("reverse");
    await page.evaluate(()=>{
      const probe=new MutationObserver(changes=>{
        for(const change of changes)for(const node of change.addedNodes){
          if(node instanceof Element && node.matches(".wire-trace"))document.body.dataset.keyboardTrace="yes";
        }
      });
      probe.observe(document.body,{childList:true,subtree:true});
    });
    await confirm.press("Enter");
    await linked.waitFor();
    await sleep(250);
    assert.equal(await q("body").getAttribute("data-keyboard-trace"),null,"keyboard should not trigger a moving stroke");
    assert.equal(records().match(/id: wire_/g)?.length,1);
    assert.equal(readFileSync(source,"utf8"),code);
    assert.ok(readFileSync(paper).equals(savedPaper));
    console.log("Guided wire: PDF crop, drawing or selecting the target, reselection, Escape, tab change, disk conflict, one undo and keyboard-first reverse link passed.");
  } catch(error) {
    await capture("failure").catch(()=>{});
    console.log("Context",await q(".block-context,.block-pair-preview").allTextContents());
    throw error;
  }
}

