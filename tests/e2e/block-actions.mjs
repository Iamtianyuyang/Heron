import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync} from "node:fs";
import {seed} from "./research-resume.mjs";
import {checkQuickRemarks,checkNoteFiles,observeParameter,checkParameterCue} from "./block-feedback.mjs";

// Enter from the block itself in normal reading mode. No tool-strip preselection.
export default async function run({page,setViewport,sleep,shot}, onParameterNote) {
  const {root,source}=seed();
  const files=[source,path.join(root,"papers/ddpm.pdf")];
  const originals=files.map(f=>readFileSync(f));
  const registry=()=>readFileSync(path.join(root,"theory/links.yaml"),"utf8");
  const q=s=>page.locator(s);
  const capture=name=>shot(path.join(process.env.HERON_E2E_SHOTS,"actions-"+name+".png"));
  const paper=q(".region-frame.is-theory[data-region-id=reg_sampling]");
  const code=q(".region-frame.is-code[data-link-id=lnk_loop]");
  const center=async el=>{const r=await el.boundingBox();assert.ok(r);return [r.x+r.width/2,r.y+r.height/2];};
  page.setDefaultTimeout(7500);
  try {
    const before=registry();
    await setViewport(1440,900);
    await q(".recent-row").first().click();
    await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
    await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
    await q(".index-card").filter({hasText:"反向采样"}).first().click();
    await paper.waitFor();
    await code.waitFor();
    await sleep(480);
    await page.mouse.move(...await center(paper));
    await sleep(430);
    await capture("paper");
    const b=name=>page.getByRole("button",{name,exact:true});
    const bar=q(".block-quick-actions");
    const loop=q(".block-target[data-id=lnk_loop]");
    const waitStatus=async (el,id)=>{
      await page.mouse.move(...await center(el),{steps:8});
      await bar.locator('.block-access[data-id="'+id+'"]').waitFor();
    };
    const undo=async()=>{await b("撤销标注").click();await sleep(580);};
    const drag=async(from,to,check)=>{
      await page.mouse.move(...from,{steps:9});
      await page.mouse.down();
      await page.mouse.move(...to,{steps:14});
      if (check) await check();
      await page.mouse.up();
      await sleep(610);
    };
    const sameBox=(prior,after,dx,dy)=>{
      assert.ok(after);
      for (const [key,diff] of [["x",dx],["y",dy],["width",0],["height",0]]) {
        assert.ok(Math.abs(after[key]-prior[key]-diff)<1.25,key+" did not move with the rest of the box");
      }
    };
    // Show both kinds of notes in the page at laptop size. Edit a connection
    // without modifying the underlying card. There is no "open" click first.
    const status=q('.block-access[data-id="reg_sampling"]');
    assert.equal(await status.count(),1,"The paper itself must tell me how many targets it has");
    assert.match(await status.innerText(),/已连 2.*定位代码/);
    assert.match(await bar.innerText(),/细分/);
    assert.match(await bar.innerText(),/绑定参数/);
    assert.match(await bar.innerText(),/移动/);
    const note=q('.margin-note[data-note-id="reg_sampling"]');
    const remark=q('.margin-note[data-note-id="link-note:lnk_step"]');
    await note.waitFor();
    await remark.waitFor();
    assert.match(await note.innerText(),/从高斯噪声开始/);
    assert.equal(await q(".paper-note").count(),0);
    assert.equal(registry(),before);
    const originalPosition=await paper.boundingBox();
    await remark.locator("button").first().click();
    const input=page.getByLabel("备注内容",{exact:true});
    await input.waitFor();
    assert.ok(await input.evaluate(node=>document.activeElement===node));
    const newText="结束采样时不再额外注入噪声。";
    const overLimit="字".repeat(1366);
    await input.fill(overLimit);
    assert.equal(await input.inputValue(),overLimit);
    assert.ok(await b("保存备注").isDisabled());
    await input.fill(newText);
    await b("保存备注").click();
    await remark.filter({hasText:newText}).waitFor();
    assert.match(await note.innerText(),/从高斯噪声开始/);
    assert.ok(registry().includes(newText));
    sameBox(originalPosition,await paper.boundingBox(),0,0);
    await capture("margin");
    await undo();
    await remark.filter({hasText:"屏蔽额外噪声"}).waitFor();
    const clean=registry();
    await checkQuickRemarks({page,bar,paper,code,waitStatus,capture,registry,undo});

    // A one-to-many block shows the individual jump and detach actions.
    await waitStatus(paper,"reg_sampling");
    await status.click();
    await loop.waitFor();
    await page.keyboard.press("Escape");
    await q(".block-targets").waitFor({state:"hidden"});
    await paper.locator(".region-frame-tab").focus();
    await page.keyboard.press("Shift+F10");
    assert.ok(await status.evaluate(el=>document.activeElement===el));
    await page.keyboard.press("Enter");
    await loop.waitFor();
    assert.equal(await bar.locator(".block-target").count(),2);
    assert.match(await loop.innerText(),/p_sample_loop[\s\S]*L190/);
    await capture("targets");
    await loop.locator(".unlink").click();
    await q(".detach-dialog").waitFor();
    await capture("safety");
    await page.keyboard.press("Escape");
    await q(".detach-dialog").waitFor({state:"hidden"});
    assert.equal(registry(),clean);
    await waitStatus(paper,"reg_sampling");
    await bar.locator(":scope > .unlink").click();
    await loop.locator(".unlink").click();
    await b("断开并保留").click();
    await q(".region-frame.is-code.is-loose").waitFor();
    assert.equal(await paper.getAttribute("data-connection-count"),"1");
    assert.equal(await code.count(),0);
    assert.equal(await q(".region-frame.is-code.is-loose").getAttribute("data-connection-count"),"0");
    assert.equal(registry().match(/region_id: reg_sampling/g)?.length,1);
    assert.equal(registry().match(/从高斯噪声开始/g)?.length,1);
    await capture("disconnected");
    await undo();
    await code.waitFor();
    await q(".pair-code strong").filter({hasText:/^p_sample/}).waitFor();
    sameBox(originalPosition,await paper.boundingBox(),0,0);
    assert.equal(await paper.getAttribute("data-connection-count"),"2");
    assert.equal(registry(),clean);

    // Jump to a particular file/line and back, from the blocks themselves.
    await page.keyboard.press("Escape");
    await page.mouse.move(...await center(code));
    for (let i=0;i<18 && await code.isVisible();i++) {
      await page.mouse.wheel(0,160);
      await sleep(120);
    }
    await code.waitFor({state:"hidden"});
    const at=await paper.boundingBox();
    await waitStatus(paper,"reg_sampling");
    await status.click();
    await loop.locator(".locate").click();
    await code.waitFor();
    await sleep(480);
    sameBox(at,await paper.boundingBox(),0,0);
    await page.mouse.move(...await center(paper));
    for (let i=0;i<7 && await paper.isVisible();i++) {
      await page.mouse.wheel(0,160);
      await sleep(115);
    }
    await paper.waitFor({state:"hidden"});
    await waitStatus(code,"lnk_loop");
    assert.match(await bar.innerText(),/已连 1.*定位原理/);
    await capture("back");
    await bar.locator(".block-access").click();
    await paper.waitFor();
    await sleep(420);

    // Move an old quote-only block, including its two wires. Esc cancels.
    await setViewport(1920,1080);
    // PDF.js reflows after the viewport changes. A previous (narrow) frame
    // can still be visible while the text layer is being replaced.
    await page.waitForFunction(oldWidth=>{
      const frame=document.querySelector(".region-frame.is-theory[data-region-id=reg_sampling]");
      return frame && frame.getBoundingClientRect().width>oldWidth*1.15 &&
        document.querySelector(".pdf-reader[data-text-ready=true]");
    },at.width);
    await paper.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done()))));
    const initial=await paper.boundingBox();
    await waitStatus(paper,"reg_sampling");
    const move=bar.locator(".block-move");
    const [x,y]=await center(move);
    await drag([x,y],[x-22,y+12],async()=>{
      await q(".block-preview canvas").waitFor();
      assert.equal(registry(),clean);
      await page.keyboard.press("Escape");
    });
    sameBox(initial,await paper.boundingBox(),0,0);
    assert.equal(registry(),clean);
    await waitStatus(paper,"reg_sampling");
    const [mx,my]=await center(move);
    await drag([mx,my],[mx-26,my+20],async()=>{
      await q(".draft-caption").filter({hasText:"移动原文块"}).waitFor();
      await capture("move");
    });
    sameBox(initial,await paper.boundingBox(),-26,20);
    assert.equal(await paper.getAttribute("data-connection-count"),"2");
    assert.equal(registry().match(/region_id: reg_sampling/g)?.length,2);
    await undo();
    sameBox(initial,await paper.boundingBox(),0,0);

    // Single click on the block action opens the detail field. Cancelling
    // the second step never leaves a new symbol or an unlinked code block.
    await waitStatus(paper,"reg_sampling");
    await bar.getByRole("button",{name:"细分原文块"}).click();
    await q(".detail-dialog").waitFor();
    await page.keyboard.press("Escape");
    await q(".detail-dialog").waitFor({state:"hidden"});
    await page.keyboard.press("Escape");
    const modal=q(".detail-dialog"),image=modal.locator("canvas"),title=modal.locator('input[type=text]');
    const beginParam=async()=>{
      await waitStatus(paper,"reg_sampling");
      await bar.locator(".bind-variable").click();
      await modal.getByText("吸附文字",{exact:true}).waitFor();
      await image.press("Home");
      let n=0;
      while(await title.getAttribute("placeholder")!=="T" && ++n<90) await image.press("ArrowRight");
      assert.ok(n<90);
      const target=await center(modal.locator(".selection"));
      await image.press("Home");
      await page.mouse.click(...target);
      assert.equal(await title.getAttribute("placeholder"),"T");
      await capture("first-step");
      await modal.locator('button[type=submit]').click();
      await b("取消配对").waitFor();
      await q(".pending-symbol").waitFor();
      assert.match(await q(".block-context").innerText(),/第 2 步.*T/);
    };
    await beginParam();
    await page.keyboard.press("Escape");
    await q(".pending-symbol").waitFor({state:"hidden"});
    assert.equal(registry(),clean);
    await beginParam();
    const row=txt=>q(".source-editor-root .view-line").filter({hasText:txt}).first();
    const word=await row("i_0 = tf.constant(self.num_timesteps - 1").evaluate(el=>{
      const walker=document.createTreeWalker(el,NodeFilter.SHOW_TEXT);
      while(walker.nextNode()){
        const node=walker.currentNode;
        const i=node.textContent.indexOf("num_timesteps");
        if(i<0)continue;
        const range=document.createRange();
        range.setStart(node,i);range.setEnd(node,i+"num_timesteps".length);
        return range.getBoundingClientRect().toJSON();
      }
    });
    assert.ok(word);
    const point=[word.left+word.width/2,word.top+word.height/2];
    await page.mouse.move(...point);
    await q(".word-preview").waitFor();
    await capture("second-step");
    await page.emulateMedia({reducedMotion:"no-preference"});
    await observeParameter(page);
    await page.mouse.click(...point);
    await q(".parameter-badge").nth(1).waitFor();
    await checkParameterCue(page,["theory","code"]);
    assert.equal(await q(".pending-symbol").count(),0);
    const unlabeled=registry();
    await q(".wire-remark").click();
    await input.waitFor();
    assert.equal(await input.inputValue(),"");
    assert.ok(await input.evaluate(node=>document.activeElement===node));
    const meaning="T 是反向采样的总步数。";
    await page.keyboard.insertText(meaning);
    await capture("parameter-remark");
    await page.keyboard.press("Control+Enter");
    const newNote=q(".margin-note").filter({hasText:meaning});
    await newNote.waitFor();
    assert.match(await newNote.innerText(),/L194/);
    assert.equal(await newNote.locator("strong").innerText(),"T · L194");
    const afterUndo=await onParameterNote?.({root,meaning,
      linkId:await q(".parameter-badge").first().getAttribute("data-link-id")});
    await undo();
    await newNote.waitFor({state:"hidden"});
    assert.equal(registry(),unlabeled,"a parameter remark is independent of the pair");
    await afterUndo?.();
    await page.keyboard.press("Escape");
    await page.mouse.move(35,33);
    await sleep(550);
    const link=await q(".parameter-badge").first().getAttribute("data-link-id");
    assert.ok(link);
    assert.equal(await q('path[data-link-id="'+link+'"]').count(),0);
    const badge=async (side)=>{
      const mark=q('.parameter-badge[data-side="'+side+'"]');
      const symbol=q(".region-frame.is-"+side+"[data-parameter]");
      const [bx,by]=await center(mark),box=await symbol.boundingBox();
      assert.equal(await mark.getAttribute("data-near"),"true");
      const gap=Math.hypot(Math.max(0,box.x-bx,bx-box.x-box.width),Math.max(0,box.y-by,by-box.y-box.height));
      assert.ok(gap<=50 && gap>=8,side+" badge must be near its symbol without covering it");
      return mark.innerText();
    };
    assert.equal(await badge("theory"),await badge("code"));
    assert.match(registry(),/symbol: num_timesteps/);
    assert.match(registry(),/parent_id: reg_sampling/);
    assert.equal(await b("查看卡片 T").count(),0,"an unannotated parameter must not look like a note");
    await capture("paired");
    const paired=registry();
    const child=q(".region-frame.is-theory[data-parameter]");
    const childPos=await child.boundingBox();
    await waitStatus(paper,"reg_sampling");
    const [px,py]=await center(move);
    const chip=q(".parameter-badge[data-side=theory]").first();
    const chipPos=await chip.boundingBox();
    await drag([px,py],[px-16,py+12],async()=>{
      await q(".block-preview canvas").waitFor();
      sameBox(childPos,await child.boundingBox(),-16,12);
      sameBox(chipPos,await chip.boundingBox(),-16,12);
      assert.equal(registry(),paired);
    });
    sameBox(initial,await paper.boundingBox(),-16,12);
    sameBox(childPos,await child.boundingBox(),-16,12);
    await undo();
    assert.equal(registry(),paired);
    await undo();
    assert.equal(registry(),clean,"one undo must remove both the new symbol and its mapping");

    // A rectangular code selection no longer expands to fill the editor.
    await q("[data-tool=draw]").click();
    const a=await row("img_final = tf.while_loop(").boundingBox();
    const z=await row("self.p_sample(denoise_fn=").boundingBox();
    const start=a.x+38;
    await drag([start,a.y+7],[start+170,z.y+8]);
    const loose=q(".is-code.is-loose");
    await loose.waitFor();
    const cropped=await loose.boundingBox();
    assert.ok(Math.abs(cropped.width-170)<1 && Math.abs(cropped.x-start)<1);
    assert.match(registry(),/start: 197\s+end: 201/);
    const id=await loose.getAttribute("data-link-id");
    await page.keyboard.press("Escape");
    await waitStatus(loose,id);
    assert.match(await bar.innerText(),/未关联.*连线/);
    await capture("rectangle");
    const [cx,cy]=await center(move);
    await drag([cx,cy],[cx+20,cy-2*a.height]);
    sameBox(cropped,await loose.boundingBox(),20,-2*a.height);
    assert.match(registry(),/start: 195\s+end: 199/);
    await undo();
    sameBox(cropped,await loose.boundingBox(),0,0);
    const current=registry();
    await q("#project-switcher-button").click();
    await page.getByRole("menuitem",{name:"关闭项目"}).click();
    await q(".recent-row").first().click();
    await q(".reading-desk").waitFor();
    if(!await q(".index-card").filter({hasText:"反向采样"}).count()) await q(".index-document").filter({hasText:"ddpm.pdf"}).first().click();
    await q(".index-card").filter({hasText:"反向采样"}).first().click();
    await loose.waitFor();
    await sleep(460);
    assert.ok(Math.abs((await loose.boundingBox()).width-170)<1);
    assert.equal(registry(),current);

    // Some imports have only connection notes. Clearing the parent card must
    // reveal the old mirrored note, with no extra click and no blank article.
    await waitStatus(paper,"reg_sampling");
    await bar.getByRole("button",{name:"编辑原文块笔记"}).click();
    const cardInput=q(".region-card.is-note textarea");
    await cardInput.waitFor();
    await cardInput.fill("");
    await b("保存卡片").click();
    await note.waitFor({state:"hidden"});
    const loopNote=q('.margin-note[data-note-id="link-note:lnk_loop"]');
    await loopNote.filter({hasText:"从高斯噪声开始"}).waitFor();
    await remark.filter({hasText:"屏蔽额外噪声"}).waitFor();
    assert.equal(await q(".margin-note").count(),2);
    await capture("connection-only");
    await undo();
    await note.waitFor();
    await loopNote.waitFor({state:"hidden"});
    assert.equal(registry(),current,"undo must restore the original note and its duplicate suppression");
    await checkNoteFiles({page,bar,waitStatus,capture});
    assert.equal(registry(),current);
    console.log("Paper actions, notes, two-way jump, safe detach, family move, atomic pairing and rectangle round-trip passed.");
    files.forEach((f,i)=>assert.deepEqual(readFileSync(f),originals[i]));
  }catch(error){
    console.log("Last tool state",await q(".block-strip").innerText(),await q(".block-quick-actions").allTextContents());
    await capture("failed");
    throw error;
  }
}
