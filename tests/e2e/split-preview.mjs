import assert from "node:assert/strict";
import path from "node:path";
import {openSampling,waitForSamplingLayout} from "./block-continuity.mjs";

// Drive the real divider. The ruler, settled column width, PDF raster and
// source layout are sampled separately, including a cancelled preview.
export default async function run(h) {
  const {page,shot}=h;
  const check=await openSampling(h);
  const q=s=>page.locator(s).first();
  const handle=q(".unified-divider");
  const guide=q(".split-guide");
  const column=async ()=>(await q("#unified-theory-pane").boundingBox()).width;
  const snapshot=async name=>shot(path.join(process.env.HERON_E2E_SHOTS,name+".png"));
  const measure=await page.evaluateHandle(()=>{
    let start,previous,request;
    let frames=[], missing=new Set();
    const q=s=>document.querySelector(s);
    function sample(){
      const now=performance.now();
      if(previous) frames.push(Math.round(now-previous));
      previous=now;
      if(!q('.pdf-page[data-page="3"] canvas[data-paper-ready=true]'))missing.add("paper");
      if(!q(".margin-note"))missing.add("margin");
      for(const link of ["lnk_step","lnk_loop"]){
        if(!q('.unified-connectors path[data-link-id="'+link+'"]'))missing.add(link);
      }
      request=requestAnimationFrame(sample);
    }
    return {
      begin(){frames=[];previous=0;start=performance.now();sample();},
      finish(){
        cancelAnimationFrame(request);
        return {elapsed:Math.round(performance.now()-start),frames:frames.length,
                maxGap:Math.max(0,...frames),missing:[...missing]};
      }
    };
  });
  const start=()=>measure.evaluate(rec=>rec.begin());
  const end=async label=>{
    const stats=await measure.evaluate(rec=>rec.finish());
    console.log(label,stats);
    assert.deepEqual(stats.missing,[]);
  };
  const drag=async delta=>{
    const b=await handle.boundingBox();
    const x=b.x+b.width/2,y=b.y+b.height*.73;
    await page.mouse.move(x,y);
    const hit=await page.evaluate(([x,y])=>document.elementFromPoint(x,y)?.classList[0],[x,y]);
    assert.ok(["unified-divider","rail-wire"].includes(hit),"divider covered by "+hit);
    await page.mouse.down();
    const width=await column();
    await start();
    await page.mouse.move(x+delta,y,{steps:40});
    try { await guide.waitFor({timeout:2400}); }
    catch (error) {
      await snapshot("split-missing");
      console.log("divider at press",hit,"window focused",await page.evaluate(()=>document.hasFocus()));
      throw error;
    }
    const g=await guide.boundingBox();
    assert.ok(Math.abs(g.x+g.width/2-x-delta)<1.5,"the divider guide must track the pointer");
    assert.ok(Math.abs(await column()-width)<1,"an uninterrupted drag should not be rewrapping code");
    await end("moving");
  };
  const layout=async width=>{
    await page.waitForFunction(width=>Math.abs(document.querySelector("#unified-theory-pane")
      .getBoundingClientRect().width-width)<1.5,width);
    await waitForSamplingLayout(page);
    await page.waitForFunction(()=>{
      const code=document.querySelector(".source-editor-root");
      const editor=code?.querySelector(".monaco-editor");
      return editor && Math.abs(code.getBoundingClientRect().width-editor.getBoundingClientRect().width)<2;
    });
  };
  try {
    await waitForSamplingLayout(page);
    const baseline=await column();
    await drag(130);
    await start();
    await layout(baseline+130);
    await end("pause and preview");
    await snapshot("split-hold");
    await page.keyboard.press("Escape");
    await page.mouse.up();
    await guide.waitFor({state:"detached"});
    await layout(baseline);
    await drag(-106);
    await start();
    await page.mouse.up();
    await guide.waitFor({state:"detached"});
    await layout(baseline-106);
    await end("release to stable paper and source");
    await snapshot("split-release");
    await handle.dblclick({position:{x:3,y:440}});
    await layout(baseline);
    // A second contact can lose capture while the first still controls
    // the divider. Keyboard nudges cannot implicitly commit its preview.
    await handle.focus();
    await drag(64);
    await handle.dispatchEvent("lostpointercapture",{pointerId:98,pointerType:"touch"});
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("Home");
    assert.equal(await guide.isVisible(),true);
    await page.keyboard.press("Escape");
    await page.mouse.up();
    await guide.waitFor({state:"detached"});
    await layout(baseline);
    // A browser can coalesce the last few moves into the up position.
    // Activate real pointer capture, then deliver a final coordinate that
    // reverses a proposed collapse without a second move.
    const b=await handle.boundingBox();
    const x=b.x+b.width/2,y=b.y+b.height*.73;
    const pointer=await handle.evaluateHandle(el=>{
      const press={};
      el.addEventListener("pointerdown",e=>press.pointerId=e.pointerId,{once:true});
      return press;
    });
    try {
      await page.mouse.move(x,y);
      await page.mouse.down();
      await page.mouse.move((await q(".unified-panes").boundingBox()).x+30,y,{steps:8});
      assert.match(await guide.innerText(),/收起原文/);
      await handle.evaluate((el,{pointer,clientX,clientY})=>
        el.dispatchEvent(new PointerEvent("pointerup",{
          pointerId:pointer.pointerId,bubbles:true,clientX,clientY,pointerType:"mouse"
        })),{pointer,clientX:x+78,clientY:y});
    } finally {
      await page.mouse.up();
      await pointer.dispose();
    }
    await layout(baseline+78);
    await handle.dblclick({position:{x:3,y:440}});
    await layout(baseline);
    check();
  } finally {
    await measure.dispose();
  }
}
