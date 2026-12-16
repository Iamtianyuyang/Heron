import assert from "node:assert/strict";
import path from "node:path";
import { appendFileSync, mkdirSync, readFileSync } from "node:fs";
import { seed } from "./research-resume.mjs";

// A project can contain reference files before the author picks a primary
// implementation. Avoid preloading Monaco until the first source is opened.
export default async function run({ page, setViewport, sleep, shot }) {
  const { root, source } = seed({withLinks:false});
  const manifest = path.join(root,"project.yaml");
  assert.doesNotMatch(readFileSync(manifest,"utf8"),/code_roots:/);
  mkdirSync(path.join(root,"implementation"));
  appendFileSync(manifest,"\ncode_roots:\n  - implementation\n");
  const other=path.join(path.dirname(source),"diffusion_utils_2.py");
  const originals=[manifest,source,other,path.join(root,"papers/ddpm.pdf")];
  const before=originals.map(f=>readFileSync(f));
  const q=s=>page.locator(s);
  const capture=name=>shot(path.join(process.env.HERON_E2E_SHOTS,"first-jump-"+name+".png"));
  const modules=()=>page.evaluate(()=>performance.getEntriesByType("resource")
    .map(r=>new URL(r.name).pathname).filter(p=>/\/(SourceEditor\.vue|monaco\.ts|monaco-editor_editor_editor)/.test(p)));
  const open=async (query,file,line)=>{
    await page.keyboard.press(await q(".source-editor-root").count() ? "Control+Shift+f" : "Control+k");
    await q(".search-dialog input").fill(query);
    const result=q(".search-result").filter({has:q(".search-result-path").filter({hasText:file+":"+line})});
    await result.first().click();
    await q(".search-dialog").waitFor({state:"hidden"});
  };
  const check=async (file,line)=>{
    await q(".source-editor-root .active-line-number").filter({hasText:new RegExp("^"+line+"$")}).first().waitFor();
    await sleep(300);
    const panel=q("#unified-code-pane");
    assert.ok((await panel.locator(".source-path-text").first().getAttribute("title")).endsWith(file));
    assert.equal((await panel.locator(".active-line-number").first().innerText()).trim(),String(line));
    assert.equal(await panel.locator(".source-editor-root").count(),1);
    assert.ok(await panel.locator(".source-editor-root").evaluate(el=>el.contains(document.activeElement)));
  };
  page.setDefaultTimeout(12000);
  await setViewport(1920,1080);
  await q(".recent-row").first().click();
  await q(".reading-desk").waitFor();
  if (!await q(".pdf-reader").count()) await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
  await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
  await sleep(540);
  assert.equal(await q(".source-editor-root").count(),0);
  const loaded=await modules();
  console.log("Paper-only editor requests",loaded);
  assert.deepEqual(loaded,[]);
  assert.equal(await q(".card-section").count(),0);
  assert.equal(await q(".index-scroll summary").filter({hasText:"关联源码"}).count(),0);
  const start=q(".start-source");
  await start.getByRole("button",{name:/diffusion_utils\.py/}).first().waitFor();
  assert.equal(await start.getByText("添加第一份实现").count(),0);
  await capture("reading");
  const searchButton=start.locator(".find-source");
  await searchButton.click();
  await q(".search-dialog input").waitFor();
  await page.keyboard.press("Escape");
  await q(".search-dialog").waitFor({state:"hidden"});
  assert.ok(await searchButton.evaluate(el=>el===document.activeElement));
  assert.deepEqual(await modules(),[]);
  let unpause;
  const gate = new Promise(resolve=>{unpause=resolve;});
  const script = /\/components\/SourceEditor\.vue(?:\?.*)?$/;
  let held=0;
  // Delay just the isolated development server's first editor module.
  await page.route(script,async route=>{ held++;await gate;await route.continue(); });
  try {
    await open("i_0 = tf.constant","diffusion_utils_2.py",205);
    await q(".source-editor-frame .panel-loading").waitFor();
    await sleep(220);
    assert.ok(held>0,"the first editor load is in flight");
    await open("i_0 = tf.constant","diffusion_utils.py",194);
    await sleep(150);
    await capture("pending");
  } catch(error) {
    console.log("Pending state",await q(".search-result,.search-dialog p,.source-path-text,.panel-error").allInnerTexts());
    await capture("failed");
    throw error;
  } finally {
    unpause();
  }
  await check("diffusion_utils.py",194);
  await page.unroute(script);
  await capture("ready");
  await open("def p_sample_loop(","diffusion_utils.py",190);
  await check("diffusion_utils.py",190);
  await open("i_0 = tf.constant","diffusion_utils_2.py",205);
  await check("diffusion_utils_2.py",205);
  await open("i_0 = tf.constant","diffusion_utils.py",194);
  await check("diffusion_utils.py",194);
  await capture("repeat");
  await page.keyboard.press("Home");
  await page.keyboard.press("Shift+ArrowRight");
  await page.keyboard.press("Shift+ArrowRight");
  await q(".source-editor-root .selected-text").first().waitFor();
  await page.keyboard.press("Control+Shift+f");
  const field=q(".search-dialog input");
  await field.fill("i_0 = tf.constant");
  await q(".search-result.is-active .is-match").first().waitFor();
  await sleep(200);
  await capture("search");
  await field.fill("absent-variable-001734");
  await page.keyboard.press("Enter");
  assert.equal(await field.isVisible(),true,"old hits cannot be activated while the new query is pending");
  await field.fill("self.");
  await q("#project-option-17").waitFor();
  for (let i=0;i<17;i++) await page.keyboard.press("ArrowDown");
  const option=q(".search-result[aria-selected=true]");
  const active=await option.getAttribute("id");
  assert.equal(active,"project-option-17");
  assert.equal(await field.getAttribute("aria-activedescendant"),active);
  assert.ok(await option.evaluate(el=>{
    const r=el.getBoundingClientRect(), list=el.closest(".search-results").getBoundingClientRect();
    return r.top>=list.top-1 && r.bottom<=list.bottom+1 && el.scrollWidth<=el.clientWidth+1;
  }));
  await capture("end");
  await page.keyboard.press("Tab");
  assert.ok(await q(".search-hint").evaluate(el=>document.activeElement===el));
  await page.keyboard.press("Tab");
  assert.ok(await field.evaluate(el=>document.activeElement===el));
  await page.keyboard.press("Escape");
  await field.waitFor({state:"hidden"});
  await check("diffusion_utils.py",194);
  assert.ok(await q(".source-editor-root .selected-text").count());
  await setViewport(960,640);
  await page.keyboard.press("Control+Shift+f");
  await field.fill("def p_sample_loop(");
  await q(".search-result.is-active .is-match").first().waitFor();
  const chosen = await option.locator(".search-result-path").innerText();
  assert.match(chosen,/diffusion_utils(?:\.py:190|_2\.py:200)$/);
  await capture("compact");
  await page.keyboard.press("Enter");
  await field.waitFor({state:"hidden"});
  if (chosen.endsWith(":190")) await check("diffusion_utils.py",190);
  else await check("diffusion_utils_2.py",200);
  originals.forEach((file,i)=>assert.ok(readFileSync(file).equals(before[i]),file));
  console.log("No source editor before demand. The latest search jump survived delayed loading. Same-file and cross-file keyboard focus passed.");
}

