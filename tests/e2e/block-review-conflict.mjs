import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync,realpathSync} from "node:fs";
import {seed} from "./research-resume.mjs";

// A same-origin secondary browsing context uses its own IndexedDB connection.
// Only an existing row of the injected development fixture may be changed.
async function peer(page,root,previous,next){
  assert.equal(process.env.HERON_E2E_ISOLATED,"1");
  assert.equal(realpathSync(root),path.join(path.dirname(realpathSync(process.env.HERON_DATA_DIR)),"project"));
  return page.evaluate(async({root,previous,next})=>{
    const frame=document.createElement("iframe");
    frame.hidden=true;
    document.body.append(frame);
    try{
      return await new Promise((resolve,reject)=>{
        const req=frame.contentWindow.indexedDB.open("heron.research");
        req.onsuccess=()=>{
          const db=req.result;
          const tx=db.transaction("study",next?"readwrite":"readonly");
          const store=tx.objectStore("study");
          const key=["implementation",root,"lnk_loop"];
          const read=store.get(key);
          let row;
          read.onsuccess=()=>{
            row=read.result;
            if(!row||row.detail!==previous){tx.abort();return;}
            if(next)store.put({...row,detail:next,completion:"部分实现",updatedAt:new Date().toISOString()},key);
          };
          tx.oncomplete=()=>{db.close();resolve(row);};
          tx.onabort=()=>{db.close();reject(tx.error??new Error("unexpected row"));};
        };
        req.onerror=()=>reject(req.error);
      });
    }finally{frame.remove();}
  },{root,previous,next});
}

export default async function({page,shot,setViewport}){
  const {root,source}=seed();
  const files=[source,path.join(root,"papers/ddpm.pdf"),path.join(root,"theory/links.yaml")];
  const initial=files.map(path=>readFileSync(path));
  const q=s=>page.locator(s),b=name=>page.getByRole("button",{name,exact:true});
  const capture=name=>shot(path.join(process.env.HERON_E2E_SHOTS,"review-conflict-"+name+".png"));
  const dialog=q(".wire-review[open]");
  const reason=dialog.locator("textarea");
  const status=b("实现状态");
  const save=b("保存状态");
  const open=async()=>{await status.click();await q(".wire-part").nth(1).waitFor();};
  page.setDefaultTimeout(9600);
  await setViewport(1440,815);
  try{
    await q(".recent-row").first().click();
    await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
    await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
    await q(".index-card").filter({hasText:"反向采样"}).first().click();
    await q(".pair-code").filter({hasText:"p_sample_loop"}).waitFor();
    const first="只看最后一步。",mine="补充检查所有采样步骤。",other="另一处已复核采样均值。";
    await open();
    await reason.fill(first);
    await q(".wire-confirm input").check();
    await save.click();await dialog.waitFor({state:"hidden"});
    await open();
    await reason.fill(mine);
    await peer(page,root,first,other);
    await save.click();
    await q(".wire-conflict").filter({hasText:other}).waitFor();
    await capture("preserved");
    assert.equal(await reason.inputValue(),mine);
    assert.equal(await save.isDisabled(),true);
    assert.equal((await peer(page,root,other)).completion,"部分实现");
    await b("沿用已存状态并附上我的说明").click();
    await q(".wire-part").nth(1).waitFor();
    const joined=other+"\n\n"+mine;
    assert.equal(await reason.inputValue(),joined);
    assert.equal(await q(".wire-confirm input").isChecked(),false);
    await peer(page,root,other);
    await save.click();await dialog.waitFor({state:"hidden"});
    const merged=await peer(page,root,joined);
    assert.equal(merged.completion,"部分实现");assert.equal(merged.reviewed,false);
    await open();await reason.fill("应当放弃。");
    await peer(page,root,joined,"以这份为准");
    await save.click();await b("采用已存状态").click();
    assert.equal(await reason.inputValue(),"以这份为准");
    await b("关闭实现状态").click();
    await peer(page,root,"以这份为准");
    assert.deepEqual(files.map(f=>readFileSync(f)),initial);
    console.log("Second browsing context did not lose changes. Appending and adopting require a separate save.");
  }catch(e){await capture("failure");throw e;}
}
