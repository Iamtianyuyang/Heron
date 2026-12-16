import assert from "node:assert/strict";
import path from "node:path";
import {openSampling,waitForSamplingLayout} from "./block-continuity.mjs";

// Observe every paint opportunity across zoom and monitor size changes.
// Waiting for the final screenshot alone would miss disappearing notes and wires.
export default async function run(h) {
  const {page,setViewport,shot}=h;
  const check=await openSampling(h);
  const q=s=>page.locator(s).first();
  await waitForSamplingLayout(page);
  await q(".pdf-link").waitFor({state:"attached"});
  await q(".margin-note").waitFor();
  const trace=await page.evaluateHandle(()=>{
    const q=s=>document.querySelector(s);
    const sheet=q('.pdf-page[data-page="3"]');
    const text=sheet.querySelector(".pdf-text span");
    const citations=[...document.querySelectorAll(".pdf-link")];
    const relative=el=>{
      const b=el.getBoundingClientRect(),p=el.closest(".pdf-page").getBoundingClientRect();
      return [(b.left-p.left)/p.width,(b.top-p.top)/p.height,b.width/p.width,b.height/p.height];
    };
    const anchors=citations.map(relative);
    let frames=0,request=0;
    const faults=new Set();
    const inspect=()=>{
      ++frames;
      if (!sheet.isConnected || !text.isConnected) faults.add("rebuilt paper");
      if (!sheet.querySelector('canvas[data-paper-ready=true]')) faults.add("blank raster");
      if (!q(".pdf-reader[data-text-ready=true]")) faults.add("unselectable text");
      if (!q(".margin-note")) faults.add("missing notes");
      for (const id of ["lnk_step","lnk_loop"]) {
        if(!q('.unified-connectors path[data-link-id="'+id+'"]'))faults.add("lost "+id);
      }
      request=requestAnimationFrame(inspect);
    };
    inspect();
    return {
      measure(){
        const next=citations.map(el=>el.isConnected ? relative(el) : [Infinity]);
        const error=Math.max(...next.flatMap((b,i)=>b.map((n,j)=>Math.abs(n-anchors[i][j]))));
        return {frames,faults:[...faults],citations:citations.length,error};
      },
      stop(){ cancelAnimationFrame(request); },
    };
  });
  const report=async label=>{
    const sample=await trace.evaluate(rec=>rec.measure());
    console.log(label,sample);
    assert.ok(sample.citations>0 && sample.error<.00015);
    assert.deepEqual(sample.faults,[]);
    return sample.frames;
  };
  try {
    for (const [w,h] of [[1440,900],[2560,1440],[1280,900],[1920,1080]]) {
      await setViewport(w,h);
      await waitForSamplingLayout(page);
      await report("width "+w);
    }
    for (const [name,zoom] of [["放大",1.1],["缩小",1]]) {
      await page.getByRole("button",{name,exact:true}).first().click();
      await waitForSamplingLayout(page,zoom);
      await report(name);
    }
    const span=page.locator('.pdf-page[data-page="3"] .pdf-text span').filter({hasText:"Training"}).first();
    const box=await span.boundingBox();
    assert.ok(box && box.width>6);
    await page.mouse.move(box.x+1,box.y+box.height/2);
    await page.mouse.down();
    await page.mouse.move(box.x+box.width-1,box.y+box.height/2,{steps:12});
    await page.mouse.up();
    const selection=await page.evaluate(()=>getSelection()?.toString()??"");
    assert.match(selection,/rain/i);
    await shot(path.join(process.env.HERON_E2E_SHOTS,"reflow-selection.png"));
    assert.ok(await report("selection")>6);
    check();
  } finally {
    await trace.evaluate(rec=>rec.stop());
    await trace.dispose();
  }
}
