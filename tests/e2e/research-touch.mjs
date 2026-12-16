import assert from "node:assert/strict";
import path from "node:path";
import { readFileSync } from "node:fs";
import { seed } from "./research-resume.mjs";

// Browser-level touch input in a disposable development window. No changes to
// Windows touch settings. Cover both the tutorial and a real saved connection.
export default async function run({page,setViewport,sleep,shot}) {
  const {root,source}=seed();
  const files=[source,path.join(root,"papers/ddpm.pdf")];
  const before=files.map(file=>readFileSync(file));
  const registry=()=>readFileSync(path.join(root,"theory/links.yaml"),"utf8");
  const original=registry();
  const q=s=>page.locator(s);
  const button=name=>page.getByRole("button",{name,exact:true});
  page.setDefaultTimeout(8800);
  await setViewport(1920,1080);
  const client=await page.context().newCDPSession(page);
  const point=async (target,x=.5,y=.5)=>{
    await target.waitFor();
    const rect=await target.boundingBox();
    return {x:rect.x+rect.width*x,y:rect.y+rect.height*y};
  };
  let contact=0;
  const send=(type,at)=>{
    if(type==="touchStart") contact++;
    return client.send("Input.dispatchTouchEvent",{
      type,touchPoints:at?[{...at,id:contact,radiusX:3,radiusY:3,force:.65}]:[],
    });
  };
  const tap=async target=>{
    await send("touchStart",await point(target));
    await sleep(80);
    await send("touchEnd");
    await sleep(240);
  };
  const drag=async (start,end,{cancel=false,check}={})=>{
    await send("touchStart",start);
    for(let i=1;i<=11;i++) {
      await send("touchMove",{x:start.x+(end.x-start.x)*i/11,y:start.y+(end.y-start.y)*i/11});
      await sleep(18);
    }
    // Keep the gesture at finger speed. An instantaneous swipe can leave
    // WebView in a fling, consuming the next tap to stop it.
    await sleep(100);
    if(check)await check();
    await send(cancel?"touchCancel":"touchEnd");
    await sleep(440);
  };
  const snap=async name=>shot(path.join(process.env.HERON_E2E_SHOTS,name+".png"));
  try{
    await client.send("Emulation.setTouchEmulationEnabled",{enabled:true,maxTouchPoints:2});
    await page.evaluate(()=>{
      window.primaryTouches=0;
      document.addEventListener("pointerdown", e=>{ if(e.isPrimary && e.pointerType === "touch") window.primaryTouches++; },true);
    });
    await q(".first-wire").waitFor();
    const tip=side=>point(q('[data-example="noise"][data-side="'+side+'"] .practice-port'));
    await drag(await tip("theory"),await tip("code"),{cancel:true});
    assert.equal(await q(".practice-lines path").count(),1);
    await drag(await tip("code"),await tip("theory"));
    await q(".practice-reset").waitFor();
    assert.equal(await q(".practice-lines path").count(),2);
    await q(".recent-row").first().scrollIntoViewIfNeeded();
    await tap(q(".recent-row").first());
    await tap(q(".index-document").filter({hasText:"ddpm.pdf"}));
    await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
    await tap(q(".index-card").filter({hasText:"反向采样"}));
    const parent=q(".region-frame.is-theory[data-region-id=reg_sampling]");
    const child=q(".region-frame.is-theory[data-region-id^=paper_]");
    const code=q(".region-frame.is-code.is-loose.is-picked");
    await parent.waitFor();
    await q(".region-frame.is-code[data-link-id=lnk_loop]").waitFor();
    await sleep(560);
    await tap(q("[data-tool=draw]"));
    const a=await point(parent,.04,.41);
    const b=await point(parent,.89,.78);
    await drag(a,b,{cancel:true,check:()=>q(".block-preview").waitFor()});
    assert.equal(registry(),original,"a cancelled touch must not save a rectangle");
    assert.equal(await q(".block-preview").count(),0);
    await drag(a,b);
    await child.waitFor();
    assert.match(registry(),/parent_id: reg_sampling/);
    const row=text=>q(".source-editor-root .view-line").filter({hasText:text}).first();
    await drag(await point(row("img_final = tf.while_loop("),.04),await point(row("self.p_sample(denoise_fn="),.58));
    await code.waitFor();
    const standalone=registry();
    const start=()=>point(child.locator(".region-frame-tab"));
    const end=()=>point(code,.38);
    const preview=()=>q(".wire-preview canvas").waitFor();
    await drag(await start(),await end(),{cancel:true,check:preview});
    assert.equal(registry(),standalone,"a cancelled wire leaves both ends available");
    await drag(await start(),await end(),{check:async()=>{
      await preview();
      await snap("touch-wire");
    }});
    await q(".unified-connectors [data-link-id^=wire_]").waitFor();
    assert.ok(registry().includes("region_id: "+await child.getAttribute("data-region-id")));
    await tap(button("完成"));
    await snap("touch-linked");
    await tap(button("撤销标注"));
    assert.equal(registry(),standalone);
    await tap(button("重做标注"));
    await q(".unified-connectors [data-link-id^=wire_]").waitFor();
    assert.ok(await page.evaluate(()=>window.primaryTouches>=13),"all drags and taps use real touch pointer events");
    files.forEach((file,i)=>assert.ok(readFileSync(file).equals(before[i])));
    console.log("research-touch: touch practice, nested frames, cancellation, drawing, attachment, undo/redo and file boundaries passed");
  }catch(error) {
    await snap("touch-error");
    throw error;
  }finally{
    await client.send("Emulation.setTouchEmulationEnabled",{enabled:false});
    await client.detach();
  }
}
