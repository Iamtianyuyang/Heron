import assert from "node:assert/strict";
import path from "node:path";
import {openSampling} from "./block-continuity.mjs";

// Keep the real pointer capture, SVG transforms and wire actions. Compress
// just the two curves to a deterministic four-pixel separation in the rail.
export default async function run(helpers) {
  const {page,sleep,shot}=helpers;
  const unchanged=await openSampling(helpers);
  const q=s=>page.locator(s);
  const capture=name=>shot(path.join(process.env.HERON_E2E_SHOTS,name+".png"));
  for(const mode of ["read","wire"]){
    await q('[data-tool="'+mode+'"]').click();
    await sleep(200);
    const select=mode==="read"?".rail-wire":".wire-hit";
    const point=await page.evaluate(select=>{
      const list=Array.from(document.querySelectorAll(select));
      const rail=document.querySelector(".unified-rail").getBoundingClientRect();
      const panel=document.querySelector(".unified-panes").getBoundingClientRect();
      const x=rail.left+rail.width/2;
      const y=Math.floor(rail.top+rail.height*.42);
      const center=x-panel.left;
      const first=y-panel.top;
      for(const [index,path] of list.entries()){
        const id=path.dataset.linkId;
        const line=document.querySelector('.unified-connectors path[data-link-id="'+id+'"]');
        const d="M "+(center-92)+" "+(first+4*index)+" h 184";
        path.setAttribute("d",d);
        line.setAttribute("d",d);
      }
      const ids=document.elementsFromPoint(x,y).filter(n=>n.matches(select)).map(el=>el.dataset.linkId);
      return {x,y,first:list[0]?.dataset.linkId,last:list.at(-1)?.dataset.linkId,ids};
    },select);
    assert.equal(point.ids.length,2);
    assert.equal(point.ids[0],point.last,"the larger hit zones really overlap");
    const {x,y,first,last}=point;
    const selected=id=>q('.unified-connectors path.is-inspected[data-link-id="'+id+'"]');
    await page.mouse.move(x,y+4);
    await selected(last).waitFor({state:"attached",timeout:1600});
    await page.mouse.move(x,y);
    await sleep(150);
    await capture("nearest-"+mode);
    assert.equal(await selected(first).count(),1,"hover must follow the closest stroke through the overlapping hit areas in "+mode);
    assert.equal(await q('.is-wire-end').count(),2);
    await page.mouse.click(x,y);
    await page.getByRole("button",{name:"断开连线",exact:true}).waitFor();
    assert.equal(await q('.unified-connectors path[data-link-id="'+first+'"].is-current').count(),1);
    await page.keyboard.press("Escape");
    unchanged();
  }
}
