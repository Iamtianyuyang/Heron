import assert from "node:assert/strict";
import path from "node:path";
import {readFileSync,writeFileSync,realpathSync} from "node:fs";
import {Client} from "../../tools/heron-mcp/node_modules/@modelcontextprotocol/sdk/dist/esm/client/index.js";
import {StdioClientTransport} from "../../tools/heron-mcp/node_modules/@modelcontextprotocol/sdk/dist/esm/client/stdio.js";
import {seed} from "./research-resume.mjs";

export async function seedKnowledge(page,root,catalog){
  const q=s=>page.locator(s);
  const b=name=>page.getByRole("button",{name,exact:true});
  const index=()=>JSON.parse(readFileSync(catalog,"utf8"));
  await q(".recent-row").first().click();await q(".reading-desk").waitFor();
  await b("论文库").click();
  await b("知识库位置").click();
  await page.getByLabel("知识库名称").fill("授权测试");
  await page.getByLabel("复制当前库，保留原库").uncheck();
  await page.getByLabel("在应用数据目录另建").check();
  await b("确认新建并切换").click();
  await q(".shelf .notice").filter({hasText:"已切换知识库"}).waitFor();
  await q(".shelf input[multiple]").setInputFiles(path.join(root,"papers/ddpm.pdf"));
  await q(".shelf .pdf-reader[data-text-ready=true]").waitFor({timeout:32000});
  const span=q('.shelf .pdf-page[data-page="0"] .pdf-text span').filter({hasText:"Denoising"}).first();
  await span.scrollIntoViewIfNeeded();
  const r=await span.boundingBox();
  await page.mouse.move(r.x+2,r.y+r.height/2);await page.mouse.down();
  await page.mouse.move(r.x+r.width-2,r.y+r.height/2,{steps:16});await page.mouse.up();
  await b("选中原文贴卡片").click();
  await q(".shelf aside input").fill("反向过程");
  await q(".shelf aside textarea").fill("逐步预测噪声");
  await b("保存到论文库").click();
  await b("编辑与共享范围").click();
  await q(".shelf aside select").selectOption("project");
  await b("保存卡片设置").click();
  await q(".shelf .notice").filter({hasText:"已更新论文库卡片"}).waitFor();
  await b("关闭论文库").click();
  assert.equal(realpathSync(catalog),catalog);
  const data=index(),paper=data.papers[0],card=paper.cards[0];
  assert.deepEqual(paper.scope[card.id],[root]);
  assert.equal(card.review,"confirmed");
  paper.cards.push({...card,id:"private",label:"反向 · 私有",summary:"绝不分享",parentId:card.id});
  paper.scope.private=[];
  paper.cards.push({...card,id:"ask",summary:"主动确认"});
  data.notes[paper.id]={title:"个人",text:"论文库秘密",terms:[]};
  writeFileSync(catalog,JSON.stringify(data));
  return {data,card};
}

