import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync} from "node:fs";
import {seed} from "./research-resume.mjs";

export default async function({page, setViewport, shot, sleep}) {
  const {root}=seed();
  const files=["theory/links.yaml","papers/ddpm.pdf","code/diffusion_tf/diffusion_utils.py"].map(p=>path.join(root,p));
  const before=files.map(p=>readFileSync(p));
  page.setDefaultTimeout(8000);
  const q=selector=>page.locator(selector);
  const capture=async name=>shot(path.join(process.env.HERON_E2E_SHOTS,name+".png"));
  const box=(side,id="noise")=>q('[data-side="'+side+'"][data-example="'+id+'"]');
  const center=async sel=>{
    const r=await sel.boundingBox();
    assert.ok(r);
    return [r.x+r.width/2,r.y+r.height/2];
  };
  const dot=side=>box(side).locator(".practice-port");
  const start=async side=>{
    await page.mouse.move(...await center(dot(side)));
    await page.mouse.down();
  };
  const move=async sel=>page.mouse.move(...await center(sel),{steps:10});
  const saved=async n=>{
    assert.equal(await q(".practice-lines path").count(),n);
    assert.equal(await q(".practice-reset").count(),n-1);
  };
  const reset=()=>q(".practice-reset").click();
  await setViewport(1920,1080);
  await q(".practice-formula math").waitFor();
  await page.evaluate(()=>document.fonts.ready);
  await sleep(230);
  for(const [w,h] of [[1920,1080],[2560,1440],[1440,900],[960,640],[1150,740]]) {
    await setViewport(w,h);
    await sleep(260);
    const dims=await page.evaluate(()=>{
      // Each port intentionally straddles the frame edge, unlike its label.
      const cut=[...document.querySelectorAll(".practice-piece > :not(.practice-port), .practice-formula, .practice-head, .practice-stage, .first-wire footer, .start-recent, .start-sidebar")]
        .filter(el=>el.scrollWidth>el.clientWidth+1).map(el=>el.className);
      const math=document.querySelector(".practice-formula math");
      if(math.namespaceURI!=="http://www.w3.org/1998/Math/MathML" || math.querySelectorAll("msqrt").length!==2 ||
        math.querySelector("annotation").getBoundingClientRect().width>0 || math.getBoundingClientRect().height<13)cut.push("formula");
      const a=document.querySelector(".practice-lines path"), start=a.getPointAtLength(0).matrixTransform(a.getScreenCTM()), end=a.getPointAtLength(a.getTotalLength()).matrixTransform(a.getScreenCTM());
      const gap=["theory","code"].map((side,i)=>{
        const dot=document.querySelector('[data-example=x0][data-side="'+side+'"] .practice-port').getBoundingClientRect();
        const point=i?end:start;
        return Math.hypot(dot.x+dot.width/2-point.x,dot.y+dot.height/2-point.y);
      });
      for(const text of document.querySelectorAll(".practice-piece > :not(.practice-port)")){
        const r=text.getBoundingClientRect(), face=text.closest("button").getBoundingClientRect();
        if(r.left<face.left || r.right>face.right || r.bottom>face.bottom)cut.push(text.textContent);
      }
      return {cut,gap,bottom:document.querySelector(".start-example").getBoundingClientRect().bottom};
    });
    console.log(w,dims);
    await capture("first-"+w);
    assert.ok(dims.bottom<h+1);
    assert.deepEqual(dims.cut,[]);
    assert.ok(dims.gap.every(d=>d<.25));
    await saved(1);
    await start("theory");
    await move(dot("code"));
    await q(".practice-piece.is-target").waitFor();
    if(w===1920)await capture("first-aim");
    await page.mouse.up();
    await saved(2);
    await sleep(250);
    assert.match(await q(".practice-head [role=status]").innerText(),/配对变量/);
    if(w===1920)await capture("first-connected");
    await reset();
    await saved(1);
  }
  await start("theory");
  await move(box("code","x0"));
  await page.mouse.up();
  await saved(1);
  assert.match(await q(".practice-head [role=status]").innerText(),/再选/);
  await page.keyboard.press("Escape");
  await start("code");
  await move(box("theory"));
  await page.keyboard.press("Escape");
  await page.mouse.up();
  await saved(1);
  await start("code");
  await move(box("theory"));
  await page.mouse.up();
  await saved(2);
  await reset();
  await box("theory").click();
  await box("code").click();
  await saved(2);
  await reset();
  await box("code").press("Enter");
  await box("theory").press("Space");
  await saved(2);
  assert.equal(await q(".wire-trace").count(),0);
  assert.ok(await q(".start-screen").isVisible());
  for(const [i,p] of files.entries()) assert.equal(before[i].equals(readFileSync(p)),true);
  await q(".start-example").click();
  await q(".reading-desk").waitFor();
  await q(".index-card").filter({hasText:"前向加噪"}).first().click();
  await q(".pair-code strong").filter({hasText:"train_ddpm"}).waitFor();
  await sleep(450);
  await capture("first-project");
  console.log("FirstWire: port drag either way, bad and cancelled drops, mouse, keyboard, resize, isolated example and saved files passed.");
}
