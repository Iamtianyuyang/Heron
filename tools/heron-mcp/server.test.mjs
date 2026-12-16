import test from "node:test";
import { spawnSync } from "node:child_process";
import { readPeer, verifyReply, checkScope } from "../../frontend/src/lib/mcpGrants.ts";
import assert from "node:assert/strict";
import { mkdtemp, mkdir, writeFile, rm, symlink, readFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";

import {channelId,desktopSession,verifyOffer} from "../../frontend/src/lib/mcpChannel.ts";
import {setTimeout as pause} from "node:timers/promises";

test("real stdio desktop relay needs a verified local session and leaks no metadata before approval",async t=>{
  const {call,root,write}=await fixture(t);
  const search=()=>call("library_search",{query:"private-query"});
  assert.ok((await search()).isError);
  const receipt=(await call("pair_desktop")).structuredContent;
  const peer=await readPeer(JSON.stringify(receipt.peer),await (await import("node:fs/promises")).realpath(root));
  const id=await channelId(receipt);
  const folder=path.join(tmpdir(),"heron-mcp-v1-"+id);
  const prefix="heron-mcp-v1/"+id+"/"+peer.project+"\n";
  const request=async()=>{
    const body=await readFile(path.join(folder,"request"),"utf8");
    assert.ok(body.startsWith(prefix));
    assert.doesNotMatch(body,/private-query|code\/main|Another secret/);
    return body.slice(prefix.length);
  };
  const offer=await request();
  await assert.rejects(verifyOffer(receipt,offer,Date.now()+180000));
  await assert.rejects(verifyOffer({...receipt,peer:{...peer,session:crypto.randomUUID()}},offer));
  const client=await desktopSession(receipt,offer);
  const send=async data=>{
    const value=await client.reply(data);
    assert.doesNotMatch(value,/Another secret|inert-proposal/);
    await writeFile(path.join(folder,"response"),prefix+value);
  };
  const waitFor=async fn=>{
    for(let j=0;j<80;j++){
      const message=await request();
      if(!message.startsWith(".")){
        const snapshot=await client.read(message);
        if(fn(snapshot))return snapshot;
      }
      await pause(75);
    }
    assert.fail("timeout waiting for encrypted desktop frame");
  };
  assert.ok((await search()).isError);
  await send({kind:"connect"});
  await waitFor(v=>v.sequence>0);
  const first=await request();
  await assert.rejects(client.read(first.slice(0,25)+(first[25]==="A"?"B":"A")+first.slice(26)));
  await call("context",{regionId:"r"});
  const queued=(await search()).structuredContent;
  assert.deepEqual(Object.keys(queued).sort(),["requestId","status"]);
  const read=id=>call("library_result",{requestId:id});
  const denied=await read(queued.requestId);
  assert.ok(denied.isError);
  assert.deepEqual(denied,await read(crypto.randomUUID()));
  assert.ok((await search()).isError);
  const frame=await waitFor(v=>v.request?.id===queued.requestId);
  assert.equal(frame.request.text,"private-query");
  assert.ok(frame.audit.some(r=>r.tool==="heron_context"&&r.paths.includes("code/main.py")));
  await assert.rejects(client.read(first));
  const rows=[{title:"Allowed",text:"Another secret",paths:["no"],notes:"no"}];
  await send({kind:"share",id:crypto.randomUUID(),rows});
  await pause(500);
  assert.deepEqual(denied,await read(queued.requestId));
  await send({kind:"share",id:queued.requestId,rows});
  await waitFor(v=>!v.request);
  assert.deepEqual((await read(queued.requestId)).structuredContent,{materials:[{title:"Allowed",text:"Another secret"}]});
  assert.deepEqual(denied,await read(queued.requestId));
  assert.ok((await call("symbol_lookup",{regionId:"",query:"x"})).isError);
  const term=(await call("symbol_lookup",{regionId:"r",query:"x"})).structuredContent;
  const manual=await waitFor(v=>v.request?.id===term.requestId);
  assert.equal(manual.request.regionId,"r");
  assert.equal(manual.request.text,"x");
  assert.deepEqual(denied,await read(term.requestId));
  await send({kind:"decline",id:term.requestId});
  await waitFor(v=>!v.request);
  assert.deepEqual(denied,await read(term.requestId));
  const taskId=crypto.randomUUID(),paper="theory/note.md";
  const job={id:taskId,prompt:"inert-proposal",regionId:"r",paper,expires:Date.now()+300000};
  const submit=(data,id=taskId)=>call("submit_result",{taskId:id,result:JSON.stringify(data)});
  const proposal=(await call("propose_links",{regionId:"r",candidates:[{file:"code/main.py",
    start:1,excerpt:"x = 1",evidence:"test",suggestion:"review x"}]})).structuredContent;
  assert.ok((await call("take_task")).isError);
  await send({kind:"heartbeat",job});
  await waitFor(v=>v.acceptsJobs&&v.job?.id===taskId);
  assert.ok((await submit(proposal)).isError);
  assert.deepEqual((await call("take_task")).structuredContent,job);
  assert.deepEqual((await call("take_task")).structuredContent,job);
  await write(paper,"A".repeat(8000)+"尾");
  const chunk=offset=>call("read_document",{file:paper,offset});
  await chunk(8000);
  assert.equal((await waitFor(v=>v.job?.page===1)).job.complete,0);
  await chunk(0);
  await write(paper,"B".repeat(8000)+"尾");
  await chunk(8000);
  await chunk(0);
  await chunk(8000);
  await chunk(8000);
  assert.equal((await waitFor(v=>v.job?.complete===1)).job.pages,1);
  assert.ok((await submit(proposal,crypto.randomUUID())).isError);
  assert.ok((await submit({...proposal,regionId:"private"})).isError);
  assert.ok((await submit({format:"heron-signed-v1"})).isError);
  assert.ok((await submit({format:"heron-batch-v1",groups:[],report:"太".repeat(30000)})).isError);
  assert.ok((await submit(proposal)).structuredContent);
  assert.ok((await submit(proposal)).isError);
  const returned=await waitFor(v=>v.job?.stage==="returned");
  assert.deepEqual(returned.job.result,proposal);
  assert.doesNotMatch(await request(),/review x|inert-proposal/);
  const other={...job,id:crypto.randomUUID()};
  await send({kind:"heartbeat",job:other});
  await waitFor(v=>v.job?.id===other.id);
  await call("take_task");
  await send({kind:"heartbeat"});
  await waitFor(v=>!v.job);
  assert.ok((await submit(proposal,other.id)).isError);
  assert.equal(await readFile(path.join(root,"code/main.py"),"utf8"),"x = 1\npass\n");
  await send({kind:"disconnect"});
  for(let i=0;i<30;i++){
    if(!await readFile(path.join(folder,"request")).catch(()=>null))break;
    await pause(90);
  }
  await assert.rejects(readFile(path.join(folder,"request")),{code:"ENOENT"});
  assert.deepEqual(denied,await search());
});

test("pair renewal leaves replaced frames and unexpected files untouched",async t=>{
  const {call}=await fixture(t);
  const receipt=(await call("pair_desktop")).structuredContent;
  const id=await channelId(receipt);
  const folder=path.join(tmpdir(),"heron-mcp-v1-"+id);
  const invalid="heron-mcp-v1/"+id+"/"+receipt.peer.project+"\nforeign";
  const extra=path.join(folder,"other");
  const response=path.join(folder,"response");
  t.after(async()=>{
    // Only remove this test's own probes and empty temporary directory.
    for(const file of [response,extra])if(await readFile(file,"utf8")===invalid)await rm(file);
    await (await import("node:fs/promises")).rmdir(folder);
  });
  await writeFile(extra,invalid,{flag:"wx"});
  await writeFile(response,invalid);
  assert.ok((await call("pair_desktop")).structuredContent.exchange);
  assert.equal(await readFile(response,"utf8"),invalid);
  assert.equal(await readFile(extra,"utf8"),invalid);
  await assert.rejects(readFile(path.join(folder,"request")),{code:"ENOENT"});
});

async function connect(t, root) {
  const client = new Client({ name: "heron-contract", version: "1" });
  const transport = new StdioClientTransport({ command: process.execPath,
    args: [fileURLToPath(new URL("./server.mjs", import.meta.url)), "--project", root], stderr: "pipe" });
  t.after(() => client.close());
  await client.connect(transport);
  const uri = "heron://design/standards";
  assert.ok((await client.listResources()).resources.some(r => r.uri === uri));
  assert.match((await client.readResource({ uri })).contents[0].text, /--type-code/);
  const tools = (await client.listTools()).tools;
  assert.equal(tools.length, 15);
  assert.equal(tools.find(t=>t.name==="heron_notes")?.annotations.readOnlyHint,true);
  assert.ok(tools.some(t => t.name === "heron_prepare_draft"));
  const sessionTools=["heron_pair_desktop","heron_library_search","heron_library_result","heron_symbol_lookup","heron_take_task","heron_submit_result"];
  assert.deepEqual(tools.filter(t=>!t.annotations.readOnlyHint).map(t=>t.name).sort(),sessionTools.sort());
  assert.ok(tools.every(tool=>!tool.annotations.openWorldHint && !tool.annotations.destructiveHint));
  return (name, args = {}) => client.callTool({ name: "heron_" + name, arguments: args });
}

async function fixture(t) {
  const tmp = await mkdtemp(path.join(tmpdir(), "heron-mcp-"));
  t.after(() => rm(tmp, { recursive: true, force: true }));
  const root = path.join(tmp, "测试 project");
  for (const dir of ["theory", "code"]) await mkdir(path.join(root, dir), {recursive:true});
  const write = (file, data) => writeFile(path.join(root, file), data);
  await write("project.yaml", "name: Diffusion\n");
  await write("theory/note.md", "加噪与去噪");
  await write("code/main.py", "x = 1\npass\n");
  const theory = {path:"theory/note.md", start:{text:"加噪"}};
  const code = {path:"code/main.py", start:1, end:1, snippet:"x = 1",symbol:"add_noise"};
  const file = {schema:3, regions:[{id:"r", label:"加噪", theory}, {id:"private",label:"hidden",muted:true,theory}],
    links:[{id:"l",region_id:"r",code},{id:"m",region_id:"r",muted:true,code}]};
  const save = () => write("theory/links.yaml", JSON.stringify(file));
  await save();
  return { root, write, save, file, call: await connect(t,root) };
}

test("per-call source selection preserves similarly named paths and the original project",async t=>{
  const {call,root,file,save,write}=await fixture(t);
  for (const dir of ["ref","ref2"]){
    await mkdir(path.join(root,"code",dir));
    await write("code/"+dir+"/main.py","x = 1\n");
    file.links.push({...file.links[0],id:dir,code:{...file.links[0].code,path:"code/"+dir+"/main.py",symbol:"symbol_"+dir+"_" }});
  }
  await save();
  const args={excludeRoots:["code/ref"]};
  assert.equal((await call("search",{...args,query:"symbol_ref_"})).structuredContent.total,0);
  const result=(await call("context",{...args,regionId:"r"})).structuredContent;
  assert.deepEqual(result.sources.map(s=>s.path),["code/main.py","code/ref2/main.py"]);
  assert.equal((await call("context",{regionId:"r"})).structuredContent.sources.length,3);
  assert.ok((await call("search",{excludeRoots:["code/.."]})).isError);
});

test("drawing schema preserves saved mappings without exposing unlinked source blocks", async t => {
  const { file, save, call } = await fixture(t);
  file.schema = 4;
  file.regions[0].theory.area = { page: 2, left: 25, top: 15, right: 500000, bottom: 40000, digest: "a".repeat(64) };
  file.regions[0].theory.path = "papers/one.pdf";
  file.code_blocks = [{id:"unlinked", color:2, code:{path:"code/other.py",start:1,end:1,snippet:"private_value"}}];
  await save();
  assert.equal((await call("project")).structuredContent.linkCount, 1);
  assert.equal((await call("search", { query:"private_value" })).structuredContent.total, 0);
  const lookup = await call("lookup_line", { file:"code/main.py", line:1 });
  assert.equal(lookup.structuredContent.hits[0].regionId, "r");
  assert.ok(!JSON.stringify(lookup).includes("private_value"));
});

test("desktop folder references confer no source access to a project-only stdio client", async t => {
  const { file, call, save } = await fixture(t);
  const key = ".heron-ref/" + "d".repeat(64) + "/src/local.py";
  file.schema = 4;
  const code = { path:key, start:1, end:1, symbol:"local_private_symbol", snippet:"hidden_content" };
  file.links.push({ id:"outside", region_id:"r", code });
  file.code_blocks = [{ id:"foreign", code }];
  await save();
  assert.equal((await call("project")).structuredContent.linkCount,1);
  const result = await call("context", {regionId:"r"});
  assert.deepEqual(result.structuredContent.sources.map(source=>source.id),["l"]);
  assert.doesNotMatch(JSON.stringify(result), /local_private_symbol|heron-ref|hidden_content|outside/);
  for (const query of ["local_private_symbol","hidden_content","local.py"]) {
    assert.equal((await call("search",{query})).structuredContent.total,0);
  }
  assert.ok((await call("lookup_line",{file:key,line:1})).isError);
  assert.ok((await call("read_document",{file:key})).isError);
});

test("MCP discovery, saved documents, forward and reverse resolution track edits", async t => {
  const { call, write, root } = await fixture(t);
  const original = await readFile(path.join(root,"theory/links.yaml"));
  assert.equal((await call("project")).structuredContent.linkCount,1);
  assert.equal((await call("search",{query:"加噪 add_noise"})).structuredContent.cards[0].id,"r");
  assert.equal((await call("search",{query:"hidden"})).structuredContent.total,0);
  assert.ok((await call("context",{regionId:"private"})).isError);
  assert.equal((await call("read_document",{file:"theory/note.md"})).structuredContent.text,"加噪与去噪");
  const context = async () => (await call("context",{regionId:"r"})).structuredContent.sources[0];
  assert.equal((await context()).status,"exact");
  await write("code/main.py", "# note\r\nx = 1\r\n");
  assert.equal((await context()).status,"moved");
  assert.equal((await call("lookup_line",{file:"code/main.py",line:2})).structuredContent.hits[0].regionId,"r");
  await write("code/main.py", "pass\nx = 1\nx = 1\n");
  assert.equal((await context()).status,"stale");
  assert.equal((await context()).excerpt,undefined);
  assert.deepEqual(await readFile(path.join(root,"theory/links.yaml")),original);
});

test("pagination preserves the final card, target, reverse match and Markdown chunk", async t => {
  const { call, write, file, save } = await fixture(t);
  file.regions = Array.from({ length: 21 }, (_, i) => ({ ...file.regions[0], id: "r" + i }));
  file.links = Array.from({ length: 41 }, (_, i) => ({
    ...file.links[0], id: "l" + i, region_id: i === 40 ? "r20" : "r0",
  }));
  await save();
  const fetch = async (tool, args) => (await call(tool, args)).structuredContent;
  const search = await fetch("search");
  assert.equal(search.cards.length, 20);
  assert.equal((await fetch("search", { offset: search.nextOffset })).cards[0].id, "r20");
  const first = await fetch("context", { regionId: "r0" });
  assert.equal(first.sources.length, 4);
  assert.equal((await fetch("context", { regionId: "r0", offset: first.nextOffset })).sources[0].id, "l4");
  const query = { file: "code/main.py", line: 1 };
  const reverse = await fetch("lookup_line", query);
  assert.equal(reverse.hits.length, 40);
  const last = await fetch("lookup_line", { ...query, offset: reverse.nextOffset });
  assert.equal(last.hits[0].regionId, "r20");
  assert.equal(last.nextOffset, null);
  const doc = { file: "theory/note.md" };
  await write(doc.file, "文".repeat(8000) + "尾");
  const page = await fetch("read_document", doc);
  assert.equal((await fetch("read_document", { ...doc, offset: page.nextOffset })).text, "尾");
});

test("reject path escapes, junctions, malformed registry and missing sources", async t => {
  const { call,write,file,save,root } = await fixture(t);
  await write("../outside.md","SENSITIVE");
  await symlink(path.dirname(root),path.join(root,"theory","jump"),process.platform === "win32" ? "junction" : "dir");
  for (const name of ["theory/../../outside.md","theory/jump/outside.md","theory/..\\outside.md","theory/.git/a.md","C:/x.md","theory/note.md:stream.md"]) {
    const result = await call("read_document",{file:name});
    assert.ok(result.isError,name);
    assert.doesNotMatch(JSON.stringify(result),/SENSITIVE/);
  }
  file.links[0].code.path="code/missing.py";
  await save();
  assert.equal((await call("context",{regionId:"r"})).structuredContent.sources[0].status,"missing");
  file.links[0].code.path="code/../../private.py";
  await save();
  assert.equal((await call("context",{regionId:"r"})).structuredContent.sources[0].status,"unavailable");
  await write("theory/links.yaml","not: [valid");
  assert.ok((await call("search")).isError);
  await write("theory/links.yaml","x".repeat(1024*1024+1));
  assert.ok((await call("project")).isError);
});

test("candidate envelopes bind the current quote without granting arbitrary file reads",async t=>{
  const {call}=await fixture(t);
  const candidate={file:"code/variant.py",start:8,excerpt:"x = predict()",evidence:"Eq 3",mapping:"x → x"};
  const propose=(c,regionId="r")=>call("propose_links",{regionId,candidates:[c]});
  const value=(await propose(candidate)).structuredContent;
  assert.equal(value.format,"heron-candidates-v1");
  assert.equal(value.quote,"加噪");
  assert.equal(value.candidates[0].file,candidate.file);
  for(const file of ["code/../secret","code/CON.py","code/bad./a.py","code/invalid?/b.py",
    "code/project.yaml","code/PROJECT.YAML/main.py","code/"+("dir/".repeat(32))+"test.py"]) {
    assert.equal((await propose({...candidate,file})).isError,true,file);
  }
  assert.equal((await propose(candidate,"private")).isError,true);
});

test("a paired identity signs only verified excerpts and binds replies to a project, connection and task",async t=>{
  const {root,file,save,call}=await fixture(t);
  file.links[0].review=file.regions[0].review="confirmed";
  await save();
  const receipt=JSON.stringify((await call("identity")).structuredContent);
  const peer=await readPeer(receipt,root);
  await assert.rejects(readPeer(receipt,root+"-other"));
  const grant={id:"grant",peer,runtime:"mock",scope:["code/main.py"],paused:false,consumed:false,lifetime:"session"};
  const ticket={id:grant.id,challenge:crypto.randomUUID(),created:Date.now()};
  const changes=[{linkId:"l",before:"x = 1",after:"x = 2"}];
  const packet=(await call("prepare_draft",{challenge:ticket.challenge,purpose:"test",evidence:"a",changes})).structuredContent;
  const text=JSON.stringify(packet);
  assert.equal(JSON.parse(await verifyReply(text,grant,ticket)).changes[0].after,"x = 2");
  await assert.rejects(verifyReply(text.replace("x = 2","x = 9"),grant,ticket));
  await assert.rejects(verifyReply(text,{...grant,peer:{...peer,session:crypto.randomUUID()}},ticket));
  await assert.rejects(verifyReply(text,grant,{...ticket,challenge:crypto.randomUUID()}));
  await assert.rejects(verifyReply(text,grant,ticket,ticket.created+600001));
  checkScope(grant,["code/main.py"],"mock");
  for (const other of [{paused:true},{consumed:true},{runtime:"other"},{lifetime:"timed",expires:Date.now()-1}])
    assert.throws(()=>checkScope({...grant,...other},["code/main.py"],"mock"));
  assert.throws(()=>checkScope(grant,["code/main.py","code/other.py"],"mock"));
  assert.throws(()=>checkScope({...grant,scope:"project"},["code/../file.py"],"mock"));
  assert.equal(await readFile(path.join(root,"code/main.py"),"utf8"),"x = 1\npass\n");
});

test("draft packets require current confirmed excerpts and never change project data", async t => {
  const { root, file, call, save, write } = await fixture(t);
  file.links[0].review = "confirmed";
  file.regions[0].review = "confirmed";
  await save();
  const args = {purpose:"adjust", evidence:"Eq. 2", changes:[{linkId:file.links[0].id, before:"x = 1", after:"x = 2"}]};
  const result = await call("prepare_draft", args);
  assert.equal(result.structuredContent?.format,"heron-draft-v1");
  assert.equal(result.structuredContent.changes[0].file,"code/main.py");
  assert.equal(await readFile(path.join(root,"code/main.py"),"utf8"),"x = 1\npass\n");
  await write("code/main.py","x = 3\n");
  assert.ok((await call("prepare_draft",args)).isError);
  args.changes[0].linkId = "missing";
  assert.ok((await call("prepare_draft",args)).isError);
});

test("read-only MCP check reports usable counts, actionable startup failures and no private text",async t=>{
  const {root,file,save,write}=await fixture(t);
  const launch=(name,dir=root)=>spawnSync(process.execPath,[fileURLToPath(new URL(name,import.meta.url)),
    "--project",dir],{encoding:"utf8",windowsHide:true,timeout:15000});
  file.links[0].note="never print me";
  await save();
  const registry=path.join(root,"theory/links.yaml");
  const bytes=await readFile(registry);
  const check=launch("./check.mjs");
  assert.equal(check.status,0,check.stderr);
  assert.doesNotMatch(check.stdout+check.stderr,/never print me|Diffusion|main\.py|测试 project|x = 1/);
  assert.deepEqual(JSON.parse(check.stdout),{ok:true,tools:15,documents:1,regions:1,links:1,notes:1,sampled:1,resolved:1});
  assert.deepEqual(await readFile(registry),bytes);
  for(const name of ["./check.mjs","./server.mjs"]){
    const missing=launch(name,path.join(root,"code"));
    assert.equal(missing.status,1);
    assert.equal(missing.stdout,"");
    assert.match(missing.stderr,/Missing project\.yaml/);
    assert.doesNotMatch(missing.stderr,/测试 project|main\.py|file:\/\//);
  }
  await write("theory/links.yaml","private: [broken");
  const invalid=launch("./check.mjs");
  assert.equal(invalid.status,1);
  assert.equal(invalid.stdout,"");
  assert.match(invalid.stderr,/links\.yaml/);
  assert.doesNotMatch(invalid.stderr,/private|broken|测试 project/);
});

test("project notes distinguish the block, a connection and a nested parameter without exposing hidden data",async t=>{
  const {call,write,file,save,root}=await fixture(t);
  const [card,hidden]=file.regions;
  const [link,muted]=file.links;
  card.summary="整块注解";
  hidden.summary="private-card";
  link.note="先乘后加";
  muted.note="private-link";
  file.schema=4;
  const area={page:4,left:600,top:1000,right:1900,bottom:3000,digest:"a".repeat(64)};
  card.theory={...card.theory,path:"papers/paper.pdf"};
  file.regions.push({...card,id:"child",label:"T",parent_id:"r",summary:"参数说明",theory:{...card.theory,area}});
  file.links.push({...link,id:"token",region_id:"child",note:"时间步总数",code:{...link.code,symbol:"x",
    snippet:"x",start_column:1,end_column:2}});
  file.links.push({...link,id:"hidden-edge",region_id:"private",note:"private-edge"});
  file.links.push({...link,id:"external",code:{...link.code,path:".heron-ref/scope/secret.py"},note:"private-external"});
  await save();
  const original=await readFile(path.join(root,"theory/links.yaml"));
  const get=async(name,args={})=>{
    const out=await call(name,args);
    assert.ok(!out.isError,JSON.stringify(out.content));
    assert.doesNotMatch(JSON.stringify(out),/private-(card|link|edge|external)|hidden-edge|secret.py/);
    assert.deepEqual(out.structuredContent,JSON.parse(out.content[0].text));
    return out.structuredContent;
  };
  assert.equal((await get("search",{query:"时间步总数"})).cards[0]?.id,"child");
  assert.deepEqual((await get("search",{parentId:"r"})).cards.map(c=>c.id),["child"]);
  const data=await get("context",{regionId:"r"});
  assert.equal(data.sources[0].note,link.note);
  assert.deepEqual(data.children.map(r=>r.id),["child"]);
  const nested=await get("context",{regionId:"child"});
  assert.equal(nested.card.parentId,"r");
  assert.deepEqual(nested.card.area,area);
  const notes=await get("notes");
  assert.equal(notes.total,4);
  assert.deepEqual((await get("notes",{regionId:"r"})).items.map(i=>i.kind),["region","link"]);
  const one=await get("notes",{query:"总数",linkId:"token"});
  assert.equal(one.total,1);
  assert.equal(one.items[0].text,"时间步总数");
  assert.equal(one.items[0].page,4);
  assert.equal(one.items[0].startColumn,1);
  assert.doesNotMatch(JSON.stringify(one),/excerpt|x = 1/);
  assert.equal((await get("notes",{regionId:"private"})).total,0);
  assert.equal((await get("notes",{linkId:"unknown"})).total,0);
  await write("code/main.py","pass\n");
  const stale=(await get("notes",{linkId:"token"})).items[0];
  assert.equal(stale.status,"stale");
  assert.equal(stale.start,undefined);
  assert.equal(stale.text,"时间步总数");
  assert.deepEqual(await readFile(path.join(root,"theory/links.yaml")),original);
});

test("column lookup returns just the matching variable and containing lines, including moved UTF-16 offsets",async t=>{
  const {call,write,file,save}=await fixture(t);
  const link=file.links[0];
  const symbol="steps";
  const before="v = f('🌊', steps, bias)";
  const column=before.indexOf(symbol)+1;
  link.code.snippet=before;
  file.links.push({...link,id:"term",code:{...link.code,snippet:symbol,symbol,start_column:column,end_column:column+5}});
  await write("code/main.py",before+"\r\n");
  await save();
  const lookup=async(line,column)=>(await call("lookup_line",{file:"code/main.py",line,column})).structuredContent;
  const ids=r=>r.hits.map(h=>h.id);
  const context=async()=>(await call("context",{regionId:"r"})).structuredContent.sources.find(s=>s.id==="term");
  assert.equal((await context()).selection,symbol);
  assert.deepEqual(ids(await lookup(1,column)),["term","l"]);
  assert.deepEqual(ids(await lookup(1,column+4)),["term","l"]);
  assert.deepEqual(ids(await lookup(1,column+5)),["l"]);
  assert.deepEqual(ids(await lookup(1,column-1)),["l"]);
  assert.equal((await lookup(1)).hits.length,2);
  assert.ok((await call("lookup_line",{file:"code/main.py",line:1,column:0})).isError);
  await write("code/main.py","# moved\r\n    "+before+"\r\n");
  const moved=await context();
  assert.equal(moved.status,"moved");
  assert.equal(moved.start,2);
  assert.equal(moved.startColumn,column+4);
  assert.equal(moved.endColumn,column+9);
  assert.equal(moved.selection,symbol);
  assert.equal((await lookup(2,column)).hits.some(h=>h.id==="term"),false);
  assert.equal((await lookup(2,column+4)).hits[0].id,"term");
  await write("code/main.py","steps steps\n");
  assert.equal((await context()).status,"stale");
  assert.equal((await context()).selection,undefined);
  assert.deepEqual((await lookup(1,1)).hits,[]);
});

test("a parameter draft cannot replace adjacent source on the same line",async t=>{
  const {call,write,file,save}=await fixture(t);
  const before="scale = steps + 1";
  file.links[0].review=file.regions[0].review="confirmed";
  Object.assign(file.links[0].code,{symbol:"steps",snippet:"steps",start_column:9,end_column:14});
  await write("code/main.py",before+"\n");
  await save();
  const draft=after=>call("prepare_draft",{purpose:"rename",evidence:"T",changes:[{linkId:"l",before,after}]});
  assert.ok((await draft("scale = iterations + 1")).structuredContent);
  for(const text of ["scale = iterations + 2","other = steps + 1","scale = iterations\npass + 1",""]){
    assert.ok((await draft(text)).isError);
  }
});

test("read-only language support cannot produce unusable desktop drafts or candidates",async t=>{
  const {call,write,file,save}=await fixture(t);
  file.links[0].review=file.regions[0].review="confirmed";
  const change={linkId:"l",before:"x = 1",after:"x = 2"};
  for (const ext of ["mjs","vue","java","cxx"]) {
    const name="code/main."+ext;
    file.links[0].code.path=name;
    await write(name,"x = 1\n");
    await save();
    const source=(await call("context",{regionId:"r"})).structuredContent.sources[0];
    assert.equal(source.excerpt,"x = 1");
    const draft=await call("prepare_draft",{purpose:"change x",evidence:"x",changes:[change]});
    const candidate=await call("propose_links",{regionId:"r",candidates:[{file:name,start:1,excerpt:"x = 1",evidence:"x"}]});
    for(const result of [draft,candidate]) {
      if(ext==="cxx") assert.ok(result.structuredContent);
      else {
        assert.ok(result.isError);
        assert.match(result.content[0].text,/desktop/i);
      }
    }
  }
});

test("UTF-8 BOM, disjoint parameters and overlapping drafts use the desktop ranges",async t=>{
  const {call,write,file,save}=await fixture(t);
  const before="\uFEFFscore = alpha + beta";
  const l=file.links[0];
  l.review=file.regions[0].review="confirmed";
  Object.assign(l.code,{symbol:"alpha",snippet:"alpha",start_column:10,end_column:15});
  file.links.push({...l,id:"other",code:{...l.code,symbol:"beta",snippet:"beta",start_column:18,end_column:22}});
  await write("code/main.py",before+"\r\n");
  await save();
  const sources=(await call("context",{regionId:"r"})).structuredContent.sources;
  assert.equal(sources[0].excerpt,before);
  assert.equal(sources[0].startColumn,10);
  const lookup=column=>call("lookup_line",{file:"code/main.py",line:1,column});
  assert.equal((await lookup(9)).structuredContent.hits.length,0);
  assert.equal((await lookup(14)).structuredContent.hits[0].id,"l");
  const a={linkId:"l",before,after:before.replace("alpha","a")};
  const b={linkId:"other",before,after:before.replace("beta","weight")};
  const draft=changes=>call("prepare_draft",{purpose:"rename",evidence:"same line",changes});
  assert.equal((await draft([a,b])).structuredContent.changes.length,2);
  file.links[2].code=l.code;
  await save();
  const conflict=await draft([a,{...a,linkId:"other"}]);
  assert.ok(conflict.isError);
  assert.match(conflict.content[0].text,/overlap/i);
});

test("note pages preserve identities, omit excluded connections and reread updated source positions", async t=>{
  const {file,save,write,call}=await fixture(t);
  const main=file.links[0];
  file.regions[0].summary="Shared";
  file.links=Array.from({length:11},(_,i)=>({...main,id:"label"+i,note:i===0?"Shared":"change "+i}));
  file.links.push({...main,id:"extra",code:{...main.code,path:"code/ref/main.py"},note:"ignored origin"});
  await save();
  const notes=async(offset=0)=>(await call("notes",{offset,excludeRoots:["code/ref"]})).structuredContent;
  const first=await notes();
  assert.equal(first.total,12);
  assert.equal(first.items[0].kind,"region");
  assert.equal(first.items[1].mirrorsRegion,true);
  assert.equal(first.items[2].mirrorsRegion,false);
  assert.equal(first.nextOffset,10);
  const second=await notes(first.nextOffset);
  assert.deepEqual(second.items.map(n=>n.linkId),["label9","label10"]);
  assert.equal(second.nextOffset,null);
  assert.equal((await call("search",{query:"ignored origin",excludeRoots:["code/ref"]})).structuredContent.total,0);
  await write("code/main.py","# extra\nx = 1\n");
  const refreshed=(await notes()).items[1];
  assert.equal(refreshed.start,2);
  assert.equal(refreshed.status,"moved");
  assert.equal((await notes(12)).items.length,0);
});

test("line-level selections still accept whole line drafts, ambiguous or invalid columns do not",async t=>{
  const {file,save,call}=await fixture(t);
  const link=file.links[0];
  link.review=file.regions[0].review="confirmed";
  Object.assign(link.code,{start_column:1,end_column:6});
  await save();
  const edit={purpose:"two lines",evidence:"confirmed block",changes:[{linkId:"l",before:"x = 1",after:"x = 2\ny = 3"}]};
  assert.equal((await call("prepare_draft",edit)).structuredContent?.format,"heron-draft-v1");
  delete link.code.end_column;
  await save();
  const {sources}= (await call("context",{regionId:"r"})).structuredContent;
  assert.equal(sources[0].status,"stale");
  assert.equal(sources[0].excerpt,undefined);
  assert.ok((await call("prepare_draft",edit)).isError);
});

if (process.env.HERON_DDPM_PROJECT) test("live DDPM paper, both TensorFlow targets and optional T pairing", async t => {
  const root=path.resolve(process.env.HERON_DDPM_PROJECT);
  const file="code/diffusion_tf/diffusion_utils.py";
  const saved=await readFile(path.join(root,"theory/links.yaml"));
  const {parse}=await import("yaml");
  const registry=parse(saved.toString("utf8"));
  const paired=registry.links.find(link=>link.code.symbol==="num_timesteps");
  const expected=["lnk_forward","lnk_forward_alt","lnk_posterior","lnk_step","lnk_loop","lnk_loss"];
  if (paired) expected.push(paired.id);
  assert.deepEqual(registry.links.map(link=>link.id).sort(),expected.sort());
  const call=await connect(t,root);
  const {structuredContent:project}=await call("project");
  assert.equal(project.linkCount,expected.length);
  const page=await call("read_document",{file:"papers/ddpm.pdf",page:4});
  assert.equal(page.structuredContent.pages,25);
  assert.match(page.structuredContent.text,/Sampling/);
  const {cards}= (await call("search",{query:"反向采样"})).structuredContent;
  const sampling=cards.find(card=>card.id==="reg_sampling");
  assert.ok(sampling);
  const context=(await call("context",{regionId:sampling.id})).structuredContent;
  assert.equal(context.sources.length,2);
  assert.ok(context.sources.every(s=>s.status==="exact" && s.excerpt.includes("def p_sample")));
  const reverse=await call("lookup_line",{file,line:190});
  assert.equal(reverse.structuredContent.hits[0].regionId,sampling.id);
  for(const link of registry.links){
    const {code}=link;
    const probe={file:code.path,line:code.start};
    if(code.start_column) probe.column=code.start_column;
    const {hits}=(await call("lookup_line",probe)).structuredContent;
    const hit=hits.find(h=>h.id===link.id);
    assert.equal(hit?.regionId,link.region_id,link.id);
    assert.equal(hit.symbol,code.symbol);
  }
  for(const column of [27,28,40,41]){
    const {hits}=(await call("lookup_line",{file,line:194,column})).structuredContent;
    const ids=["lnk_loop"];
    if(paired && column>=28 && column<41) ids.push(paired.id);
    assert.deepEqual(hits.map(h=>h.id).sort(),ids.sort(),`column ${column}`);
  }
  if(paired){
    const {items}=(await call("notes",{linkId:paired.id})).structuredContent;
    assert.ok(items.some(n=>n.linkId===paired.id && n.text===paired.note && n.kind==="link"));
  }
  assert.deepEqual(await readFile(path.join(root,"theory/links.yaml")),saved);
});
