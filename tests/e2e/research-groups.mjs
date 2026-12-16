import assert from "node:assert/strict";
import path from "node:path";
import { readFileSync, writeFileSync } from "node:fs";
import { seed } from "./research-resume.mjs";
import { Client } from "../../tools/heron-mcp/node_modules/@modelcontextprotocol/sdk/dist/esm/client/index.js";
import { StdioClientTransport } from "../../tools/heron-mcp/node_modules/@modelcontextprotocol/sdk/dist/esm/client/stdio.js";

export default async function run({page,setViewport,shot}) {
  const {root}=seed();
  const client=new Client({name:"heron-group-test",version:"1"});
  let packet, links;
  try {
    await client.connect(new StdioClientTransport({command:process.execPath,
      args:[path.resolve("tools/heron-mcp/server.mjs"),"--project",root],stderr:"pipe"}));
    const response=await client.callTool({name:"heron_context",arguments:{regionId:"reg_forward"}});
    const changes=response.structuredContent.sources.map(src=>({
      linkId:src.id,before:src.excerpt,after:"  # DDPM (4)\n"+src.excerpt,
    }));
    const result=await client.callTool({name:"heron_prepare_draft",arguments:{purpose:"标记两份实现",evidence:"式 (4)",changes}});
    assert.ok(result.structuredContent,JSON.stringify(result.content).slice(0,200));
    packet=result.structuredContent;
    const item=packet.changes[0];
    const extra=await client.callTool({name:"heron_propose_links",arguments:{regionId:"reg_posterior",candidates:[{
      file:item.file,start:response.structuredContent.sources[0].start,excerpt:item.before,evidence:"Compare q_sample",mapping:"x → x_start",
    }]}});
    links=extra.structuredContent;
    assert.ok(links);
  } finally { await client.close(); }
  const paths=packet.changes.map(c=>path.resolve(root,c.file));
  assert.equal(new Set(paths).size,2);
  for (const file of paths) assert.ok(file.startsWith(root+path.sep+"code"+path.sep));
  const disk=()=>paths.map(file=>readFileSync(file,"utf8"));
  const original=disk();
  const q=s=>page.locator(s);
  const button=name=>page.getByRole("button",{name,exact:true});
  page.setDefaultTimeout(12500);
  await setViewport(1100,720);
  await q(".recent-row").first().click();
  await q(".reading-desk").waitFor();
  await button("研究").click();
  await button("Agent 审阅").click();
  await page.getByLabel("Agent 草稿 JSON").fill(JSON.stringify(packet));
  const edited=original[1].replace(packet.changes[1].before.split("\n")[0],"  # local edit");
  assert.notEqual(original[1],edited);
  writeFileSync(paths[1],edited);
  await button("核对并预览").click();
  await q(".study [role=status]").filter({hasText:/冲突|候选/}).waitFor();
  assert.deepEqual(disk(),[original[0],edited]);
  const options=q(".group-path input");
  await options.nth(1).uncheck();
  await button("核对并预览").click();
  await button("确认写入并保留快照").waitFor();
  await q(".agent-diff .view-line").filter({hasText:"DDPM (4)"}).first().waitFor();
  assert.deepEqual(disk(),[original[0],edited]);
  await button("合并全部").click();
  writeFileSync(paths[1],original[1]);
  await button("核对并预览").click();
  const commit=button("确认写入整组并保留快照");
  await commit.waitFor();
  assert.equal(await commit.isDisabled(),true);
  await q(".agent-diff .view-line").filter({hasText:"DDPM (4)"}).first().waitFor();
  await q(".study").getByTitle(packet.changes[1].file,{exact:true}).click();
  await q(".agent-diff .view-line").filter({hasText:"DDPM (4)"}).first().waitFor();
  await q(".study h3").filter({hasText:packet.changes[1].file}).waitFor();
  await shot(path.join(process.env.HERON_E2E_SHOTS,"group.png"));
  await commit.click();
  await q(".study [role=status]").filter({hasText:"待复核"}).waitFor();
  for (const [i,content] of disk().entries()) {
    assert.notEqual(content,original[i]);
    assert.equal(content.replace("  # DDPM (4)\n",""),original[i]);
  }
  await button("研究记录").click();
  await q(".study-item").filter({hasText:"标记两份实现"}).first().click();
  await q("summary").filter({hasText:"修改组"}).click();
  await button("整组回退…").click();
  await button("确认回退整组").click();
  await q(".study [role=status]").filter({hasText:"已回退"}).waitFor();
  assert.deepEqual(disk(),original);
  await button("Agent 审阅").click();
  const registry=path.join(root,"theory/links.yaml");
  const before=readFileSync(registry,"utf8");
  await page.getByLabel("Agent 草稿 JSON").fill(JSON.stringify(links));
  await button("核对并预览").click();
  await q(".suggestion input").check();
  assert.equal(readFileSync(registry,"utf8"),before);
  await button("确认所选关联").click();
  await q(".study [role=status]").filter({hasText:"已确认所选关联"}).waitFor();
  assert.ok(readFileSync(registry,"utf8").includes("Compare q_sample"));
  assert.deepEqual(disk(),original);
  await button("关闭研究").click();
}
