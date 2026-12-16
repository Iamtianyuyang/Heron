import assert from "node:assert/strict";

// Reuse the actual sampling block in block-actions, including the two different
// notes on that block. Interact with the same controls a reader can see.
export async function checkQuickRemarks({page,bar,paper,code,waitStatus,capture,registry,undo}) {
  const input=page.getByLabel("备注内容",{exact:true});
  const composer=page.locator(".link-remark");
  const quick=bar.locator(":scope > .block-remark");
  const active=selector=>composer.locator('[data-link-id="'+selector+'"]');
  const before=registry();
  await page.locator('.index-target[data-link-id="lnk_loop"]').click();
  await page.locator(".pair-code strong").filter({hasText:"p_sample_loop"}).waitFor();
  await page.waitForTimeout(440);
  const position=await paper.boundingBox();
  await waitStatus(paper,"reg_sampling");
  assert.equal(await quick.count(),1,"No extra target menu to write a note");
  await quick.click();
  await input.waitFor();
  assert.equal(await page.locator(".block-targets,dialog[open]").count(),0);
  assert.ok(await input.evaluate(el=>el===document.activeElement));
  assert.equal(await active("lnk_loop").getAttribute("aria-pressed"),"true");
  assert.match(await input.inputValue(),/从高斯噪声开始/);
  await active("lnk_step").click();
  assert.match(await input.inputValue(),/屏蔽额外噪声/);
  assert.ok(await input.evaluate(el=>el===document.activeElement));
  const text="单步采样，最后一步保留均值。";
  await input.fill(text);
  assert.ok(await active("lnk_loop").isDisabled(),"never move a draft onto a different link");
  await capture("quick-remark");
  await page.keyboard.press("Control+Enter");
  await composer.waitFor({state:"hidden"});
  await page.locator('[data-note-id="link-note:lnk_step"]').filter({hasText:text}).waitFor();
  assert.ok(registry().includes(text));
  assert.deepEqual(await paper.boundingBox(),position);
  await undo();
  assert.equal(registry(),before);
  await waitStatus(code,"lnk_loop");
  await quick.click();
  await input.waitFor();
  assert.match(await input.inputValue(),/从高斯噪声开始/);
  await input.fill("不保存");
  const outside=page.locator(".brand-name");
  await outside.click();
  assert.equal(await input.inputValue(),"不保存","clicking away must keep a draft in view");
  await input.click();
  await page.keyboard.press("Escape");
  await composer.waitFor({state:"hidden"});
  assert.equal(registry(),before);
  await page.locator(".pair-remark").click();
  await input.waitFor();
  assert.ok(await input.evaluate(el=>el===document.activeElement));
  await outside.click();
  await composer.waitFor({state:"hidden"});
  await waitStatus(paper,"reg_sampling");
  await bar.getByRole("button",{name:"编辑原文块笔记"}).click();
  const card=page.locator(".region-card.is-quick textarea");
  await card.waitFor();
  assert.ok(await card.evaluate(el=>el===document.activeElement));
  const original=await card.inputValue();
  await card.fill("还在写的原文笔记");
  await outside.click();
  assert.equal(await card.inputValue(),"还在写的原文笔记");
  await card.fill(original);
  await outside.click();
  await card.waitFor({state:"hidden"});
  assert.equal(registry(),before);
}

export async function checkNoteFiles({page,bar,waitStatus,capture}) {
  const frame=page.locator(".region-frame.is-theory[data-region-id=reg_forward]");
  await page.locator(".index-card").filter({hasText:"前向加噪"}).first().click();
  await frame.waitFor();
  await page.waitForTimeout(420);
  await waitStatus(frame,"reg_forward");
  await bar.locator(":scope > .block-remark").click();
  const choices=page.locator(".remark-targets button");
  await choices.last().waitFor();
  assert.deepEqual((await choices.allTextContents()).map(s=>s.trim()).sort(),
    ["L101 · diffusion_utils_2.py","L106 · diffusion_utils.py"]);
  await choices.filter({hasText:"L101"}).click();
  assert.match(await page.locator("#remark-context").innerText(),/q_sample.*diffusion_utils_2\.py/);
  assert.ok(await choices.evaluateAll(nodes=>nodes.every(n=>n.scrollWidth<=n.clientWidth)));
  await capture("same-symbol");
  await page.keyboard.press("Escape");
  await page.locator(".link-remark").waitFor({state:"hidden"});
}

// Record painted motion on the inner number, not Vue state or a fake click.
export async function observeParameter(page) {
  await page.evaluate(()=>{
    const frames=[];
    window.parameterFrames=frames;
    const tick=()=>{
      for(const badge of document.querySelectorAll(".parameter-badge")) {
        const chip=badge.querySelector(".parameter-chip");
        if(!chip)continue;
        const a=badge.getBoundingClientRect(),b=chip.getBoundingClientRect();
        frames.push({side:badge.dataset.side,id:badge.dataset.linkId,
          scale:b.width/a.width,hitWidth:a.width,x:a.x,y:a.y,
          raised:a.y+a.height/2-b.y-b.height/2});
      }
      if(window.parameterFrames===frames && frames.length<360)requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
}

export async function checkParameterCue(page,sides) {
  await page.waitForTimeout(480);
  const frames=await page.evaluate(()=>{
    const values=window.parameterFrames;
    delete window.parameterFrames;
    return values;
  });
  for(const side of ["theory","code"]) {
    const hits=frames.filter(f=>f.side===side);
    assert.ok(hits.length>2,side+" number is visible");
    const moved=hits.filter(f=>f.scale>1.05 && f.raised>1);
    assert.equal(moved.length>0,sides.includes(side),side+" should cue only when targeted");
    assert.ok(hits.every(f=>f.hitWidth===hits[0].hitWidth),"motion cannot resize the hit target");
    assert.ok(Math.abs(hits.at(-1).scale-1)<.01 && Math.abs(hits.at(-1).raised)<.1);
  }
}
