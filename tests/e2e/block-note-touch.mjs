import assert from "node:assert/strict";
import path from "node:path";
import {openSampling} from "./block-continuity.mjs";

// Exercise WebView touch delivery, including real cancellation and a tap
// after a drag. Only this test session uses an emulated coarse pointer.
export default async function run(helpers) {
  const {page,sleep,shot}=helpers;
  const check=await openSampling(helpers);
  const note=page.locator('.margin-note[data-note-id="link-note:lnk_step"]');
  const grip=note.locator(".margin-grip");
  const input=page.getByLabel("备注内容",{exact:true});
  const preview=page.locator(".margin-landing");
  const client=await page.context().newCDPSession(page);
  const rect=async target=>{
    await target.waitFor();
    const r=await target.boundingBox();
    assert.ok(r);
    return r;
  };
  let id=0;
  const send=(type,at)=>client.send("Input.dispatchTouchEvent",{
    type,touchPoints:at?[{...at,id,radiusX:3,radiusY:3,force:.65}]:[]
  });
  const start=async el=>{
    const r=await rect(el);
    const point={x:r.x+r.width/2,y:r.y+r.height/2};
    id++;
    await send("touchStart",point);
    await sleep(65);
    return point;
  };
  const drag=async cancel=>{
    const point=await start(grip);
    for(let i=1;i<=12;i++){
      await send("touchMove",{x:point.x,y:point.y+10*i});
      await sleep(18);
    }
    await preview.waitFor();
    const landing=await rect(preview);
    await send(cancel?"touchCancel":"touchEnd");
    await preview.waitFor({state:"hidden"});
    await sleep(260);
    assert.equal(await input.count(),0,"a grip drag must never open an editor");
    return landing;
  };
  try{
    await client.send("Emulation.setTouchEmulationEnabled",{enabled:true,maxTouchPoints:2});
    await page.waitForFunction(()=>matchMedia("(any-pointer: coarse)").matches);
    await sleep(230);
    const handle=await rect(grip);
    assert.ok(handle.width>=24 && handle.height>=24,"leave room for a fingertip");
    assert.ok(await grip.evaluate(el=>{
      const r=el.getBoundingClientRect();
      return Number(getComputedStyle(el).opacity)>.4 &&
        el.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2));
    }),"the grip must be visible without a hover");
    const before=await rect(note);
    await drag(true);
    assert.ok(Math.abs((await rect(note)).y-before.y)<1,"touch cancellation keeps the original location");
    const landing=await drag(false);
    const moved=await rect(note);
    assert.ok(Math.abs(moved.y-landing.y)<2 && Math.abs(moved.x-landing.x)<2,"release stays at preview");
    assert.ok(moved.y-before.y>90);
    await start(note.locator(".margin-note-body"));
    await send("touchEnd");
    await input.waitFor();
    assert.ok(await input.evaluate(el=>document.activeElement===el),"one tap on text focuses the editor");
    await page.keyboard.press("Escape");
    await input.waitFor({state:"hidden"});
    check();
    console.log("Touch grip, 120px movement, cancellation, preview and single-tap edit passed",handle.width,handle.height);
  }catch(e){
    await shot(path.join(process.env.HERON_E2E_SHOTS,"note-touch-failed.png"));
    throw e;
  }finally{
    await client.send("Emulation.setTouchEmulationEnabled",{enabled:false});
    await client.detach();
  }
}
