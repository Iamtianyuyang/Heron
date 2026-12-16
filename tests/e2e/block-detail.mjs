import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync} from "node:fs";
import {seed} from "./research-resume.mjs";
import {observeParameter,checkParameterCue} from "./block-feedback.mjs";

export default async function({page,setViewport,shot,sleep}){
  const {root,source}=seed();
  const yaml=path.join(root,"theory/links.yaml");
  const registry=()=>readFileSync(yaml,"utf8");
  const original=readFileSync(source);
  const q=s=>page.locator(s);
  const b=name=>page.getByRole("button",{name,exact:true});
  const take=n=>shot(path.join(process.env.HERON_E2E_SHOTS,"detail-"+n+".png"));
  const drag=async(x,y,X,Y)=>{
    await page.mouse.move(x,y);
    await page.mouse.down();
    await page.mouse.move(X,Y,{steps:15});
    await page.mouse.up();
    await sleep(470);
  };
  const box=async el=>{await el.waitFor();const r=await el.boundingBox();assert.ok(r?.width);return r;};
  const center=async el=>{const r=await box(el);return [r.x+r.width/2,r.y+r.height/2];};
  page.setDefaultTimeout(9700);
  try{
    await setViewport(1920,1060);
    await q(".recent-row").first().click();
    await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
    await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
    await q(".index-card").filter({hasText:"反向采样"}).click();
    const outer=q('.region-frame.is-theory[data-region-id="reg_sampling"]');
    await outer.waitFor();
    await sleep(480);
    await q("[data-tool=draw]").click();
    const r=await box(outer);
    await drag(r.x+9,r.y+9,r.x+r.width-8,r.y+r.height-8);
    await b("细分").click();
    const parentSaved=registry();
    const parentId=await q(".region-frame.is-picked.is-theory").getAttribute("data-region-id");
    const modal=q(".detail-dialog[open]");
    const image=modal.locator("canvas");
    await modal.getByText("吸附文字",{exact:true}).waitFor();
    const crop=await box(image);
    assert.ok(crop.width>240 && crop.height>60);
    const title=modal.locator('input[type="text"]');
    await image.press("Home");
    await image.press("Shift+ArrowRight");
    await take("keys");
    await page.keyboard.press("Escape");
    await modal.waitFor({state:"hidden"});
    assert.equal(registry(),parentSaved);
    await b("细分").click();
    await modal.getByText("吸附文字",{exact:true}).waitFor();
    await image.press("Home");
    let n=0;
    while(await title.getAttribute("placeholder")!=="T" && ++n<80) await image.press("ArrowRight");
    assert.ok(n<80,"T should be present in the sampling algorithm");
    const target=await center(modal.locator(".selection"));
    await image.press("Home");
    await page.mouse.click(...target);
    assert.equal(await title.getAttribute("placeholder"),"T");
    await title.fill("初始时间步 T");
    await take("symbol");
    await b("添加子块").click();
    await modal.waitFor({state:"hidden"});
    const child=q('.region-frame.is-picked.is-theory:not([data-region-id="'+parentId+'"])');
    await child.waitFor();
    const id=await child.getAttribute("data-region-id");
    // A normal port is wider than a subscript. Keep the actual selected glyph visible.
    const glyph=await box(child);
    assert.ok(glyph.width<16);
    const port=child.locator(".region-frame-tab");
    assert.equal(await port.evaluate(el=>getComputedStyle(el,"::before").display),"none");
    assert.match(await q(".block-context").innerText(),/配对变量/);
    await take("selected-glyph");
    const part=registry().split("- id: "+id)[1]?.split("\n- id:")[0];
    assert.match(part,/parent_id: paper_/);
    assert.match(part,/label: 初始时间步 T/);
    assert.match(part,/text: T\b/);
    await b("细分").click();
    await b("上一级").click();
    await modal.getByRole("button",{name:"初始时间步 T"}).click();
    await modal.locator('canvas[data-sharp="true"]').waitFor();
    await take("subscript");
    await b("选中此块").click();
    await modal.waitFor({state:"hidden"});
    assert.equal(await child.getAttribute("data-region-id"),id);
    const line=q(".source-editor-root .view-line").filter({hasText:"i_0 = tf.constant(self.num_timesteps - 1"}).first();
    const measureWord=async row=>row.evaluate(el=>{
      const walker=document.createTreeWalker(el,NodeFilter.SHOW_TEXT);
      while(walker.nextNode()){
        const node=walker.currentNode;
        const index=node.textContent.indexOf("num_timesteps");
        if(index<0) continue;
        const range=document.createRange();
        range.setStart(node,index);
        range.setEnd(node,index+"num_timesteps".length);
        return range.getBoundingClientRect().toJSON();
      }
    });
    const word=await measureWord(line);
    assert.ok(word);
    const beforePair = registry();
    await page.keyboard.down("Alt");
    await drag(word.left+.4,word.top+1,word.right-.4,word.bottom-1);
    await page.keyboard.up("Alt");
    const implementation=q(".region-frame.is-code.is-loose[data-precise=true]");
    const symbolBox=await box(implementation);
    assert.ok(symbolBox.width<=word.width+22 && symbolBox.height<=word.height+20);
    assert.ok(Math.abs(symbolBox.y-word.top)<12);
    await implementation.waitFor();
    await drag(...await center(q('.region-frame[data-region-id="'+id+'"].is-theory .region-frame-tab')),...await center(implementation));
    await b("解除配对").waitFor();
    const paperMark=q('.region-frame.is-theory[data-region-id="'+id+'"]');
    const codeMark=q('.region-frame.is-code[data-region-id="'+id+'"]');
    const verifyPair=async()=>{
      await q(".region-frame.is-code[data-parameter]").waitFor();
      const number=await paperMark.getAttribute("data-parameter");
      const link=await codeMark.getAttribute("data-link-id");
      assert.ok(number && link);
      assert.equal(await codeMark.getAttribute("data-parameter"),number);
      assert.equal(await q('.parameter-badge[data-link-id="'+link+'"]').count(),2);
      assert.equal(await q('path[data-link-id="'+link+'"]').count(),0,"no long wire or hidden hit surface");
      assert.ok(await q('.unified-connectors path').count()>=1,"parent still linked");
    };
    await verifyPair();
    const targetLink=registry().split("region_id: "+id)[1]?.split("\n- id:")[0];
    assert.match(targetLink,/start: 194\b/);
    assert.match(targetLink,/end: 194\b/);
    assert.match(targetLink,/symbol: num_timesteps/);
    assert.match(targetLink,/snippet: num_timesteps/);
    assert.ok(targetLink.includes("start_column:"));
    assert.ok(!targetLink.includes("p_sample_loop_trajectory"));
    assert.match(registry(),/region_id: reg_sampling/);
    await b("撤销标注").click();
    await implementation.waitFor();
    await b("撤销标注").click();
    await implementation.waitFor({state:"hidden"});
    assert.equal(registry(),beforePair);
    const pair=async()=>{
      await page.mouse.click(...await center(paperMark));
      await b("配对变量").click();
      await b("取消配对").waitFor();
      await page.mouse.move(word.left+word.width*.5,word.top+word.height/2);
      await q(".block-preview .word-preview").waitFor();
      assert.equal(await q(".wire-preview").count(),0);
    };
    await pair();
    await page.keyboard.press("Escape");
    await q(".block-preview").waitFor({state:"hidden"});
    assert.equal(registry(),beforePair);
    await q("[data-tool=draw]").click();
    await pair();
    await page.mouse.click(word.left+word.width*.5,word.top+word.height/2);
    await b("解除配对").waitFor();
    await verifyPair();
    assert.match(registry(),/symbol: num_timesteps/);
    const afterPair=registry();
    await b("撤销标注").click();
    await codeMark.waitFor({state:"hidden"});
    assert.equal(registry(),beforePair,"single undo removes the new endpoint and its pair");
    await b("重做标注").click();
    await verifyPair();
    assert.equal(registry(),afterPair);
    await page.emulateMedia({reducedMotion:"no-preference"});
    await page.keyboard.press("Escape");
    await page.mouse.move(...await center(codeMark));
    await q(".region-frame.is-theory[data-parameter].is-matched").waitFor();
    await take("connected");
    await page.mouse.move(...await center(paperMark));
    await q(".region-frame.is-code[data-parameter].is-matched").waitFor();
    const codeBadge=q('.parameter-badge[data-side="code"]').first();
    const paperBadge=q('.parameter-badge[data-side="theory"]').first();
    await page.mouse.move(30,30);
    await sleep(530);
    if(await page.evaluate(()=>matchMedia("(hover:hover) and (pointer:fine)").matches)) {
      await observeParameter(page);
      await codeBadge.hover();
      await sleep(190);
      await checkParameterCue(page,["theory"]);
      await observeParameter(page);
      await checkParameterCue(page,[]); // No looping while the pointer rests.
      await page.mouse.move(30,30);
    }
    await observeParameter(page);
    await codeBadge.click();
    await checkParameterCue(page,["theory"]);
    await observeParameter(page);
    await paperBadge.click();
    await checkParameterCue(page,["code"]);
    await page.keyboard.press("Escape");
    await observeParameter(page);
    await codeBadge.press("Enter");
    await checkParameterCue(page,[]);
    await page.keyboard.press("Escape");
    await page.emulateMedia({reducedMotion:"reduce"});
    await observeParameter(page);
    await paperBadge.click();
    await checkParameterCue(page,[]);
    await b("解除配对").waitFor();
    await page.keyboard.press("Escape");
    await page.emulateMedia({reducedMotion:"no-preference"});
    // Resizing an existing identifier adjusts its columns, keeps the line and the shared badge.
    const cell=word.width/"num_timesteps".length;
    await q("[data-tool=draw]").click();
    await page.mouse.click(...await center(codeMark));
    const [edgeX,edgeY]=await center(codeMark.locator("[data-resize-edge=e]"));
    await drag(edgeX,edgeY,edgeX+4*cell,edgeY+8);
    // The old mark remains visible while the desktop saves the updated anchor.
    // Wait for that same occurrence to reflect the extra four columns.
    await page.waitForFunction(({id,width})=>{
      const mark=document.querySelector('.region-frame.is-code[data-region-id="'+id+'"]');
      return !!mark && Math.abs(mark.getBoundingClientRect().width-width)<2;
    },{id,width:symbolBox.width+4*cell});
    await verifyPair();
    assert.equal(registry().match(/snippet: num_timesteps - 1/g)?.length,2);
    assert.ok(Math.abs((await box(codeMark)).width-symbolBox.width-4*cell)<2);
    await b("撤销标注").click();
    await sleep(450);
    assert.equal(registry(),afterPair);
    // A second expression on the same line must not push its badge into the line number.
    if(await q("[data-tool=draw]").getAttribute("aria-pressed")!=="true") await q("[data-tool=draw]").click();
    await pair();
    const y=word.top+word.height/2;
    await drag(word.left+.2,y,word.right+4*cell-.2,y);
    await q('.parameter-badge[data-side="code"]').nth(1).waitFor();
    assert.match(registry(),/snippet: num_timesteps - 1/);
    await page.keyboard.press("Escape");
    await take("two-parameters");
    for(const side of ["theory","code"]){
      const badges=q('.parameter-badge[data-side="'+side+'"]');
      assert.equal(await badges.count(),2);
      const [first,next]=await Promise.all([center(badges.first()),center(badges.last())]);
      assert.ok(Math.abs(first[0]-next[0])>=18 || Math.abs(first[1]-next[1])>=18,"both marks must be separately clickable");
      const occurrences=await q(".region-frame.is-"+side+"[data-parameter]").evaluateAll(nodes=>
        nodes.map(node=>node.getBoundingClientRect().toJSON()));
      for (const [x,y] of [first,next]) {
        assert.ok(occurrences.every(r=>x+8<=r.left || x-8>=r.right || y+8<=r.top || y-8>=r.bottom),"no marker may cover either expression");
      }
      assert.ok(await q('.parameter-badge[data-side="'+side+'"][data-near="true"]').count()>=1,"use the available local gap");
      assert.equal(await q("path[data-link-id='"+await badges.last().getAttribute("data-link-id")+"']").count(),0);
    }
    await b("撤销标注").click();
    await q('.parameter-badge[data-side="code"]').nth(1).waitFor({state:"hidden"});
    assert.equal(registry(),afterPair);
    await q("#project-switcher-button").click();
    await page.getByRole("menuitem",{name:"关闭项目"}).click();
    await q(".recent-row").first().click();
    await q(".reading-desk").waitFor();
    if(!await q(".index-card").filter({hasText:"反向采样"}).count()) await q(".index-document").filter({hasText:"ddpm.pdf"}).first().click();
    await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
    await q(".index-card").filter({hasText:"反向采样"}).first().click();
    await paperMark.waitFor();
    await verifyPair();
    assert.equal(registry(),afterPair);
    // Center the implementation before verifying the wrapped-row bounds.
    await q(".index-card").filter({hasText:"初始时间步 T"}).first().click();
    await sleep(420);
    await setViewport(960,720);
    await sleep(760);
    const compactWord=await measureWord(q(".source-editor-root .view-line").filter({hasText:"num_timesteps"}).first());
    const small=await box(codeMark);
    await take("narrow");
    assert.ok(compactWord);
    assert.ok(Math.abs(small.y+small.height/2-compactWord.top-compactWord.height/2)<3 &&
      small.height<=compactWord.height+8 && Math.abs(small.x+3-compactWord.left)<2,
      "a soft-wrapped line should mark only the matching visual row");
    await verifyPair();
    const crossings=await page.evaluate(()=>{
      const note=document.querySelector('.parameter-badge[data-side="theory"]').getBoundingClientRect();
      return Array.from(document.querySelectorAll(".unified-connectors path[data-link-id]")).filter(path=>{
        const matrix=path.getScreenCTM();
        for(let i=0;i<=path.getTotalLength();i+=2) {
          const point=path.getPointAtLength(i).matrixTransform(matrix);
          if(point.x>note.left-1 && point.x<note.right+1 && point.y>note.top-1 && point.y<note.bottom+1) return true;
        }
        return false;
      }).map(p=>p.dataset.linkId);
    });
    // Activating the number should find an offscreen occurrence without moving the paper.
    const paperScroll=await q(".pdf-reader").evaluate(el=>el.scrollTop);
    await page.mouse.move(...await center(codeMark));
    await q(".block-quick-actions").waitFor();
    for (let step=0;step<12 && await codeMark.isVisible();step++) {
      await page.mouse.wheel(0,140);
      await sleep(105);
    }
    await codeMark.waitFor({state:"hidden"});
    await observeParameter(page);
    await q('.parameter-badge[data-side="theory"]').first().click();
    await codeMark.waitFor();
    await checkParameterCue(page,["code"]);
    assert.ok(Math.abs(await q(".pdf-reader").evaluate(el=>el.scrollTop)-paperScroll)<1);
    assert.equal(registry(),afterPair);
    await page.keyboard.press("Escape");
    await sleep(240);
    await take("returned-by-number");
    const badge=q('.parameter-badge[data-side="code"]').first();
    const codeTop=(await box(codeMark)).y;
    await page.mouse.move(206,315);
    await page.mouse.wheel(0,365);
    await paperMark.waitFor({state:"hidden"});
    await badge.focus();
    await page.keyboard.press("Enter");
    await b("解除配对").waitFor();
    await paperMark.waitFor();
    await sleep(420);
    assert.ok(Math.abs((await box(codeMark)).y-codeTop)<1,"reverse return keeps the editor in place");
    assert.equal(registry(),afterPair);
    await b("解除配对").click();
    await q(".is-code.is-loose[data-precise=true]").waitFor();
    assert.equal(await q(".parameter-badge").count(),0);
    assert.ok(registry().includes(id),"detaching leaves the original symbol");
    assert.deepEqual(crossings,[],"a block curve must not look attached to a parameter number");
    assert.deepEqual(readFileSync(source),original);
    console.log("DDPM p4 · T and num_timesteps. Pairing, column resize, two marks, wrapping, reload, clearance and two-way return checked.");
  }catch(error){
    await take("failed");
    console.error((await q("body").innerText()).slice(0,640));
    throw error;
  }
}
