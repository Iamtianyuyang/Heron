import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { seed } from "./research-resume.mjs";

// Put the marker beyond 600 UTF-16 units while staying inside the registry's
// 2,000-byte budget. The final text must survive editing and every placement.
export default async function run({page,setViewport,shot,sleep}) {
  const {root,source}=seed();
  const originals=[path.join(root,"papers/ddpm.pdf"),source];
  const before=originals.map(file=>readFileSync(file));
  const registry=()=>readFileSync(path.join(root,"theory/links.yaml"),"utf8");
  const initial=registry();
  const q=selector=>page.locator(selector);
  const b=name=>page.getByRole("button",{name,exact:true});
  const popup=q(".paper-note");
  const body=popup.locator(".note-content");
  const editor=q(".region-card.is-note textarea");
  const save=b("保存卡片");
  const margin=q(".margin-notes");
  const dock=q(".note-dock");
  const capture=async stage=>{
    await sleep(260);
    await shot(path.join(process.env.HERON_E2E_SHOTS,"long-note-"+stage+".png"));
  };
  async function open(resuming=false) {
    if(await q(".recent-row").first().isVisible())await q(".recent-row").first().click();
    await q(".reading-desk").waitFor();
    if(resuming) {
      await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
      await dock.waitFor();
      return;
    }
    if(!await q(".index-card").filter({hasText:"反向采样"}).count()){
      await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
    }
    await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
    await q(".index-card").filter({hasText:"反向采样"}).click();
    await q(".note-pin[aria-label*=反向采样]").waitFor();
    await sleep(420);
  }
  const sample=Array.from({length:13},(_,i)=>
    (i+1)+" · 对照 p_sample_loop 与原文算法 2，检查当前步、噪声项以及 t = 0 时的边界。"
  ).join("\n")+"\n"+"sample_steps_".repeat(8)+"\n最后一行 · 保留 🪶";
  assert.ok(sample.length>600 && Buffer.byteLength(sample)<2000);
  const edit=container=>container.getByRole("button",{name:"编辑卡片",exact:true});
  const visible=async (section,control) => {
    const outer=await section.boundingBox();
    const box=await control.boundingBox();
    return box && box.y>=outer.y-1 && box.y+box.height<=outer.y+outer.height+1 &&
      box.x>=outer.x-1 && box.x+box.width<=outer.x+outer.width+1;
  };
  const fits=async (section)=>{
    assert.equal(await section.evaluate(node=>node.scrollWidth>node.clientWidth+1),false);
  };
  page.setDefaultTimeout(11000);
  try {
    await setViewport(2560,1440);
    await page.reload();
    await open();
    await q(".note-pin[aria-label*=反向采样]").click();
    await edit(popup).click();
    await editor.waitFor();
    const oversized="甲".repeat(667)+"尾";
    await editor.fill(oversized);
    assert.equal((await editor.inputValue()).length,oversized.length,"the UI must not silently clip pasted content");
    await q(".region-size.is-over").waitFor();
    assert.equal(await save.isDisabled(),true);
    assert.equal(registry(),initial);
    await capture("over-limit");
    await editor.fill(sample);
    assert.equal(await editor.inputValue(),sample);
    assert.equal(await save.isEnabled(),true);
    await save.click();
    await popup.waitFor();
    await body.locator("p").filter({hasText:"最后一行"}).waitFor();
    assert.equal(await body.locator("p").textContent(),sample);
    await fits(body);
    assert.ok(await visible(popup,edit(popup)),"edit immediately accessible at the top of a long note");
    assert.ok(await visible(popup,b("停靠在页边")));
    await capture("floating");
    const oldPosition=await q(".pdf-page[data-page='3']").boundingBox();
    await body.press("End");
    await sleep(480);
    assert.ok(await body.evaluate(el=>el.scrollTop>50 && el.scrollHeight-el.clientHeight-el.scrollTop<3));
    await body.hover();
    await page.mouse.wheel(0,1100);
    await sleep(350);
    const nextPosition=await q(".pdf-page[data-page='3']").boundingBox();
    assert.ok(nextPosition && Math.abs(oldPosition.y-nextPosition.y)<2,"wheel at note boundary must not scroll the PDF");
    await b("停靠在页边").click();
    await margin.waitFor();
    await sleep(680);
    assert.equal(await margin.locator("article p").textContent(),sample);
    assert.ok(await visible(margin,edit(margin)));
    await fits(margin.locator(".margin-list"));
    await capture("margin");
    await setViewport(960,640);
    await dock.waitFor();
    await sleep(700);
    assert.equal(await dock.locator(".dock-body p").textContent(),sample);
    await fits(dock.locator(".dock-body"));
    assert.ok(await visible(dock,edit(dock)));
    await capture("bottom");
    await q(".pair-code strong").filter({hasText:"p_sample_loop"}).waitFor();
    await edit(dock).click();
    await editor.waitFor();
    assert.equal(await editor.inputValue(),sample);
    await editor.press("Escape");
    await editor.waitFor({state:"hidden"});
    const after=registry();
    assert.notEqual(after,initial);
    await page.reload();
    await sleep(580);
    await open(true);
    await capture("reopened");
    await q(".pair-code strong").filter({hasText:"p_sample_loop"}).waitFor();
    assert.equal(await dock.locator(".dock-body p").textContent(),sample);
    assert.equal(registry(),after);
    originals.forEach((file,i)=>assert.ok(readFileSync(file).equals(before[i])));
    console.log("Long card saved and reopened",sample.length,"units",Buffer.byteLength(sample),"bytes. Paste, overflow, controls, keyboard, scrolling and three placements passed.");
  } catch (error) {
    await capture("failure").catch(()=>{});
    console.log("Feedback",await q(".region-dialog-error,.region-size").allTextContents());
    throw error;
  }
}

