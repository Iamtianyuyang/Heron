const fs = require("fs");
const configPath = process.env.HERON_CBM_FAKE_CONFIG;
const logPath = process.env.HERON_CBM_FAKE_LOG;
const config = configPath ? JSON.parse(fs.readFileSync(configPath, "utf8")) : {};
const graphDelayMs = Number(config.search_graph_delay_ms || 0);
const initDelayMs = Number(config.initialize_delay_ms || 0);
let generation = 0;
let indexing = null;
const stale = new Set(config.stale_paths || []);
const log = (entry) => {
  if (logPath) fs.appendFileSync(logPath, JSON.stringify(entry) + "\n");
};
log({ event: "start", cache: process.env.CBM_CACHE_DIR || null, runtime: process.env.CBM_RUNTIME_DIR || null });
const send = (message) => process.stdout.write(JSON.stringify(message) + "\n");
const payload = (value) => ({ content: [{ type: "text", text: typeof value === "string" ? value : JSON.stringify(value) }], isError: false });
const error = (message) => ({ content: [{ type: "text", text: JSON.stringify({ error: message }) }], isError: true });
const rowsWithCols = (cols, rows) => ({ cols, rows });
function listProjects() {
  const projects = [];
  const root = config.reported_root || process.cwd();
  if (config.existing_project) projects.push({ name: config.existing_project, root_path: root });
  if (generation > 0) projects.push({ name: config.indexed_name || "heron-test", root_path: process.cwd() });
  return { projects, total: projects.length, offset: 0, limit: 500, returned: projects.length, has_more: false };
}
function outline(file) {
  const outlines = config.outlines || {};
  return outlines[file] || { cols: ["name", "label", "lines", "qn"], rows: [], total: 0, offset: 0, limit: 100, returned: 0, has_more: false };
}
function handleCall(name, args) {
  log({ event: "tool", name, args });
  if (name === "list_projects") return payload(listProjects());
  if (name === "index_repository") {
    if (config.index_failure) return payload({ project: args.name, state: "failed", error: config.index_failure });
    if (args.status) {
      if (indexing === "queued") indexing = "running";
      else if (indexing === "running") indexing = "succeeded";
      return payload({ project: args.name, state: indexing || "succeeded" });
    }
    generation += 1;
    indexing = "queued";
    return payload({ project: args.name, state: "queued", async: true });
  }
  if (name === "check_index_coverage") {
    const paths = (args.paths || []).map((file) => {
      if ((config.excluded_paths || []).includes(file)) return { requested_path: file, status: "excluded", freshness: "not_tracked" };
      if ((config.missing_paths || []).includes(file)) return { requested_path: file, status: "no_recorded_issue", freshness: "missing" };
      if (stale.has(file)) { stale.delete(file); return { requested_path: file, status: "no_recorded_issue", freshness: "metadata_changed" }; }
      if ((config.new_paths || []).includes(file)) return { requested_path: file, status: "no_recorded_issue", freshness: "not_tracked" };
      return { requested_path: file, status: "no_recorded_issue", freshness: "metadata_match" };
    });
    return payload({ project: args.project, paths, path_total: paths.length });
  }
  if (name === "get_file_outline") {
    if ((args.limit || 100) > 200) return error("limit must be between 1 and 200");
    if (config.outline_error && args.file_path === config.outline_error) return error("outline failed");
    if (config.reject_once && configPath && !fs.existsSync(configPath + ".rejected")) {
      fs.writeFileSync(configPath + ".rejected", "1");
      return error("project not found or not indexed");
    }
    if (config.reject_project) return error("project not found or not indexed");
    const result = outline(args.file_path);
    const limit = args.limit || 100;
    const offset = args.offset || 0;
    const slice = result.rows.slice(offset, offset + limit);
    return payload({ ...result, offset, limit, rows: slice, returned: slice.length, has_more: offset + slice.length < result.rows.length, next_offset: offset + slice.length < result.rows.length ? offset + slice.length : null });
  }
  if (name === "search_graph") {
    if (config.fail_graph) return error("search graph failed");
    return payload(config.graph || { cols: ["qn", "label", "file", "lines", "rank"], rows: [] });
  }
  if (name === "search_code") {
    if (config.fail_code) return error("search code failed");
    return payload((config.code || {})[args.pattern] || { cols: ["qn", "label", "file", "lines", "matches"], rows: [] });
  }
  return error("unknown tool " + name);
}
let buffer = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (chunk) => {
  buffer += chunk;
  let index;
  while ((index = buffer.indexOf("\n")) >= 0) {
    const line = buffer.slice(0, index).trim();
    buffer = buffer.slice(index + 1);
    if (!line) continue;
    const message = JSON.parse(line);
    if (message.method === "initialize") {
      log({ event: "initialize" });
      const respond = () => send({ jsonrpc: "2.0", id: message.id, result: { protocolVersion: "2024-11-05", serverInfo: { name: "codebase-memory-mcp", version: "0.0-test" }, capabilities: { tools: {} } } });
      if (initDelayMs > 0) setTimeout(respond, initDelayMs);
      else respond();
    } else if (message.method === "notifications/initialized") {
      // nothing
    } else if (message.method === "tools/call") {
      if (config.bad_json_once && configPath && message.params.name === "get_file_outline" &&
          !fs.existsSync(configPath + ".bad")) {
        fs.writeFileSync(configPath + ".bad", "1");
        process.stdout.write("{broken\n");
        return;
      }
      const result = handleCall(message.params.name, message.params.arguments || {});
      const respond = () => send({ jsonrpc: "2.0", id: message.id, result });
      if (message.params.name === "search_graph" && graphDelayMs > 0) setTimeout(respond, graphDelayMs);
      else respond();
    } else if (message.id !== undefined) {
      send({ jsonrpc: "2.0", id: message.id, error: { code: -32601, message: "unknown method" } });
    }
  }
});
process.stdin.on("end", () => {
  log({ event: "exit" });
  process.exit(0);
});

