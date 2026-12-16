import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync} from "node:fs";
import {seed} from "./research-resume.mjs";

// Observe the browser's actual native animations. No synthetic component state.
export default async function run({page,setViewport,shot,sleep}) {
  const {root}=seed();
  const q=selector=>page.locator(selector);
  const registry=()=>readFileSync(path.join(root,"theory/links.yaml"),"utf8");
  const original=registry();
  const capture=name=>shot(path.join(process.env.HERON_E2E_SHOTS,name+".png"));
  const row=id=>q('.index-target[data-link-id="lnk_'+id+'"]');
  const current=id=>q('.unified-connectors path.is-current[data-link-id="lnk_'+id+'"]').waitFor();
  page.setDefaultTimeout(12000);
  await setViewport(1920,1080);
  await page.emulateMedia({reducedMotion:"no-preference"});
  await q(".recent-row").first().click();
  await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
  await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
  await q(".index-card").filter({hasText:"反向采样"}).first().click();
  await current("loop");
  await sleep(750);
  const record=()=>page.evaluate(()=>{
    const view={samples:[],starts:0};
    window.readCues=()=>view;
    const find=()=>document.querySelector(".wire-trace path");
    let prior;
    const until=performance.now()+950;
    const tick=now=>{
      const trial=find();
      if(trial){
        if(trial!==prior) view.starts++;
        const data=getComputedStyle(trial);
        const chosen=document.querySelector(".unified-connectors path.is-current");
        view.samples.push([Math.round(now),data.strokeDashoffset,data.opacity,trial.getAnimations().length,trial.getAttribute("d")===chosen?.getAttribute("d")]);
      }
      prior=trial;
      if(now<until)requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
  const inspect=async()=>{
    await sleep(400);
    const v=await page.evaluate(()=>window.readCues());
    console.log("native trace",v.starts,v.samples.length,v.samples[0],v.samples.at(-1));
    assert.equal(await q(".wire-trace").count(),0,"No lingering SVG over hit targets");
    return v;
  };
  await record();
  await row("step").click();
  await current("step");
  const played=await inspect();
  assert.equal(played.starts,1);
  assert.ok(new Set(played.samples.filter(s=>s[3]>0).map(s=>s[1])).size>=2);
  assert.ok(played.samples.every(s=>s[4]),"Motion stays on the active connector");
  await record();
  await row("loop").press("Enter");
  await current("loop");
  assert.equal((await inspect()).starts,0,"Keyboard is immediate");
  await page.emulateMedia({reducedMotion:"reduce"});
  await record();
  await row("step").click();
  await current("step");
  assert.equal((await inspect()).starts,0,"System setting prevents the cue");
  await capture("reduced");
  await page.emulateMedia({reducedMotion:"no-preference"});
  await row("loop").click();
  await current("loop");
  // Emulation is asynchronous in WebView2. Check the first frame that
  // observes the preference, then verify that the effect is disposed too.
  await page.evaluate(() => {
    const media = window.matchMedia("(prefers-reduced-motion: reduce)");
    window.cueStop = new Promise(resolve => {
      media.addEventListener("change", () => {
        const visible = () => !!document.querySelector(".wire-trace")?.getClientRects().length;
        const painted = visible();
        requestAnimationFrame(() => resolve({
          reduced: media.matches, painted, remaining: !!document.querySelector(".wire-trace"),
        }));
      }, { once: true });
    });
  });
  await row("step").click();
  await current("step");
  await q(".wire-trace").waitFor({state:"visible"});
  await page.emulateMedia({reducedMotion:"reduce"});
  const stopped = await page.evaluate(() => Promise.race([
    window.cueStop, new Promise(resolve => setTimeout(() => resolve("media query timed out"),1500)),
  ]));
  console.log("Preference changed",stopped);
  assert.deepEqual(stopped,{ reduced:true, painted:false, remaining:false });
  assert.equal(await q(".wire-trace").count(),0,"An in-flight cue is interruptible");
  const geometry=await q(".region-frame.is-theory.is-current .region-frame-tab").evaluate(button=>{
    const r=button.getBoundingClientRect();
    const x=r.x+r.width/2,y=r.y+r.height/2;
    const dist=[...document.querySelectorAll(".unified-connectors path[data-link-id^=lnk_]")].filter(p=>["lnk_loop","lnk_step"].includes(p.dataset.linkId)).map(p=>{
      const origin=p.getPointAtLength(0).matrixTransform(p.getScreenCTM());
      return Math.hypot(origin.x-x,origin.y-y);
    });
    return dist;
  });
  console.log("two wire origins to visible jack (px)",geometry);
  assert.equal(geometry.length,2);
  assert.ok(geometry.every(n=>n<1.25));
  assert.equal(original,registry());
}
