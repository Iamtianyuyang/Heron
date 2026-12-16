import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync} from "node:fs";
import {seed} from "./research-resume.mjs";

export default async function run({page,setViewport,sleep,shot}) {
  const {root,source}=seed();
  const originals=[source,path.join(root,"papers/ddpm.pdf")];
  const bytes=originals.map(file=>readFileSync(file));
  const records=()=>readFileSync(path.join(root,"theory/links.yaml"),"utf8");
  const q=s=>page.locator(s);
  const b=name=>page.getByRole("button",{name,exact:true});
  const note=q('.margin-note[data-note-id="reg_sampling"]');
  const foot=q('.note-foot [data-note-id="reg_sampling"]');
  const entry=q(".region-card.is-note textarea");
  const capture=async name=>shot(path.join(process.env.HERON_E2E_SHOTS,"note-fit-"+name+".png"));
  const title="逐步去噪，最后一步不再加噪声。";
  const assertFit=async (el,paper)=>{
    const card=await el.boundingBox();
    const field=await q(".pdf-reader").boundingBox();
    // The full-width footer includes the narrow rail reserved for paper pins.
    const container=paper ? field : await q(".card-pins").boundingBox();
    assert.ok(card.x>=container.x-1 && card.x+card.width<=container.x+container.width+1);
    assert.ok(card.y>0 && card.y+card.height<=(await page.evaluate(()=>innerHeight)));
    if(paper)assert.ok(card.y>=field.y && card.y+card.height<=field.y+field.height);
    else assert.ok(card.y>=field.y+field.height-1);
    assert.equal(await q(".paper-note").count(),0);
    assert.equal(await q("[data-note-id=reg_sampling]").count(),1);
    assert.match(await el.innerText(),/最后一步/);
  };
  page.setDefaultTimeout(8500);
  try {
    await setViewport(1920,1080);
    await q(".recent-row").first().click();
    await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
    await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
    await q(".index-card").filter({hasText:"反向采样"}).first().click();
    await note.waitFor();
    await sleep(480);
    await note.locator(".margin-note-body").click();
    await entry.waitFor();
    assert.ok(await entry.evaluate(el=>document.activeElement===el));
    await entry.fill(title);
    await b("保存卡片").click();
    await note.filter({hasText:title}).waitFor();
    await sleep(650);
    const edited=records();
    assert.ok(edited.includes(title));
    await assertFit(note,true);
    await capture("after-save");
    await setViewport(960,720);
    await foot.waitFor();
    await sleep(720);
    await assertFit(foot,false);
    await capture("small");
    await foot.click();
    await entry.waitFor();
    assert.equal(await entry.inputValue(),title);
    await page.keyboard.press("Escape");
    await entry.waitFor({state:"hidden"});
    await setViewport(2560,1440);
    await note.waitFor();
    await sleep(620);
    await assertFit(note,true);
    await capture("large");
    const pdf=q(".pdf-reader");
    const before=await note.boundingBox();
    await page.mouse.move(before.x+10,before.y+12);
    const scroll=await pdf.evaluate(el=>el.scrollTop);
    await page.mouse.move(before.x+before.width+100,before.y+50);
    await page.mouse.wheel(0,60);
    await sleep(430);
    const after=await note.boundingBox();
    const delta=await pdf.evaluate(el=>el.scrollTop)-scroll;
    assert.ok(delta>20 && after && Math.abs(after.y-before.y+delta)<2,"margin tracks the paper on scroll");
    assert.equal(edited,records());
    originals.forEach((f,i)=>assert.deepEqual(readFileSync(f),bytes[i]));
    console.log("One-click edit and save, automatic margin, 960 fallback, return to 2560 and scroll alignment passed.");
  }catch(error){
    await capture("failure");
    throw error;
  }
}
