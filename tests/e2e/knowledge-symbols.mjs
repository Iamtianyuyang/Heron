import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync,writeFileSync,realpathSync} from "node:fs";
import {Client} from "../../tools/heron-mcp/node_modules/@modelcontextprotocol/sdk/dist/esm/client/index.js";
import {StdioClientTransport} from "../../tools/heron-mcp/node_modules/@modelcontextprotocol/sdk/dist/esm/client/stdio.js";
import {seed} from "./research-resume.mjs";
import {seedKnowledge} from "./knowledge-agent.mjs";

export default async function({page,shot,setViewport,sleep}){
  const {root,source}=seed();
  const registry=path.join(root,"theory/links.yaml");
  const pdf=path.join(root,"papers/ddpm.pdf");
  const original=[source,registry,pdf].map(p=>readFileSync(p));
  const catalog=path.join(realpathSync(process.env.HERON_DATA_DIR),"Heron-授权测试","heron-library.json");
  const client=new Client({name:"heron-term-test",version:"1"});
  const call=(tool,args={})=>client.callTool({name:"heron_"+tool,arguments:args});
  const q=s=>page.locator(s);
  const b=name=>page.getByRole("button",{name,exact:true});
  const take=name=>shot(path.join(process.env.HERON_E2E_SHOTS,"dictionary-"+name+".png"));
  const access=q(".knowledge-access");
  const search=async(query="t",regionId="reg_sampling")=>{
    const result=await call("symbol_lookup",{regionId,query});
    assert.deepEqual(Object.keys(result.structuredContent).sort(),["requestId","status"]);
    return result.structuredContent.requestId;
  };
  const fetch=id=>call("library_result",{requestId:id});
  const receive=async id=>{
    for(let i=0;i<45;i++){
      const r=await fetch(id);
      if(r.structuredContent){
        assert.ok(!/private|绝不分享|论文库秘密|\.pdf|project|study|主动确认|未授权|reg_|私有|备注/.test(JSON.stringify(r)));
        return r.structuredContent.materials;
      }
      assert.ok(r.isError);
      await sleep(180);
    }
    throw new Error("No reply from paired session");
  };
  page.setDefaultTimeout(16000);
  await setViewport(1720,954);
  try{
    await client.connect(new StdioClientTransport({command:process.execPath,args:[
      path.resolve("tools/heron-mcp/server.mjs"),"--project",root],stderr:"pipe"}));
    const blocked=await call("symbol_lookup",{regionId:"reg_sampling",query:"t"});
    assert.ok(blocked.isError);
    await seedKnowledge(page,root,catalog);
    await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
    await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
    await b("研究").click();await b("关联与符号").click();
    await q(".matrix-card").filter({hasText:"反向采样"}).locator("input").check();
    const add=async meaning=>{
      await q(".study summary").filter({hasText:"添加释义"}).click();
      const f=q(".study form").filter({hasText:"保存释义"});
      for(const [name,text] of [["符号","τ"],["变量","t"],["维度","标量"],["备注","私有备注"]]){
        await f.getByLabel(name,{exact:true}).fill(text);
      }
      await f.locator("textarea").fill(meaning);
      await b("保存释义").click();
      await q(".term-entry").filter({hasText:meaning}).waitFor();
    };
    const meaning="当前采样步骤";
    await add(meaning);await add("未授权的同名释义");
    await b("Agent 审阅").click();await b("权限管理").click();
    await access.locator("summary").filter({hasText:"连接 MCP 客户端"}).click();
    const receipt=(await call("pair_desktop")).structuredContent;
    await access.getByLabel("资料配对凭据").fill(JSON.stringify(receipt));
    await b("核对资料连接").click();
    await access.getByLabel("连接名称").fill("本机词典验收");
    await b("确认指纹并连接").click();
    await access.locator("small.live").waitFor();
    await access.locator("summary").filter({hasText:"单独授权目录检索"}).click();
    await b("预览可授权的卡片").click();
    await b("允许自动检索这 1 张").click();
    await access.locator("[role=status]").filter({hasText:"目录授权生效"}).waitFor();
    const ticket=await search();
    await b("本机查看候选").waitFor();await sleep(1200);
    assert.deepEqual(await fetch(ticket),blocked);
    await b("本机查看候选").click();
    await access.locator(".material").filter({hasText:meaning}).locator("input").check();
    assert.equal(await access.locator(".material").count(),2);
    assert.equal(await access.locator(".material input:checked").count(),1);
    await take("confirm");
    assert.deepEqual(await fetch(ticket),blocked);
    await b("仅分享选中的 1 条释义").click();
    assert.deepEqual(await receive(ticket),[{title:"τ ↔ t · 标量",text:meaning}]);
    assert.deepEqual(await fetch(ticket),blocked);
    const other=await search("t","reg_forward");
    await b("本机查看候选").click();
    await access.getByText("该区域没有已确认的匹配释义。").waitFor();
    await b("拒绝本次").click();
    await sleep(1150);
    assert.deepEqual(await fetch(other),blocked);
    const stale=await search("τ");
    await b("本机查看候选").click();
    await access.locator(".material").filter({hasText:meaning}).locator("input").check();
    const newer=JSON.parse(original[1].toString());
    newer.regions.find(r=>r.id==="reg_sampling").label="已更换";
    writeFileSync(registry,JSON.stringify(newer));
    await b("仅分享选中的 1 条释义").click();
    await access.locator("[role=alert]").waitFor();
    assert.deepEqual(await fetch(stale),blocked);
    await take("stale");
    await b("断开资料连接").click();await sleep(800);
    assert.deepEqual(await fetch(stale),blocked);
    assert.deepEqual([source,pdf].map(f=>readFileSync(f)),[original[0],original[2]]);
    assert.deepEqual(JSON.parse(readFileSync(registry,"utf8")),newer);
    console.log("Paired symbol and variable lookup, separate explicit grant despite directory access, exact origin, conflict, single use and no private fields OK");
  }catch(e){
    console.log("test step",await q(".study [role=alert],.knowledge-access [role=status],.study .notice").allTextContents());
    await take("failure");throw e;
  }finally{await client.close();}
}
