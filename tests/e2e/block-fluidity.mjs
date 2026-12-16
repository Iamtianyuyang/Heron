import assert from "node:assert/strict";
import path from "node:path";
import {openSampling} from "./block-continuity.mjs";

// Count avoidable layout reads and paints instead of imposing a frame rate
// on the host running this test. All input goes through the desktop WebView.
export default async function run(helpers) {
  const {page,sleep,shot}=helpers;
  const verify=await openSampling(helpers);
  const q=s=>page.locator(s).first();
  const snap=name=>shot(path.join(process.env.HERON_E2E_SHOTS,name+".png"));
  const xy=async (el,x=.5,y=.5)=>{
    await el.waitFor();
    const b=await el.boundingBox();
    return [b.x+x*b.width,b.y+y*b.height];
  };
  const paper=q(".region-frame.is-theory[data-region-id=reg_sampling]");
  const code=q(".region-frame.is-code[data-link-id=lnk_loop]");
  const port=paper.locator(".region-frame-tab");
  const counters=await page.evaluateHandle(()=>{
    let reads=0,paints=0,moves=0,fragments=0,largeClears=0;
    const rect=Element.prototype.getBoundingClientRect;
    const clear=CanvasRenderingContext2D.prototype.clearRect;
    const move=()=>moves++;
    window.addEventListener("pointermove",move,true);
    Element.prototype.getBoundingClientRect=function(){
      if(this.classList.contains("monaco-editor"))reads++;
      if(this.classList.contains("theory-region-mark"))fragments++;
      return rect.call(this);
    };
    CanvasRenderingContext2D.prototype.clearRect=function(...args) {
      if(this.canvas.closest(".gesture-canvas")) {
        paints++;
        if(args[2]*args[3]>500000)largeClears++;
      }
      return clear.apply(this,args);
    };
    return {
      reset(){reads=paints=moves=fragments=largeClears=0;},
      result(){return {reads,paints,moves,fragments,largeClears};},
      restore(){
        window.removeEventListener("pointermove",move,true);
        Element.prototype.getBoundingClientRect=rect;
        CanvasRenderingContext2D.prototype.clearRect=clear;
      }
    };
  });
  const probe=async end=>{
    await sleep(160);
    await counters.evaluate(c=>c.reset());
    await page.mouse.move(...end,{steps:32});
    await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
    const stats=await counters.evaluate(c=>c.result());
    assert.ok(stats.moves>=12);
    return stats;
  };
  const cancel=async()=>{
    await page.keyboard.press("Escape");
    await page.mouse.up();
    await page.mouse.move(30,30);
    await sleep(220);
    verify();
  };
  try{
    // Once a grip is captured the paper does not reflow. Re-reading every
    // PDF word or clearing both panes on each move is unnecessary.
    const note=q('.margin-note[data-note-id="link-note:lnk_step"]');
    const [nx,ny]=await xy(note.locator(".margin-note-body"));
    await page.mouse.move(nx,ny);
    await page.mouse.down();
    await page.mouse.move(nx+3,ny+16,{steps:3});
    const margin=await probe([nx+12,ny+140]);
    assert.equal(await q(".margin-note.is-moving").isVisible(),true);
    assert.equal(margin.fragments,0);
    await cancel();
    await page.mouse.move(...await xy(paper));
    const [mx,my]=await xy(q(".block-quick-actions .block-move"));
    await page.mouse.move(mx,my);
    await page.mouse.down();
    await page.mouse.move(mx-8,my+6,{steps:3});
    const block=await probe([mx-48,my+36]);
    assert.equal(block.largeClears,0);
    assert.equal(block.fragments,0);
    await snap("moving-paper-block");
    await cancel();
    await page.mouse.move(...await xy(port));
    await page.mouse.down();
    await page.mouse.move(...await xy(code,.2,.32),{steps:9});
    await q(".wire-preview canvas").waitFor();
    await q(".region-frame.is-code.is-target").waitFor();
    const wire=await probe(await xy(code,.44,.58));
    assert.match(await q(".snap-hint").innerText(),/已关联/);
    assert.equal(await page.evaluate(()=>{
      const layer=s=>Number(getComputedStyle(document.querySelector(s)).zIndex);
      return layer(".wire-preview .gesture-canvas") < layer(".unified-frames") &&
        layer(".unified-frames") < layer(".snap-hint");
    }),true,"the preview stroke must not cross the port count");
    await snap("wire-target");
    await cancel();
    await q("[data-tool=draw]").click();
    const [x,y]=await xy(q('.source-editor-root .view-line:has-text("i_0 = tf.constant")'),.18,.3);
    await page.mouse.move(x,y);
    await page.mouse.down();
    await page.mouse.move(x+19,y+3,{steps:4});
    await q(".block-preview canvas").waitFor();
    const codeBox=await probe([x+185,y+7]);
    const surface=await q(".block-preview canvas").boundingBox();
    await snap("precise-box");
    // Refine back toward a tiny variable. Returning inside the initial
    // threshold must never expand a precise box to the whole line.
    await page.mouse.move(x+5,y+4,{steps:6});
    await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
    assert.doesNotMatch(await q(".draft-caption").innerText(),/^L194(?:$|–)/);
    assert.ok((await q(".block-preview canvas").boundingBox()).width<=512);
    await cancel();
    console.log("Captured note, parent, wire and code selection",JSON.stringify({margin,block,wire,codeBox}));
    assert.equal(codeBox.largeClears,0);
    assert.ok(wire.paints<=2,"The same snapped endpoint must not repaint a pane-sized canvas on every move");
    assert.ok(codeBox.reads<=codeBox.moves*5,"Measure a single editor range once for the box and its label");
    assert.ok(surface.width<=512 && surface.height<=256,"A small selection needs only a local canvas");
    await page.keyboard.down("Control");
    await page.mouse.move(...await xy(port));
    await page.mouse.down();
    await page.mouse.move(...await xy(code,.26,.46),{steps:7});
    await q(".snap-hint").waitFor();
    assert.match(await q(".snap-hint").innerText(),/多选/);
    await page.keyboard.up("Control");
    await cancel();
    await page.emulateMedia({reducedMotion:"reduce"});
    await page.mouse.move(...await xy(port));
    await page.mouse.down();
    await page.mouse.move(...await xy(code,.26,.46),{steps:7});
    await q(".region-frame.is-target").waitFor();
    assert.equal(await page.locator(".region-frame.is-target,.gesture-layer").evaluateAll(nodes=>
      nodes.flatMap(node=>node.getAnimations({subtree:true})).filter(a=>a.playState==="running").length),0);
    await snap("reduced");
    await page.mouse.up();
    await page.getByRole("button",{name:"断开连线",exact:true}).waitFor();
    assert.equal(await q(".unified-connectors .is-current").getAttribute("data-link-id"),"lnk_loop");
    verify();
  } catch(e) {await snap("motion-failure");throw e;}
  finally {await counters.evaluate(c=>c.restore());await counters.dispose();await page.emulateMedia({reducedMotion:null});}
}
