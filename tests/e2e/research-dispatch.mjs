import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync} from "node:fs";
import {seed} from "./research-resume.mjs";
import {Client} from "../../tools/heron-mcp/node_modules/@modelcontextprotocol/sdk/dist/esm/client/index.js";
import {StdioClientTransport} from "../../tools/heron-mcp/node_modules/@modelcontextprotocol/sdk/dist/esm/client/stdio.js";

// Talk to the bundled stdio server. No agent runtime, remote model or user
// profile is required. Exercise the UI with real pointer and keyboard events.
export default async function run({page,shot,sleep,setViewport}){
  const {root,source}=seed();
  const client=new Client({name:"heron-dispatch-test",version:"1"});
  const call=(tool,args={})=>client.callTool({name:"heron_"+tool,arguments:args});
  const b=name=>page.getByRole("button",{name,exact:true});
  const q=s=>page.locator(s);
  const label=name=>page.getByLabel(name,{exact:true});
  const take=name=>shot(path.join(process.env.HERON_E2E_SHOTS,"dispatch-"+name+".png"));
  const waitJob=async()=>{
    for(let i=0;i<40;i++){
      const task=(await call("take_task")).structuredContent;
      if(task)return task;
      await sleep(150);
    }
    throw new Error("The desktop did not send a task.");
  };
  const submit=async(id,packet)=>{
    const outcome=await call("submit_result",{taskId:id,result:JSON.stringify(packet)});
    assert.equal(outcome.structuredContent?.status,"queued-for-review",JSON.stringify(outcome.content));
  };
  const paper="papers/ddpm.pdf";
  const first="reg_forward";
  const links=path.join(root,"theory/links.yaml");
  const originals=[source,links].map(file=>readFileSync(file));
  const unchanged=()=>assert.deepEqual([source,links].map(file=>readFileSync(file)),originals);
  const state=()=>page.evaluate(()=>({
    paper:document.querySelector(".pdf-reader")?.scrollTop,
    file:document.querySelector("#unified-code-pane .panel-head")?.textContent,
    text:[...document.querySelectorAll(".source-editor-root .view-line")].slice(0,6).map(line=>[line.innerText,line.getBoundingClientRect().top]),
    focus:document.activeElement?.className,
  }));
  const view=async()=>{await b("研究").click();await b("Agent 审阅").click();};
  const send=async(mode="peek",scope="当前卡片")=>{
    await label("收到候选时").selectOption(mode);
    await label("查找范围").selectOption({label:scope});
    await b("交给当前会话…").click();
    await b("确认发送任务").click();
    const task=await waitJob();
    assert.equal(task.paper,paper);
    assert.equal(task.regionId,scope==="当前卡片"?first:undefined);
    return task;
  };
  const preview=q(".candidate-layer aside");
  const card=q(".index-card").filter({hasText:"前向加噪"});
  const current=async()=>{
    await card.click();
    await q('.region-frame[data-region-id="reg_forward"]').first().waitFor();
    await sleep(400);
  };
  const reset=async()=>{
    await b("关闭回复").click();
    await b("关闭研究").click();
  };
  page.setDefaultTimeout(14000);
  try{
    await client.connect(new StdioClientTransport({command:process.execPath,args:[
      path.resolve("tools/heron-mcp/server.mjs"),"--project",root],stderr:"pipe"}));
    assert.ok((await call("take_task")).isError);
    await setViewport(1920,1080);
    await q(".recent-row").first().click();
    await q(".index-document").filter({hasText:"ddpm.pdf"}).click();
    await q(".pdf-reader[data-text-ready=true]").waitFor({timeout:30000});
    await current();
    await view();
    await b("权限管理").click();
    const access=q(".knowledge-access");
    await access.locator("summary").filter({hasText:"连接 MCP 客户端"}).click();
    const receipt=(await call("pair_desktop")).structuredContent;
    await access.getByLabel("资料配对凭据").fill(JSON.stringify(receipt));
    await b("核对资料连接").click();
    await access.getByLabel("连接名称").fill("DDPM · 本机会话");
    await b("确认指纹并连接").click();
    await access.locator("small.live").waitFor();
    await b("← 返回审阅").click();
    assert.equal(await label("收到候选时").inputValue(),"peek");
    const task=await send();
    await b("关闭研究").click();
    const context=(await call("context",{regionId:first})).structuredContent;
    const alt=context.sources.find(s=>s.path.endsWith("_2.py"));
    const hint={file:alt.path,start:alt.start+7,excerpt:alt.excerpt.split(/\r?\n/).slice(7,11).join("\n"),
      evidence:"式 (4) · 累积系数与独立噪声",mapping:"x₀ → x_start · ε → noise",suggestion:"核对两项权重和时间索引"};
    const propose=async(regionId,candidates)=>(await call("propose_links",{regionId,candidates})).structuredContent;
    const packet=await propose(first,[hint]);
    assert.ok(packet?.startHash);
    await sleep(350);
    const before=await state();
    await submit(task.id,packet);
    await b("有新的候选建议").waitFor();
    await preview.waitFor({timeout:3500});
    assert.match(await preview.innerText(),/sqrt_alphas_cumprod/);
    assert.equal(await preview.locator("pre").evaluate(p=>p.scrollWidth>p.clientWidth),false);
    assert.deepEqual(await state(),before);
    unchanged();
    await take("peek");
    await page.keyboard.press("Escape");
    await preview.waitFor({state:"hidden"});
    assert.deepEqual(await state(),before);
    await b("有新的候选建议").click();
    await reset();

    await current();await view();
    const scrollJob=await send();
    await b("关闭研究").click();
    const reader=q(".pdf-reader");
    const oldScroll=await reader.evaluate(e=>e.scrollTop);
    await reader.hover();
    await page.mouse.wheel(0,315);
    await sleep(500);
    assert.notEqual(await reader.evaluate(e=>e.scrollTop),oldScroll);
    const left=await state();
    await submit(scrollJob.id,packet);
    await b("有新的候选建议").waitFor();
    await sleep(400);
    assert.equal(await preview.count(),0);
    assert.deepEqual(await state(),left);
    await b("有新的候选建议").click();await reset();

    await setViewport(1420,820);
    await current();await view();
    const stale=await send();
    await b("关闭研究").click();
    const wrong=await propose(first,[{...hint,excerpt:"outdated code"}]);
    await submit(stale.id,wrong);
    await b("有新的候选建议").waitFor();await sleep(450);
    assert.equal(await preview.count(),0);
    await b("有新的候选建议").click();await reset();
    await current();await view();
    const other=await send();
    await b("关闭研究").click();
    await q(".index-card").filter({hasText:"反向采样"}).click();
    await page.waitForFunction(()=>parseInt(document.querySelector(".doc-page-indicator")?.innerText)===4);
    await submit(other.id,packet);
    await b("有新的候选建议").waitFor();await sleep(400);
    assert.equal(await preview.count(),0);
    assert.equal(parseInt(await q(".doc-page-indicator").innerText()),4);
    await b("有新的候选建议").click();await reset();
    await current();await view();
    const pending=await send();
    await b("停止接收").click();
    await b("关闭回复").waitFor();
    await sleep(900);
    assert.ok((await call("submit_result",{taskId:pending.id,result:JSON.stringify(packet)})).isError);
    await reset();
    await current();await view();
    const quiet=await send("quiet");
    await b("关闭研究").click();
    await submit(quiet.id,packet);
    await b("有回复").waitFor();await sleep(400);
    assert.equal(await preview.count(),0);
    await b("有回复").click();
    assert.equal(await label("收到候选时").inputValue(),"quiet");
    await reset();

    await current();await view();
    const typo=await send();
    await b("关闭研究").click();
    const code=q(".source-editor-root .view-line").filter({hasText:"def q_sample("}).first();
    await code.click();await page.keyboard.press("End");
    await page.keyboard.type(" # local");
    await q(".source-editor-root .view-line").filter({hasText:"# local"}).first().waitFor();
    const edited=await state();
    await submit(typo.id,packet);
    await b("有新的候选建议").waitFor();await sleep(400);
    assert.equal(await preview.count(),0);
    assert.deepEqual(await state(),edited);
    await page.keyboard.type("_still_here");
    await q(".source-editor-root .view-line").filter({hasText:"# local_still_here"}).first().waitFor();
    await take("editing");
    await page.keyboard.press("Control+z");
    await b("有新的候选建议").click();await reset();
    unchanged();
    await current();await view();
    const full=await send("batch","整篇论文");
    assert.match(full.prompt,/nextOffset/);
    for(const page of [2,2,4]){
      let offset=0;
      do{
        const part=(await call("read_document",{file:paper,page,offset})).structuredContent;
        offset=part.nextOffset;
      }while(offset!==null);
    }
    await q(".job-status p").filter({hasText:/已读取 2 \/ \d+ 页/}).waitFor();
    await take("pages");
    const second=await propose("reg_posterior",[{...hint,evidence:"核对采样权重"}]);
    await submit(full.id,{format:"heron-batch-v1",report:"仅查看第 2 和 4 页，其余待核对。",groups:[packet,second]});
    await q(".study").getByRole("button",{name:"批量审阅",exact:true}).click();
    const choices=q(".review-list button");
    await choices.nth(1).click();
    await q(".suggestion").filter({hasText:"核对采样权重"}).waitFor();
    await choices.nth(0).click();
    await q(".suggestion").filter({hasText:"核对两项权重"}).waitFor();
    await q(".suggestion input").first().check();
    await take("review");
    unchanged();
    await b("确认所选关联").click();
    await q(".study [role=status]").filter({hasText:"已确认所选关联"}).waitFor();
    const after=readFileSync(links,"utf8");
    assert.match(after,/核对两项权重/);
    assert.doesNotMatch(after,/核对采样权重/);
    assert.deepEqual(readFileSync(source),originals[0]);
    await q(".suggestion").filter({hasText:"核对采样权重"}).waitFor();
    console.log("real desktop dispatch, passive peek, Escape, scroll, quiet, editable cursor, verified page reads and selective batch acceptance passed");
  }catch(error){
    console.log("dispatch",await q(".study [role=status],.study [role=alert],.job-status,.study-progress").allTextContents());
    await take("failure");throw error;
  }finally{await client.close();}
}
