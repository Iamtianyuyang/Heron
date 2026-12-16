import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { seed } from "./research-resume.mjs";

// The same paper block has two implementations on the same page in one
// file. Restoring just the page and file would pass a weaker check.
export default async function run({ page, setViewport, shot, sleep }) {
  const { root, source } = seed();
  const files = [path.join(root,"papers/ddpm.pdf"),source,path.join(root,"theory/links.yaml")];
  const before = files.map(file => readFileSync(file));
  const q = s => page.locator(s);
  const capture = stage => shot(path.join(process.env.HERON_E2E_SHOTS,"last-view-"+stage+".png"));
  const row = id => q(".index-target[data-link-id=lnk_"+id+"]");
  const code = q("#unified-code-pane");
  const pdf = q(".pdf-page[data-page='3']");
  const position = async () => ({
    page:parseInt(await q(".doc-page-indicator").innerText()),
    top:Math.round((await pdf.boundingBox()).y),
    line:Number((await code.locator(".line-numbers.active-line-number").first().innerText()).trim()),
    title:await q(".pair-code strong").innerText(),
    current:await q(".index-target[aria-current=true]").getAttribute("data-link-id",{timeout:1200}).catch(()=>null),
    selection:await code.locator(".selected-text").count(),
  });
  async function ready() {
    await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
    await pdf.waitFor();
    await code.locator(".view-line").first().waitFor();
    await sleep(850);
  }
  async function compare(previous,stage) {
    await ready();
    await capture(stage);
    const actual=await position();
    console.log(stage,actual);
    assert.equal(actual.page,previous.page);
    assert.ok(Math.abs(actual.top-previous.top)<4, "restore reader offset");
    assert.equal(actual.title,previous.title, "restore the chosen implementation");
    assert.equal(actual.line,previous.line, "preserve the cursor inside the function");
    assert.equal(actual.current,previous.current, "restored card has its own current child");
    assert.equal(actual.selection,previous.selection, "restore the code selection");
  }
  async function closeReopen() {
    await q("#project-switcher-button").click();
    await page.getByRole("menuitem",{name:"关闭项目"}).click();
    await q(".recent-row").first().click();
  }
  page.setDefaultTimeout(9000);
  await setViewport(1920,1080);
  await q(".recent-row").first().click();
  await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
  await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
  await q(".index-card").filter({hasText:"反向采样"}).click();
  await row("step").click();
  await row("loop").click();
  await ready();
  await code.locator(".view-line").filter({hasText:"self.num_timesteps - 1, dtype=tf.int32"}).first().click();
  await page.keyboard.press("Home");
  for(let i=0;i<3;i++)await page.keyboard.press("Shift+ArrowRight");
  await sleep(420);
  const loop=await position();
  console.log("before",loop);
  await capture("before");
  assert.equal(loop.current,"lnk_loop");
  assert.equal(loop.title,"p_sample_loop");
  assert.equal(loop.line,194);
  assert.ok(loop.selection>0);
  await closeReopen();
  await compare(loop,"reopened");
  await page.reload();
  if(await q(".recent-row").first().isVisible())await q(".recent-row").first().click();
  await compare(loop,"reloaded");
  await row("step").click();
  await sleep(500);
  const step=await position();
  assert.equal(step.current,"lnk_step");
  assert.equal(step.title,"p_sample");
  await closeReopen();
  await compare(step,"alternate");
  files.forEach((file,i)=>assert.ok(readFileSync(file).equals(before[i]),file));
}