export default async function({page,shot,setViewport,sleep}){
  const {root,source}=seed();
  const original=readFileSync(source);
  const catalog=path.join(realpathSync(process.env.HERON_DATA_DIR),"Heron-授权测试","heron-library.json");
  const index=()=>JSON.parse(readFileSync(catalog,"utf8"));
  const client=new Client({name:"heron-knowledge-test",version:"1"});
  const call=(tool,args={})=>client.callTool({name:"heron_"+tool,arguments:args});
  const q=s=>page.locator(s);
  const b=name=>page.getByRole("button",{name,exact:true});
  const take=name=>shot(path.join(process.env.HERON_E2E_SHOTS,"mcp-"+name+".png"));
  const access=q(".knowledge-access");
  const notice=text=>access.locator("[role=status]").filter({hasText:text}).waitFor();
  const search=async(method="keyword",query="反向")=>{
    const result=await call("library_search",{method,query});
    assert.deepEqual(Object.keys(result.structuredContent).sort(),["requestId","status"]);
    return result.structuredContent.requestId;
  };
  const fetch=id=>call("library_result",{requestId:id});
  const receive=async id=>{
    for(let i=0;i<50;i++){
      const r=await fetch(id);
      if(r.structuredContent){
        assert.ok(!/private|绝不分享|论文库秘密|\.pdf|project|study|主动确认|未授权/.test(JSON.stringify(r)));
        return r.structuredContent.materials;
      }
      assert.ok(r.isError);
      await sleep(180);
    }
    throw new Error("No reply from paired session");
  };
  page.setDefaultTimeout(17000);
  await setViewport(1720,950);
  try{
    await client.connect(new StdioClientTransport({command:process.execPath,args:[
      path.resolve("tools/heron-mcp/server.mjs"),"--project",root],stderr:"pipe"}));
    const unavailable=await call("library_search",{query:"反向"});
    assert.ok(unavailable.isError);
    const {card}=await seedKnowledge(page,root,catalog);
    const study=async()=>{await b("研究").click();await b("Agent 审阅").click();};
    await study();await b("权限管理").click();
    await access.locator("summary").filter({hasText:"连接 MCP 客户端"}).click();
    const receipt=(await call("pair_desktop")).structuredContent;
    await access.getByLabel("资料配对凭据").fill(JSON.stringify(receipt));
    await b("核对资料连接").click();
    await access.getByLabel("连接名称").fill("本机验收");
    await b("确认指纹并连接").click();
    await access.locator("small.live").waitFor();
    await call("context",{regionId:"reg_forward"});
    await access.locator("summary").filter({hasText:"近期资料访问"}).click();
    await access.locator(".history code").filter({hasText:"diffusion_utils.py"}).first().waitFor();
    await take("pair");
    const first=await search();
    await b("本机查看候选").click();
    await access.locator(".material").first().waitFor();
    assert.equal(await access.locator(".material").count(),2);
    assert.doesNotMatch(await access.innerText(),/绝不分享|论文库秘密/);
    assert.deepEqual(await fetch(first),unavailable);
    await access.locator(".material").filter({hasText:"逐步预测"}).locator("input").check();
    await take("manual");
    await b("仅分享选中的 1 张").click();
    const only=[{title:"反向过程",text:"逐步预测噪声"}];
    assert.deepEqual(await receive(first),only);
    assert.deepEqual(await fetch(first),unavailable);
    await access.locator("summary").filter({hasText:"单独授权目录检索"}).click();
    await b("预览可授权的卡片").click();
    await b("允许自动检索这 1 张").waitFor();
    assert.doesNotMatch(await access.innerText(),/主动确认|绝不分享|论文库秘密/);
    await take("directory");
    await b("允许自动检索这 1 张").click();
    await notice("目录授权生效");
    await b("关闭研究").click();
    await q(".study").waitFor({state:"hidden"});
    const second=await search("related");
    assert.deepEqual(await receive(second),only);
    assert.equal(await q(".study").isVisible(),false);
    const hidden=await search("keyword","绝不分享");
    assert.deepEqual(await receive(hidden),[]);
    await study();await b("权限管理").click();
    await b("撤销目录授权").click();
    await notice("目录授权已撤销");
    await setViewport(1060,700);
    const manual=await search();
    await b("本机查看候选").click();
    await access.locator(".material").first().waitFor();
    await access.locator(".material").first().locator("input").check();
    const changed=index();
    changed.papers[0].scope[card.id]=[];
    writeFileSync(catalog,JSON.stringify(changed));
    await b("仅分享选中的 1 张").click();
    await access.locator("[role=alert]").waitFor();
    assert.deepEqual(await fetch(manual),unavailable);
    await take("changed");
    await b("拒绝本次").click();
    await notice("未分享资料");
    await sleep(650);
    await b("暂停资料检索").click();
    const stopped=await search();
    await sleep(1400);
    assert.equal(await b("本机查看候选").count(),0);
    assert.deepEqual(await fetch(stopped),unavailable);
    await b("恢复逐次确认").click();
    await b("本机查看候选").waitFor();
    await q(".knowledge > summary").click();
    await b("只用项目资料").click();
    await b("允许手动选取").waitFor();
    await b("本机查看候选").waitFor({state:"hidden"});
    assert.deepEqual(await fetch(stopped),unavailable);
    await b("断开资料连接").click();await notice("连接已断开");
    await sleep(650);
    assert.deepEqual(await fetch(stopped),unavailable);
    assert.deepEqual(await call("library_search",{query:"反向"}),unavailable);
    assert.deepEqual(readFileSync(source),original);
    assert.deepEqual(index(),changed);
    console.log("knowledge-agent: real stdio pairing, audit, explicit one-use release, directory search, revocation, private content, changed scope and strict project policy OK");
  }catch(e){
    console.log("test step",await q(".shelf .notice,.knowledge-access [role=alert],.knowledge-access [role=status]").allTextContents());
    await take("failure");
    throw e;
  }finally{await client.close();}
}

