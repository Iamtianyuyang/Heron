import assert from "node:assert/strict";
import path from "node:path";
import { readFileSync } from "node:fs";
import { Client } from "../../tools/heron-mcp/node_modules/@modelcontextprotocol/sdk/dist/esm/client/index.js";
import { StdioClientTransport } from "../../tools/heron-mcp/node_modules/@modelcontextprotocol/sdk/dist/esm/client/stdio.js";
import blockActions from "./block-actions.mjs";

// Keep one actual stdio connection across desktop save and undo. A synthetic
// registry would miss serialization differences and obsolete cached results.
export default async function run(helpers) {
  const client=new Client({name:"heron-notes-e2e",version:"1"});
  const call=(name,args={})=>client.callTool({name:"heron_"+name,arguments:args});
  async function get(name,args={}) {
    const result=await call(name,args);
    assert.ok(!result.isError,JSON.stringify(result.content));
    assert.deepEqual(result.structuredContent,JSON.parse(result.content[0].text));
    return result.structuredContent;
  }
  let seenUndo=false;
  try {
    await blockActions(helpers,async ({root,linkId,meaning})=>{
      const registry=path.join(root,"theory/links.yaml");
      const saved=readFileSync(registry);
      const transport=new StdioClientTransport({command:process.execPath,
        args:[path.resolve("tools/heron-mcp/server.mjs"),"--project",root],stderr:"inherit"});
      await client.connect(transport);
      const paper="papers/ddpm.pdf",file="code/diffusion_tf/diffusion_utils.py";
      const project=await get("project");
      assert.equal(project.linkCount,7);
      const pdf=await get("read_document",{file:paper,page:4});
      assert.equal(pdf.pages,25);
      assert.match(pdf.text,/Algorithm\s+2\s+Sampling/i);
      const found=await get("search",{query:meaning});
      assert.equal(found.total,1);
      const regionId=found.cards[0].id;
      assert.equal(found.cards[0].parentId,"reg_sampling");
      const parent=await get("context",{regionId:"reg_sampling"});
      assert.ok(parent.children.some(child=>child.id===regionId));
      assert.equal(parent.sources.length,2);
      const {card,sources}=await get("context",{regionId});
      assert.equal(card.area.page,4);
      assert.equal(card.area.digest,pdf.digest);
      assert.equal(card.startQuote,"T");
      const [term]=sources;
      assert.equal(term.id,linkId);
      assert.equal(term.note,meaning);
      assert.equal(term.selection,"num_timesteps");
      assert.deepEqual([term.status,term.start,term.startColumn,term.endColumn],["exact",194,28,41]);
      assert.equal(term.excerpt.slice(27,40),term.selection);
      const position={file,line:194,column:28};
      const here=await get("lookup_line",position);
      assert.equal(here.hits[0].id,linkId);
      assert.ok(here.hits.some(h=>h.id==="lnk_loop"));
      const beyond=await get("lookup_line",{...position,column:41});
      assert.ok(!beyond.hits.some(h=>h.id===linkId));
      assert.ok(beyond.hits.some(h=>h.id==="lnk_loop"));
      const notes=await get("notes",{linkId});
      assert.equal(notes.total,1);
      assert.equal(notes.items[0].text,meaning);
      assert.equal(notes.items[0].kind,"link");
      assert.equal((await get("notes",{linkId,excludeRoots:["code/diffusion_tf"]})).total,0);
      assert.doesNotMatch(JSON.stringify(notes),/heron\.notes|margin|excerpt|margins/);
      const draft=after=>call("prepare_draft",{purpose:"验证参数范围",evidence:"T",changes:[
        {linkId,before:term.excerpt,after}]});
      assert.ok((await draft(term.excerpt.replace(term.selection,"max_steps"))).structuredContent);
      assert.ok((await draft(term.excerpt.replace("i_0","ignored"))).isError);
      assert.deepEqual(readFileSync(registry),saved);
      return async ()=>{
        const current=readFileSync(registry);
        assert.equal((await get("notes",{linkId})).total,0);
        assert.equal((await get("search",{query:meaning})).total,0);
        assert.equal((await get("lookup_line",position)).hits[0].id,linkId);
        assert.deepEqual(readFileSync(registry),current);
        seenUndo=true;
      };
    });
    assert.ok(seenUndo);
    console.log("MCP same-session DDPM save/undo, page digest, T to L194:28–41, parent, note filters and draft scope passed");
  } finally {
    await client.close();
  }
}
