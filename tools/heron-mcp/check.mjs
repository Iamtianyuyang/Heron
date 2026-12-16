#!/usr/bin/env node
// Exercise the same stdio transport used by a coding agent. Never print the
// project name, filenames, retrieved material or raw child diagnostics.
import path from "node:path";
import { fileURLToPath } from "node:url";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";

async function check() {
  if (process.argv.length!==4 || process.argv[2]!=="--project" || !path.isAbsolute(process.argv[3])) {
    console.error("Usage: node check.mjs --project <absolute Heron project directory with project.yaml>");
    process.exitCode=1;
    return;
  }
  const client=new Client({name:"heron-check",version:"1"});
  const transport=new StdioClientTransport({
    command:process.execPath, stderr:"pipe",
    args:[fileURLToPath(new URL("./server.mjs",import.meta.url)), "--project", process.argv[3]],
    ...(process.env.HERON_MCP_SIGNING_KEY ? {env:{HERON_MCP_SIGNING_KEY:process.env.HERON_MCP_SIGNING_KEY}} : {}),
  });
  let diagnostics="";
  transport.stderr.on("data",data=>{ diagnostics=(diagnostics+data).slice(-4096); });
  let problem="Cannot connect to Heron MCP. Check your Node runtime and the installed MCP dependencies.";
  async function read(name,args={}) {
    const response=await client.callTool({name:"heron_"+name,arguments:args});
    if (response.isError || !response.structuredContent) throw new Error();
    return response.structuredContent;
  }
  try {
    await client.connect(transport);
    const {tools}=await client.listTools();
    problem="Project opened, but the registry could not be read. Check theory/links.yaml (schema 3 or 4).";
    const project=await read("project");
    problem="Project opened, but the saved regions or notes could not be read.";
    const {cards}=await read("search");
    const notes=await read("notes");
    const card=cards.find(c=>c.targets);
    const {sources}=card ? await read("context",{regionId:card.id}) : {sources:[]};
    const linked=sources.filter(s=>s.status==="exact" || s.status==="moved");
    const first=linked[0];
    if (first) {
      problem="The first resolved source failed reverse lookup. Reopen the project and review its links.";
      // The registry may have many other links for this file. Examine one
      // bounded reverse page, without treating a next page as a missing link.
      const result=await read("lookup_line",{file:first.path,line:first.start,column:first.startColumn});
      if (result.nextOffset===null && !result.hits.some(h=>h.id===first.id)) throw new Error();
    }
    console.log(JSON.stringify({ok:true,tools:tools.length,documents:project.documents.length,
      regions:project.regionCount,links:project.linkCount,notes:notes.total,sampled:sources.length,resolved:linked.length}));
  } catch {
    if (diagnostics.includes("Missing project.yaml")) problem="Missing project.yaml. Choose the root of a saved Heron project.";
    else if (diagnostics.includes("Cannot read project.yaml")) problem="Cannot read project.yaml. Check its format and permissions.";
    else if (diagnostics.includes("Cannot open the project directory")) problem="Cannot open the project directory. Check its location and permissions.";
    else if (diagnostics.includes("signing key")) problem="Cannot start Heron MCP. Check the runtime and signing key settings.";
    console.error(problem);
    process.exitCode=1;
  } finally {
    await client.close();
  }
}
await check();
