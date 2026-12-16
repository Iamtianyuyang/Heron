import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync} from "node:fs";
import {Client} from "../../tools/heron-mcp/node_modules/@modelcontextprotocol/sdk/dist/esm/client/index.js";
import {StdioClientTransport} from "../../tools/heron-mcp/node_modules/@modelcontextprotocol/sdk/dist/esm/client/stdio.js";
import {seed} from "./research-resume.mjs";

export default async function run({page,setViewport,shot}) {
  const {root}=seed();
  const client=new Client({name:"heron-permission-test",version:"1"});
  const call=async(name,args={})=>{
    const result=await client.callTool({name:"heron_"+name,arguments:args});
    assert.ok(result.structuredContent);
    return result.structuredContent;
  };
  try {
    await client.connect(new StdioClientTransport({command:process.execPath,args:[
      path.resolve("tools/heron-mcp/server.mjs"),"--project",root],stderr:"pipe"}));
    const peer=await call("identity");
    assert.equal(peer.persistent,false);
    const {sources}=await call("context",{regionId:"reg_forward"});
    const read=()=>sources.map(s=>readFileSync(path.join(root,s.path),"utf8"));
    const original=read();
    const q=s=>page.locator(s);
    const button=name=>page.getByRole("button",{name,exact:true});
    page.setDefaultTimeout(13000);
    await setViewport(1180,820);
    await q(".recent-row").first().click();
    await q(".reading-desk").waitFor();
    await button("研究").click();
    await button("Agent 审阅").click();
    const access=q(".study .access");
    await button("权限管理").click();
    await access.getByText(/权限管理 · 0 项有效/).waitFor();
    await access.getByText("添加直写授权").click();
    await access.getByLabel("连接凭据").fill(JSON.stringify(peer));
    await button("检查凭据").click();
    await access.getByLabel("Agent 名称").fill("隔离验证");
    assert.equal(await access.getByLabel("有效期").inputValue(),"session");
    await access.getByLabel("有效期").selectOption("once");
    await access.getByLabel(sources[0].path,{exact:true}).check();
    await button("确认指纹并授权").click();
    await button("暂停").click();
    await button("恢复").waitFor();
    await access.locator("article").filter({hasText:"已暂停"}).waitFor();
    assert.equal(await button("创建直写任务").count(),0);
    await button("恢复").click();
    const submit=async(items,bad=false)=>{
      await access.getByLabel("委托修改目标").fill("标明正向加噪公式");
      await button("创建直写任务").click();
      const challenge=(await access.locator("blockquote").innerText()).match(/challenge ([a-f0-9-]{36})/)[1];
      const response=await call("prepare_draft",{purpose:"标注式 4",evidence:"DDPM",challenge,
        changes:items.map(s=>({linkId:s.id,before:s.excerpt,after:"  # equation 4\n"+s.excerpt}))});
      const json=JSON.stringify(response);
      await access.getByLabel("签名回复").fill(bad ? json.replace("equation 4","modified") : json);
      await button("核验并按授权写入").click();
    };
    const message=part=>q(".study [role=status]").filter({hasText:part}).waitFor();
    await submit([sources[0]],true);
    await message("无法核验");
    assert.deepEqual(read(),original);
    await submit(sources);
    await message("超出范围");
    assert.deepEqual(read(),original);
    await submit([sources[0]]);
    await message("待复核");
    assert.equal(await button("创建直写任务").count(),0);
    assert.notEqual(read()[0],original[0]);
    assert.equal(read()[0].replace("  # equation 4\n",""),original[0]);
    assert.equal(read()[1],original[1]);
    await access.getByText("近期授权和写入记录").click();
    await access.getByText(/已提交复核/).scrollIntoViewIfNeeded();
    await shot(path.join(process.env.HERON_E2E_SHOTS,"authorization.png"));
    await button("撤销").click();
    await access.locator("article").waitFor({state:"hidden"});
    await button("关闭研究").click();
  } finally {await client.close();}
}
