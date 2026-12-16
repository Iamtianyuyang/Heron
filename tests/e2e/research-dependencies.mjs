import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync,writeFileSync,realpathSync} from "node:fs";
import {seed} from "./research-resume.mjs";
import {Client} from "../../tools/heron-mcp/node_modules/@modelcontextprotocol/sdk/dist/esm/client/index.js";
import {StdioClientTransport} from "../../tools/heron-mcp/node_modules/@modelcontextprotocol/sdk/dist/esm/client/stdio.js";

// Mark only the matching synthetic transaction in the isolated profile as if
// the process exited between the file writes and the final journal commit.
async function interrupt(page,root){
  assert.equal(process.env.HERON_E2E_ISOLATED,"1");
  assert.equal(realpathSync(root),path.join(path.dirname(realpathSync(process.env.HERON_DATA_DIR)),"project"));
  assert.equal(await page.evaluate(root=>new Promise((resolve,reject)=>{
    const request=indexedDB.open("heron.research");
    request.onsuccess=()=>{
      const db=request.result;
      const tx=db.transaction("history","readwrite"),store=tx.objectStore("history");
      const read=store.getAll(IDBKeyRange.bound([root],[root,[]]));
      let count=0;
      read.onsuccess=()=>{
        const matches=read.result.filter(r=>r.reason==="分开检查三份实现"&&r.group?.files.length===2&&r.status==="saved");
        if(matches.length!==2||matches[0].group.id!==matches[1].group.id)return;
        for(const row of matches){
          store.put({...row,status:"pending"},[root,row.path,row.id]);
          count++;
        }
      };
      tx.oncomplete=()=>{db.close();resolve(count);};
      tx.onabort=()=>reject(tx.error);
    };
    request.onerror=()=>reject(request.error);
  }),root),2);
}

export default async function({page,setViewport,shot}){
  const {root,source}=seed();
  const manifest=path.join(root,"theory/links.yaml");
  const saved=JSON.parse(readFileSync(manifest,"utf8"));
  const extra="code/reference.py";
  writeFileSync(path.join(root,extra),readFileSync(source),{flag:"wx"});
  const link=saved.links.find(l=>l.id==="lnk_forward");
  saved.links.push({...link,id:"lnk_extra",code:{...link.code,path:extra}});
  writeFileSync(manifest,JSON.stringify(saved));
  const client=new Client({name:"heron-draft-groups",version:"1"});
  await client.connect(new StdioClientTransport({command:process.execPath,args:[
    path.resolve("tools/heron-mcp/server.mjs"),"--project",root],stderr:"pipe"}));
  let proposal;
  try{
    const call=(name,args)=>client.callTool({name:"heron_"+name,arguments:args});
    const list=(await call("context",{regionId:"reg_forward"})).structuredContent.sources;
    assert.equal(list.length,3);
    const changes=list.map(s=>({linkId:s.id,before:s.excerpt,after:"  # grouped DDPM\n"+s.excerpt}));
    const groups=list.map((s,i)=>({title:["前向系数","对照实现","独立参考"][i],links:[s.id],requires:i===1?[list[0].id]:[]}));
    const prepare=groups=>call("prepare_draft",{purpose:"分开检查三份实现",evidence:"DDPM 式 (4)",changes,groups});
    assert.ok((await prepare(groups.slice(0,2))).isError);
    proposal=(await prepare(groups)).structuredContent;
    assert.deepEqual(proposal.groups,groups);
  }finally{await client.close();}
  const files=proposal.changes.map(c=>realpathSync(path.join(root,c.file)));
  assert.ok(files.every(f=>f.startsWith(root+path.sep+"code"+path.sep)));
  const disk=()=>files.map(file=>readFileSync(file,"utf8"));
  const original=disk();
  const changed=original.map((s,i)=>s.replace(proposal.changes[i].before,proposal.changes[i].after));
  const local=original[1].replace(proposal.changes[1].before,"  # external edit");
  assert.notEqual(local,original[1]);
  const q=s=>page.locator(s),b=name=>page.getByRole("button",{name,exact:true});
  const shotOf=name=>shot(path.join(process.env.HERON_E2E_SHOTS,"dependency-"+name+".png"));
  const history=async()=>{
    await b("研究").click();
    await b("研究记录").click();
    await q(".study-item").filter({hasText:"未确认"}).first().click();
    await q(".group-recovery").waitFor();
  };
  page.setDefaultTimeout(13000);
  try{
    await setViewport(1640,900);
    await q(".recent-row").first().click();
    await q(".reading-desk").waitFor();
    await b("研究").click();await b("Agent 审阅").click();
    const raw=page.getByLabel("Agent 草稿 JSON");
    await raw.fill(JSON.stringify(proposal));
    writeFileSync(files[1],local);
    await b("核对并预览").click();
    await q(".conflicts summary").click();
    await q(".conflicts pre").filter({hasText:"external edit"}).waitFor();
    const checks=q(".group-path input");
    const selection=()=>checks.evaluateAll(nodes=>nodes.map(node=>node.checked));
    assert.deepEqual(await selection(),[false,false,true]);
    assert.deepEqual(disk(),[original[0],local,original[2]]);
    await shotOf("conflict");
    await b("确认写入并保留快照").click();
    await q(".study [role=status]").filter({hasText:"已保留为草稿"}).waitFor();
    assert.deepEqual(disk(),[original[0],local,changed[2]]);
    assert.equal(JSON.parse(await raw.inputValue()).groups.length,2);
    writeFileSync(files[1],original[1]);
    await b("核对并预览").click();
    await checks.nth(1).uncheck();
    assert.deepEqual(await selection(),[false,false]);
    await checks.nth(0).check();
    assert.deepEqual(await selection(),[true,true]);
    await b("核对并预览").click();
    await q(".study").getByTitle(proposal.changes[1].file,{exact:true}).click();
    await b("确认写入整组并保留快照").click();
    await q(".study [role=status]").filter({hasText:"待复核"}).waitFor();
    assert.deepEqual(disk(),changed);
    await b("关闭研究").click();
    await interrupt(page,root);
    await b("研究").click();
    await q(".study [role=status]").filter({hasText:"已核对 1 组中断记录"}).waitFor();
    assert.deepEqual(disk(),changed);
    await b("关闭研究").click();

    await interrupt(page,root);
    writeFileSync(files[1],local);
    await history();
    await q(".group-recovery").filter({hasText:"记录不全"}).waitFor();
    assert.equal(await b("回退已写入的部分…").count(),0);
    assert.deepEqual(disk(),[changed[0],local,changed[2]]);
    await b("关闭研究").click();
    writeFileSync(files[1],original[1]);
    await history();
    await b("回退已写入的部分…").click();
    assert.equal(await b("确认回退文件").count(),0);
    await q(".history-diff .view-line").filter({hasText:"grouped DDPM"}).first().waitFor();
    await shotOf("recovery");
    await b("确认还原中断的修改组").click();
    await q(".study [role=status]").filter({hasText:"退回写入前"}).waitFor();
    assert.deepEqual(disk(),[original[0],original[1],changed[2]]);
    console.log("Dependent changes held together, independent file applied, journal reconciled, local edit preserved and partial group restored.");
  }catch(e){
    console.log(await q(".study [role=status],.group-recovery,.conflicts summary").allTextContents());
    await shotOf("failure");throw e;
  }
}
