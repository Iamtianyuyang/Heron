import assert from "node:assert/strict";
import path from "node:path";
import {realpathSync,readFileSync,statSync} from "node:fs";

const day=d=>d.getFullYear()*10000+(d.getMonth()+1)*100+d.getDate();
export default async function run(context) {
  return checkSavedResearch(context,true);
}
// A forced WebView restart must restore the actual drop on the page, not
// just the "manual" class. CardPins can remeasure when the canvas is ready.
export async function savedMargin(page,expected) {
  const sample=await page.evaluateHandle(()=>({last:null,matches:0}));
  try {
    const handle=await page.waitForFunction(({wanted,sample})=>{
      const point=()=>{
        const sheet=document.querySelector('.pdf-page[data-page="3"]');
        const item=document.querySelector('.margin-note.is-manual[data-note-id="link-note:lnk_step"]');
        if(!sheet?.querySelector("canvas[data-paper-ready=true]") || !item)return;
        const b=sheet.getBoundingClientRect(),r=item.getBoundingClientRect();
        if(!b.width || !b.height || !r.width || !r.height)return;
        return {x:(r.left-b.left)/b.width,y:(r.top-b.top)/b.height};
      };
      const near=(a,b,t)=>a && b && Math.abs(a.x-b.x)<t && Math.abs(a.y-b.y)<t;
      const pos=point();
      sample.matches=pos && (!wanted || near(pos,wanted,.002)) && near(pos,sample.last,.0001)
        ? sample.matches+1 : 0;
      sample.last=pos;
      return sample.matches>=2 && pos;
    },{wanted:expected,sample},{polling:"raf"});
    try {return await handle.jsonValue();} finally {await handle.dispose();}
  } finally {await sample.dispose();}
}

export async function checkSavedResearch({page,shot,setViewport},crossDay) {
  let margin;
  assert.equal(process.env.HERON_E2E_ISOLATED,"1");
  const run=path.dirname(realpathSync(process.env.HERON_DATA_DIR));
  assert.equal(path.dirname(run),realpathSync("tmp/dev"));
  assert.match(path.basename(run),/^e2e-[a-zA-Z0-9_-]+$/);
  const stamp=statSync(path.join(run,"e2e-shots/startup-pinned.png")).mtime;
  if (crossDay) assert.ok(day(new Date())>day(stamp),"This requires an earlier local calendar date");
  else {
    const proof=JSON.parse(readFileSync(path.join(run,"e2e-shots/restart.json"),"utf8"));
    assert.equal(proof.profile,path.basename(run));
    assert.equal(proof.mode,"pinned");
    margin=proof.margin;
  }
  const statHasRestart=statSync(path.join(run,"e2e-shots/restart.json"),{throwIfNoEntry:false})?.isFile()??false;
  const prefix=crossDay?"next-day":"restarted";
  const root=realpathSync(path.join(run,"project"));
  assert.equal(root,path.join(run,"project"));
  const paths=["papers/ddpm.pdf","theory/links.yaml","code/diffusion_tf/diffusion_utils.py"];
  const contents=()=>paths.map(file=>readFileSync(path.join(root,file)));
  const before=contents();
  assert.match(before.at(-1).toString(),/i_0 = tf.constant\(self.num_timesteps - 2,/);
  await setViewport(1920,1080);
  page.setDefaultTimeout(20000);
  await page.locator(".recent-row").first().click();
  await page.locator(".reading-desk").waitFor();
  assert.equal(realpathSync((await page.locator(".project-switcher-path").innerText()).trim()),root);
  await page.locator(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
  const note=page.locator(".return-note");
  // Some earlier builds stored the pin and startup mode only in localStorage.
  // Keep that state untouched. A surviving history pointer is an invitation
  // to resume, never evidence that the user requested automatic navigation.
  const legacy=crossDay && !statHasRestart && await page.evaluate(root=>!localStorage.getItem("heron.startMode:"+root)&&
    !localStorage.getItem("heron.reading-pin:"+root+"::papers/ddpm.pdf"),root);
  if (legacy) {
    const recovery=page.locator(".index-return").filter({hasText:"继续研究记录"});
    await recovery.waitFor();
    assert.equal(await note.count(),0);
    await shot(path.join(process.env.HERON_E2E_SHOTS,"next-day-recovery.png"));
    await recovery.click();
    console.log("Selected the saved snapshot once. No localStorage pin or startup mode was supplied.");
  }
  try {
    await note.filter({hasText:"研究位置 · L190"}).waitFor();
  } catch (error) {
    await shot(path.join(process.env.HERON_E2E_SHOTS,prefix+"-observed.png"));
    console.log("Saved test markers",await page.evaluate(async root=>{
      const key=root+"::papers/ddpm.pdf";
      const scope=Object.keys(localStorage).filter(k=>k.includes(root)).map(k=>k.split(":")[0]);
      const pin=localStorage.getItem("heron.reading-pin:"+key);
      const mode=localStorage.getItem("heron.startMode:"+root);
      const dbs=await indexedDB.databases();
      const counts={};
      if(dbs.some(r=>r.name==="heron.research")){
        const query=indexedDB.open("heron.research");
        await new Promise((ok,fail)=>{query.onsuccess=ok;query.onerror=fail;});
        const db=query.result;
        for(const table of ["study","history"]){
          const count=db.transaction(table,"readonly").objectStore(table).count();
          await new Promise((ok,fail)=>{count.onsuccess=ok;count.onerror=fail;});
          counts[table]=count.result;
        }
        db.close();
      }
      return {origin:location.origin,scope,pin,mode,counts,text:document.querySelector(".return-note")?.textContent?.slice(0,110)};
    },root));
    throw error;
  }
  assert.match(await note.innerText(),/检查后验方差/);
  await page.waitForFunction(()=>parseInt(document.querySelector(".doc-page-indicator")?.innerText)===4);
  await page.locator(".source-editor-root .view-line").filter({hasText:"self.num_timesteps - 2, dtype=tf.int32"}).first().waitFor();
  try {
    await page.locator('.return-outline[data-checkpoint="lnk_loop"][data-lines="190-207"]').waitFor();
  } catch(error) {
    await shot(path.join(process.env.HERON_E2E_SHOTS,prefix+"-outline.png"));
    console.log("Restored elements",await page.evaluate(()=>({
      markers:document.querySelectorAll(".return-outline,.return-path").length,
      manual:document.querySelectorAll(".margin-note.is-manual").length,
      note:document.querySelector(".return-note")?.textContent,
      layouts:Object.keys(localStorage).filter(k=>k.startsWith("heron.notes:")).length,
    })));
    throw error;
  }
  await page.locator('.return-path[data-checkpoint="lnk_loop"]').waitFor();
  assert.equal(await page.locator('.wire-hit[data-link-id="lnk_loop"]').count(),0);
  if(margin){
    const point=await savedMargin(page,margin);
    console.log("Verified saved margin relative to page four",margin,point);
  }
  await shot(path.join(process.env.HERON_E2E_SHOTS,prefix+".png"));
  await note.getByRole("button",{name:"查看历史"}).click();
  await page.locator(".study .history-diff").waitFor();
  await page.locator(".study .history-diff .view-line").filter({hasText:"num_timesteps - 2"}).first().waitFor();
  await shot(path.join(process.env.HERON_E2E_SHOTS,prefix+"-history.png"));
  assert.deepEqual(contents(),before);
  console.log(crossDay?"Same profile and project":"New process, automatic pinned startup",day(stamp),"->",day(new Date()),"paper p4, L190, note, modified sampling loop, no source or link writes");
}

