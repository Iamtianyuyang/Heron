import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";
import { createSSRApp, h } from "vue";
import { renderToString } from "vue/server-renderer";

const frontendRoot = fileURLToPath(new URL("..", import.meta.url));
const diffStub = "virtual:agent-diff-stub";

const diffStubPlugin = {
  name: "agent-diff-stub",
  enforce: "pre",
  resolveId(source) {
    return source.endsWith("DiffViewer.vue") ? diffStub : null;
  },
  load(id) {
    if (id !== diffStub) {
      return null;
    }
    return `
      import { defineComponent, h } from "vue";
      export default defineComponent({
        props: { path: String, original: String, modified: String },
        setup(props) {
          return () => h("div", { class: "diff-stub" }, props.path);
        },
      });
    `;
  },
};

let server;
let transcript;
let useAgentSession;
let AGENT_RUNTIMES;
let AgentMessage;
let AgentTool;
let AgentConfirmation;
let AgentContextBar;
let AgentPromptInput;

before(async () => {
  server = await createServer({
    root: frontendRoot,
    // SSR tests never serve a browser. Avoid concurrent client dependency
    // scans that can outlive the short-lived test workers on Windows.
    optimizeDeps: { noDiscovery: true, include: [] },
    configFile: fileURLToPath(new URL("../vite.config.ts", import.meta.url)),
    logLevel: "silent",
    plugins: [diffStubPlugin],
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
  });
  transcript = await server.ssrLoadModule("/src/composables/agentTranscript.ts");
  const agentSession = await server.ssrLoadModule(
    "/src/composables/useAgentSession.ts",
  );
  useAgentSession = agentSession.useAgentSession;
  AGENT_RUNTIMES = agentSession.AGENT_RUNTIMES;
  AgentMessage = (
    await server.ssrLoadModule("/src/components/agent/AgentMessage.vue")
  ).default;
  AgentTool = (
    await server.ssrLoadModule("/src/components/agent/AgentTool.vue")
  ).default;
  AgentConfirmation = (
    await server.ssrLoadModule("/src/components/agent/AgentConfirmation.vue")
  ).default;
  AgentContextBar = (
    await server.ssrLoadModule("/src/components/agent/AgentContextBar.vue")
  ).default;
  AgentPromptInput = (
    await server.ssrLoadModule("/src/components/agent/AgentPromptInput.vue")
  ).default;
});

after(async () => {
  await server?.close();
});

async function render(component, props = {}) {
  const app = createSSRApp({
    render: () => h(component, props),
  });
  return renderToString(app);
}

test("partition messages show a compact result with closed raw details", async () => {
  const prompt = await render(AgentMessage, {
    role: "user", text: "SECRET PROMPT", blocks: [],
    task: { kind: "partition", status: "pending" },
  });
  assert.match(prompt, /AI 分区/);
  assert.match(prompt, /<details(?![^>]*\bopen\b)/);
  assert.match(prompt, /SECRET PROMPT/);

  const result = await render(AgentMessage, {
    role: "agent", text: '{"regions":[]}', blocks: [{ type: "text", text: '{"regions":[]}' }],
    task: { kind: "partition", status: "success", count: 9 },
  });
  assert.match(result, /9 个分区草稿/);
  assert.match(result, /<details(?![^>]*\bopen\b)/);
  assert.match(result, /regions/);
  assert.doesNotMatch(result, /agent-markdown/);

  const failure = await render(AgentMessage, {
    role: "agent", text: "unparseable reply", blocks: [{ type: "text", text: "unparseable reply" }],
    task: { kind: "partition", status: "failed" },
  });
  assert.match(failure, /无法解析/);
  assert.match(failure, /unparseable reply/);
  assert.match(failure, /<details(?![^>]*\bopen\b)/);
});

test("partition metadata survives transcript restoration", () => {
  const [message] = transcript.restoreMessages([{ id: 1, role: "agent", text: "raw", blocks: [],
    task: { kind: "partition", status: "success", count: 2 } }]);
  assert.deepEqual(message.task, { kind: "partition", status: "success", count: 2 });
  const [broken] = transcript.restoreMessages([{ id: 1, role: "agent", text: "raw", blocks: [],
    task: { kind: "partition", status: "success" } }]);
  assert.deepEqual(broken.task, { kind: "partition", status: "failed" });
});

const permission = {
  id: "7",
  title: "Edit numerics.py",
  options: [
    { optionId: "allow_once", name: "Allow once", kind: "allow_once" },
    { optionId: "reject_once", name: "Reject", kind: "reject_once" },
  ],
};

test("transcript keeps text, tool, approval, and change events in order", () => {
  const turn = transcript.emptyTurn();
  transcript.appendText(turn, "检查文件。");
  transcript.appendNotice(turn, "agent 请求执行工具调用");
  transcript.applyPermission(turn, permission);
  transcript.resolvePermission(turn, permission, "allow_once");
  transcript.appendNotice(turn, "已授权权限请求：Edit numerics.py");
  transcript.applyChange(turn, {
    path: "src/numerics.py",
    oldText: "a = 1\n",
    newText: "a = 2\n",
  });
  transcript.finishTurn(turn, {
    text: "检查文件。",
    stopReason: "end_turn",
    notices: [
      "agent 请求执行工具调用",
      "已授权权限请求：Edit numerics.py",
      "agent 请求执行工具调用（shell）",
    ],
    changes: [
      {
        path: "src/numerics.py",
        oldText: "a = 1\n",
        newText: "a = 2\n",
      },
    ],
  });

  assert.equal(turn.text, "检查文件。");
  assert.equal(turn.blocks.length, 3);
  const [text, edit, shell] = turn.blocks;
  assert.equal(text.type, "text");
  assert.equal(edit.type, "tool");
  assert.equal(edit.name, "Edit numerics.py");
  assert.equal(edit.status, "changed");
  assert.equal(edit.changes.length, 1);
  assert.ok(edit.notes.includes("已授权权限请求：Edit numerics.py"));
  assert.ok(edit.notes.includes("适配器返回文件修改：src/numerics.py"));
  assert.equal(shell.type, "tool");
  assert.equal(shell.name, "shell");
  assert.equal(turn.changes.length, 1);
  assert.equal(new Set(turn.notices).size, turn.notices.length);
});

test("coalesces consecutive identical tool notices", () => {
  const turn = transcript.emptyTurn();
  transcript.appendNotice(turn, "agent 请求执行工具调用");
  transcript.appendNotice(turn, "agent 请求执行工具调用");
  transcript.appendNotice(turn, "agent 请求执行工具调用");
  transcript.appendNotice(turn, "agent 请求执行工具调用（Bash）");

  assert.equal(turn.blocks.length, 2);
  assert.equal(turn.blocks[0].events, 3);
  assert.equal(turn.blocks[0].notes.length, 1);
  assert.equal(turn.blocks[1].name, "Bash");
  assert.equal(turn.blocks[1].events, 1);
});

test("transcript records a denied permission without inventing success", () => {
  const turn = transcript.emptyTurn();
  transcript.appendNotice(turn, "agent 请求执行工具调用");
  transcript.applyPermission(turn, permission);
  transcript.appendNotice(turn, "已授权权限请求：Edit numerics.py");
  transcript.resolvePermission(turn, permission, "reject_once");
  transcript.appendNotice(turn, "已授权权限请求：Edit numerics.py");

  const tool = turn.blocks.find((block) => block.type === "tool");
  assert.equal(tool.status, "denied");
  assert.equal(tool.decision, "rejected");
  assert.equal(tool.changes.length, 0);
  assert.ok(!tool.notes.some((note) => note.includes("已授权")));
});

test("an allowed decision keeps the backend grant and rejects a denial", () => {
  const turn = transcript.emptyTurn();
  transcript.appendNotice(turn, "agent 请求执行工具调用");
  transcript.applyPermission(turn, permission);
  transcript.resolvePermission(turn, permission, "allow_once");
  transcript.appendNotice(turn, "已授权权限请求：Edit numerics.py");
  transcript.appendNotice(turn, "已拒绝权限请求：Edit numerics.py");

  const tool = turn.blocks.find((block) => block.type === "tool");
  assert.equal(tool.status, "approved");
  assert.equal(tool.decision, "allowed");
  assert.ok(tool.notes.some((note) => note.includes("已授权")));
  assert.ok(!tool.notes.some((note) => note.includes("已拒绝")));
});

test("finishTurn reconciles streamed and unstreamed text", () => {
  const streamed = transcript.emptyTurn();
  transcript.appendText(streamed, "hello");
  transcript.finishTurn(streamed, {
    text: "hello world",
    stopReason: "end_turn",
    notices: [],
    changes: [],
  });
  assert.equal(streamed.text, "hello world");
  assert.equal(
    streamed.blocks.filter((block) => block.type === "text").length,
    1,
  );

  const empty = transcript.emptyTurn();
  transcript.finishTurn(empty, {
    text: "final answer",
    stopReason: "end_turn",
    notices: [],
    changes: [],
  });
  assert.equal(empty.text, "final answer");
  assert.equal(empty.blocks[0].type, "text");
});

test("restoreMessages migrates stored text, notices, and changes", () => {
  const messages = transcript.restoreMessages([
    { id: 1, role: "user", text: "inspect" },
    {
      id: 2,
      role: "agent",
      text: "done",
      notices: [
        "agent 请求执行工具调用（shell）",
        "已授权权限请求：shell",
      ],
      changes: [{ path: "a.py", oldText: "1", newText: "2" }],
    },
    { id: "bad", role: "agent", text: "dropped" },
    null,
  ]);

  assert.equal(messages.length, 2);
  assert.equal(messages[0].role, "user");
  const tool = messages[1].blocks.find((block) => block.type === "tool");
  assert.equal(tool.status, "changed");
  assert.equal(tool.name, "shell");
  assert.equal(tool.changes[0].path, "a.py");
});

test("restoreMessages round-trips the block model", () => {
  const turn = transcript.emptyTurn();
  transcript.appendText(turn, "answer");
  transcript.appendNotice(turn, "agent 请求执行工具调用（read）");
  const stored = JSON.parse(
    JSON.stringify([transcript.messageFromTurn(3, turn)]),
  );
  const restored = transcript.restoreMessages(stored);
  assert.equal(restored.length, 1);
  assert.equal(restored[0].text, "answer");
  assert.equal(restored[0].blocks[1].type, "tool");
  assert.equal(restored[0].blocks[1].name, "read");
});

test("parses permission and diff events defensively", () => {
  const rawPermission = {
    id: "7",
    title: "Edit numerics.py",
    options: [
      { id: "allow_once", name: "Allow once", kind: "allow_once" },
      { id: "reject_once", name: "Reject", kind: "reject_once" },
    ],
  };
  assert.deepEqual(
    transcript.parsePermission(JSON.stringify(rawPermission)),
    permission,
  );
  assert.equal(transcript.parsePermission("not json"), null);
  assert.equal(transcript.parsePermission(JSON.stringify({ title: "x" })), null);

  assert.deepEqual(
    transcript.parseChange(
      JSON.stringify({ path: "a.py", old_text: "1", new_text: "2" }),
    ),
    { path: "a.py", oldText: "1", newText: "2" },
  );
  assert.deepEqual(
    transcript.parseChange(
      JSON.stringify({ path: "a.py", oldText: "1", newText: "2" }),
    ),
    { path: "a.py", oldText: "1", newText: "2" },
  );
  assert.equal(transcript.parseChange("{}"), null);
});

test("buildAgentPrompt sends paths and ranges without selected code", () => {
  const prompt = transcript.buildAgentPrompt(
    {
      projectName: "Demo",
      projectRoot: "C:\\projects\\demo",
      filePath: "code/model.py",
      startLine: 3,
      endLine: 4,
      selectionText: "x".repeat(6001),
      theoryPath: "theory/model.md",
    },
    "解释这段代码",
  );

  assert.match(prompt, /项目目录：C:\\projects\\demo/);
  assert.match(prompt, /当前文件：code\/model\.py/);
  assert.match(prompt, /选区范围：L3–L4/);
  assert.match(prompt, /上下文只提供路径与范围/);
  assert.match(prompt, /theory\/model\.md（当前只是打开文档，未建立形式关联）/);
  assert.match(prompt, /问题：解释这段代码/);
  assert.doesNotMatch(prompt, /当前项目：Demo/);
  assert.doesNotMatch(prompt, /选中代码/);
  assert.doesNotMatch(prompt, /xxxx/);
  assert.ok(prompt.length < 1000);
});

test("agent message renders markdown, notices, and a streaming caret", async () => {
  const html = await render(AgentMessage, {
    role: "agent",
    text: "```python\nprint(1)\n```",
    blocks: [
      { type: "text", text: "说明\n第二行" },
      { type: "notice", text: "工具解析失败", error: true },
    ],
    streaming: true,
  });

  assert.match(html, /agent-markdown markdown/);
  assert.match(html, /说明<br/);
  assert.match(html, /工具解析失败/);
  assert.match(html, /class="[^"]*is-error agent-notice/);
  assert.match(html, /Agent 正在回复/);
  assert.match(html, /stream-caret/);
});

test("user message stays plain text", async () => {
  const html = await render(AgentMessage, {
    role: "user",
    text: "<b>不要执行</b>",
    blocks: [],
  });
  assert.match(html, /&lt;b&gt;不要执行&lt;\/b&gt;/);
  assert.doesNotMatch(html, /<b>不要执行<\/b>/);
});

test("tool card shows real events and labels missing parameters", async () => {
  const html = await render(AgentTool, {
    block: {
      type: "tool",
      name: "Edit numerics.py",
      status: "changed",
      decision: null,
      events: 3,
      notes: [
        "agent 请求执行工具调用",
        "已授权权限请求：Edit numerics.py",
        "适配器返回文件修改：src/numerics.py",
      ],
      input: null,
      output: null,
      error: null,
      changes: [
        { path: "src/numerics.py", oldText: "a = 1\n", newText: "a = 2\n" },
      ],
    },
  });

  assert.match(html, /Edit numerics\.py/);
  assert.match(html, /提议修改/);
  assert.match(html, /3 次事件/);
  assert.match(html, /已授权权限请求/);
  assert.match(html, /适配器未提供工具参数与输出/);
  assert.match(html, /src\/numerics\.py/);
  assert.match(html, /提议修改 · 未应用/);
  assert.match(html, /diff-stub/);
});

test("tool card labels a denied permission", async () => {
  const html = await render(AgentTool, {
    block: {
      type: "tool",
      name: "Edit numerics.py",
      status: "denied",
      decision: "rejected",
      events: 1,
      notes: ["已拒绝权限请求：Edit numerics.py"],
      input: null,
      output: null,
      error: null,
      changes: [],
    },
  });
  assert.match(html, /已拒绝/);
  assert.doesNotMatch(html, /提议修改/);
});

test("confirmation renders adapter options and a safe timeout note", async () => {
  const html = await render(AgentConfirmation, {
    request: permission,
    busy: false,
  });
  assert.match(html, /需要授权/);
  assert.match(html, /Edit numerics\.py/);
  assert.match(html, /Allow once/);
  assert.match(html, /allow_once/);
  assert.match(html, /Reject/);
  assert.match(html, /reject_once/);
  assert.match(html, /120 秒/);
});

test("context bar exposes full paths and the theory caveat", async () => {
  const html = await render(AgentContextBar, {
    context: {
      projectName: "Demo",
      projectRoot: "C:\\projects\\demo",
      filePath: "code/model.py",
      fileLabel: "model.py",
      startLine: 3,
      endLine: 4,
      selectionText: "selected",
      selectionChars: 8,
      theoryPath: "theory/model.md",
    },
  });
  assert.match(html, /Demo/);
  assert.match(html, /model\.py/);
  assert.match(html, /L3–4/);
  assert.doesNotMatch(html, /字符/);
  assert.match(html, /理论文档/);
  assert.match(html, /C:\\projects\\demo/);
  assert.match(html, /theory\/model\.md/);
});

test("prompt input exposes disabled and running states", async () => {
  const disabled = await render(AgentPromptInput, {
    modelValue: "",
    disabled: true,
    running: false,
    placeholder: "先配置本地 Agent",
    runtimeLabel: "OpenCode",
    modelLabel: "",
    configured: false,
  });
  assert.match(disabled, /先配置本地 Agent/);
  assert.match(disabled, /配置本地 Agent/);
  assert.match(disabled, /class="send-button"[^>]*disabled/);

  const running = await render(AgentPromptInput, {
    modelValue: "hello",
    disabled: false,
    running: true,
    placeholder: "询问当前代码、算法或实验…",
    runtimeLabel: "OpenCode",
    modelLabel: "opencode/deepseek-v4.1-flash",
    configured: true,
  });
  assert.match(running, /opencode\/deepseek-v4\.1-flash/);
  assert.match(running, /OpenCode/);
  assert.match(running, /停止/);
  assert.doesNotMatch(running, /class="send-button"/);
});

test("a cancelled turn is not presented as a successful connection", async () => {
  const storage = new Map();
  const previousWindow = globalThis.window;
  globalThis.window = {
    localStorage: {
      getItem: (key) => storage.get(key) ?? null,
      setItem: (key, value) => storage.set(key, String(value)),
      removeItem: (key) => storage.delete(key),
      clear: () => storage.clear(),
    },
  };
  try {
    const bridge = {
      getSettings: async () => ({
        python: "",
        agentProgram: "C:\agent.exe",
        agentRuntime: "acp",
        agentArgs: [],
        dataDir: "",
        pluginsRoot: "",
        version: "0.0.1",
      }),
      runProjectAgent: async (_prompt, onEvent) => {
        onEvent({ kind: "text", value: "partial" });
        return { text: "partial", stopReason: "Cancelled", notices: [], changes: [] };
      },
      listLocalAgents: async () => [],
      cancelAgent: async () => {},
      respondPermission: async () => {},
      updateSettings: async () => ({}),
      updateAgentRuntime: async () => ({}),
    };
    const workspace = {
      state: {
        project: { name: "Demo", root: "C:\projects\demo" },
        file: null,
        selectedPath: "code/model.py",
        codeSelection: null,
        theoryPath: null,
      },
    };
    const session = useAgentSession(bridge, workspace);
    await new Promise((resolve) => setTimeout(resolve, 20));
    session.state.prompt = "hello";
    await session.send();
    assert.equal(session.state.connected, false);
    const last = session.state.messages.at(-1);
    assert.ok(last.notices.includes("会话已停止。"));
    assert.ok(!last.notices.includes("Agent 结束了会话，但没有返回文本。"));
    session.state.prompt = "partition prompt";
    let parsed = false;
    await session.send({ partition: () => { parsed = true; return 1; } });
    assert.equal(parsed, false);
    assert.equal(session.state.messages.at(-1).text, "partial");
    assert.equal(session.state.messages.at(-1).task.status, "failed");
  } finally {
    globalThis.window = previousWindow;
  }
});

test("runtime choices cover every local ACP agent plus the generic adapter", () => {
  assert.deepEqual(
    AGENT_RUNTIMES.map((item) => item.id),
    [
      "acp",
      "codex",
      "codex-app-server",
      "claude",
      "opencode",
      "kimi",
      "gemini",
      "qwen",
      "copilot",
      "goose",
      "droid",
      "cline",
      "cursor",
      "pi",
    ],
  );
  assert.equal(
    AGENT_RUNTIMES.find((item) => item.id === "acp")?.label,
    "自定义 ACP",
  );
});

test("tool events carry real input, output, and status", async () => {
  const turn = transcript.emptyTurn();
  transcript.applyToolEvent(turn, {
    id: "call-1",
    name: "bash",
    status: "running",
    input: '{\n  "command": "echo hi"\n}',
    output: "",
    error: "",
  });
  transcript.applyToolEvent(turn, {
    id: "call-1",
    name: "bash",
    status: "done",
    input: '{\n  "command": "echo hi"\n}',
    output: "hi",
    error: "",
  });
  assert.equal(turn.blocks.length, 1);
  const block = turn.blocks[0];
  assert.equal(block.type, "tool");
  assert.equal(block.id, "call-1");
  assert.equal(block.status, "done");
  assert.equal(block.events, 2);
  assert.match(block.input ?? "", /echo hi/);
  assert.equal(block.output, "hi");
  assert.equal(block.error, null);

  const parsed = transcript.parseToolEvent(
    JSON.stringify({
      id: "call-1",
      name: "bash",
      status: "error",
      input: "{}",
      output: "",
      error: "exit 1",
    }),
  );
  assert.equal(parsed?.status, "error");
  assert.equal(transcript.parseToolEvent("not json"), null);

  const html = await render(AgentTool, { block });
  assert.match(html, /bash/);
  assert.match(html, /已完成/);
});

test("applied Pi changes follow their tool calls and survive transcript restore", async () => {
  const turn = transcript.emptyTurn();
  for (const id of ["edit-1", "edit-2"]) {
    transcript.applyToolEvent(turn, { id, name: "edit", status: "done", input: "{}", output: "OK", error: "" });
  }
  const changes = ["edit-1", "edit-2"].map((id, index) => transcript.parseChange(JSON.stringify({
    path: "code/example.txt",
    old_text: `${index}`,
    new_text: `${index + 1}`,
    applied: true,
    tool_call_id: id,
  })));
  transcript.applyChange(turn, changes[0]);
  transcript.finishTurn(turn, { text: "", notices: [], stopReason: "completed", changes });

  const [restored] = transcript.restoreMessages([transcript.messageFromTurn(1, turn)]);
  assert.deepEqual(restored.blocks.map((block) => block.changes[0].newText), ["1", "2"]);
  const html = await render(AgentTool, { block: restored.blocks[0] });
  assert.match(html, /已写入/);
  assert.match(html, /diff-stub/);
  assert.doesNotMatch(html, /应用修改/);
});

test("settings dialog offers every runtime, a scan action, and a connection test", async () => {
  const dialog = (
    await server.ssrLoadModule("/src/components/AgentSettingsDialog.vue")
  ).default;
  const sessionModule = await server.ssrLoadModule(
    "/src/composables/useAgentSession.ts",
  );
  const bridgeModule = await server.ssrLoadModule("/src/lib/bridge.ts");
  const state = {
    settingsOpen: true,
    settingsSection: "connection",
    settings: null,
    localAgents: [],
    agentModels: [],
    agentModelsLoading: false,
    agentModelsError: null,
    agentModelsFetched: false,
    runtimeCapabilities: [],
    runtimeSettings: null,
    agentCatalog: null,
    agentCatalogLoading: false,
    agentCatalogError: null,
    error: null,
    settingsSaving: false,
  };
  const agent = {
    state,
    refreshModels() {},
    refreshCatalog: async () => {},
    loadRuntimeSettings: async () => null,
    clearModels() {},
    async refreshAgents() {},
    async saveSettings() {},
    closeSettings() {},
  };
  const app = createSSRApp({ render: () => h(dialog) });
  app.provide(sessionModule.AgentSessionKey, agent);
  app.provide(bridgeModule.BridgeKey, {
    probeAgent: async () => ({ ok: true, text: "OK", error: null }),
  });
  const context = {};
  await renderToString(app, context);
  const html = context.teleports.body;

  for (const label of [
    "自定义 ACP",
    "Gemini CLI",
    "Qwen Code",
    "GitHub Copilot",
    "Goose",
    "Factory Droid",
    "Cline",
    "Cursor CLI",
  ]) {
    assert.match(html, new RegExp(label));
  }
  assert.match(html, /扫描本机/);
  assert.match(html, /测试连接/);
  assert.match(html, /没有找到已知命令/);
  assert.match(html, /自定义 ACP 需要自己填写适配器的 ACP 启动参数/);
  for (const label of ["连接", "模型", "思考强度", "高级参数"]) {
    assert.match(html, new RegExp(label));
  }
});

test("model refresh keeps only the latest runtime result", async () => {
  const storage = new Map();
  const previousWindow = globalThis.window;
  globalThis.window = {
    localStorage: {
      getItem: (key) => storage.get(key) ?? null,
      setItem: (key, value) => storage.set(key, String(value)),
      removeItem: (key) => storage.delete(key),
      clear: () => storage.clear(),
    },
  };
  try {
    const pending = new Map();
    const bridge = {
      getSettings: async () => ({
        python: "",
        agentProgram: "C:\agent.exe",
        agentRuntime: "acp",
        agentArgs: [],
        agentModel: null,
        dataDir: "",
        pluginsRoot: "",
        version: "0.0.1",
      }),
      listAgentModels: (runtime) =>
        new Promise((resolve) => pending.set(runtime, resolve)),
      listAgentCatalog: (runtime) =>
        new Promise((resolve) => pending.set(runtime, resolve)),
      listRuntimeCapabilities: async () => [],
      getAgentSettings: async (runtime) => ({
        runtime,
        program: null,
        args: [],
        model: null,
        reasoning: null,
        config: [],
      }),
      listLocalAgents: async () => [],
      runProjectAgent: async () => ({
        text: "",
        stopReason: null,
        notices: [],
        changes: [],
      }),
      cancelAgent: async () => {},
      respondPermission: async () => {},
      updateSettings: async () => ({}),
      updateAgentSettings: async (runtime) => ({
        runtime,
        program: null,
        args: [],
        model: null,
        reasoning: null,
        config: [],
      }),
      updateAgentRuntime: async () => ({}),
    };
    const workspace = {
      state: {
        project: { name: "Demo", root: "C:\projects\demo" },
        file: null,
        selectedPath: "",
        codeSelection: null,
        theoryPath: null,
      },
    };
    const session = useAgentSession(bridge, workspace);
    await new Promise((resolve) => setTimeout(resolve, 20));
    const first = session.refreshModels("kimi", "kimi.exe", []);
    const second = session.refreshModels("codex", "codex.cmd", []);
    pending.get("codex")({
      models: [{ id: "new", name: "New", current: false, defaultReasoning: null, reasoningLevels: [] }],
      configOptions: [],
      discoveryError: null,
    });
    await second;
    pending.get("kimi")({
      models: [{ id: "old", name: "Old", current: false, defaultReasoning: null, reasoningLevels: [] }],
      configOptions: [],
      discoveryError: null,
    });
    await first;
    assert.deepEqual(
      session.state.agentModels.map((model) => model.id),
      ["new"],
    );
    assert.equal(session.state.agentModelsFetched, true);
  } finally {
    globalThis.window = previousWindow;
  }
});

function capability(runtime, reasoning) {
  const support = { state: "discovered", detail: "" };
  return {
    runtime,
    name: runtime,
    flags: [],
    model: { state: "discovered", detail: "" },
    reasoning,
    tools: support,
    plugins: support,
    mcp: support,
  };
}

test("draft runtime reads stay out of the session cache and do not cancel each other", async () => {
  const previousWindow = globalThis.window;
  globalThis.window = { localStorage: { getItem: () => null, setItem: () => {} } };
  try {
    const pending = new Map();
    const bridge = {
      getAgentSettings: (runtime) => new Promise((resolve) => pending.set(runtime, resolve)),
      listLocalAgents: async () => [],
    };
    const workspace = {
      state: {
        project: { name: "Demo", root: "C:\projects\demo" },
        file: null,
        selectedPath: "",
        codeSelection: null,
        theoryPath: null,
      },
    };
    const session = useAgentSession(bridge, workspace);
    const first = session.loadRuntimeSettings("acp");
    const second = session.loadRuntimeSettings("opencode");
    const opencode = {
      runtime: "opencode", program: null, args: [], model: null, reasoning: null, config: [{ optionId: "reasoning_effort", value: "low" }],
    };
    const acp = {
      runtime: "acp", program: null, args: [], model: null, reasoning: null, config: [{ optionId: "thought_level", value: "high" }],
    };
    pending.get("opencode")(opencode);
    assert.deepEqual(await second, opencode);
    pending.get("acp")(acp);
    assert.deepEqual(await first, acp);
    // The settings dialog owns the latest-draft guard; the session cache only
    // follows the active runtime from startup or a save.
    assert.equal(session.state.runtimeSettings, null);
  } finally {
    globalThis.window = previousWindow;
  }
});

test("applying an agent change uses the session project and waits for the file reread", async () => {
  const previousWindow = globalThis.window;
  globalThis.window = { localStorage: { getItem: () => null, setItem: () => {} } };
  const root = String.raw`C:\projects\demo`;
  try {
    const calls = [];
    const bridge = {
      getSettings: async () => ({ python: "", agentProgram: "agent.exe", agentRuntime: "acp", agentArgs: [], agentModel: null, dataDir: "", pluginsRoot: "", version: "0.0.63" }),
      listRuntimeCapabilities: async () => [],
      listLocalAgents: async () => [],
      applyAgentChange: async (projectRoot, path) => { calls.push(["apply", projectRoot, path]); return { path, created: false }; },
    };
    const workspace = {
      state: {
        project: { name: "Demo", root },
        selectedPath: "code/demo.py",
        file: { path: "code/demo.py", content: "old" },
        codeSelection: null,
        theoryPath: null,
      },
      refresh: async () => { calls.push(["refresh"]); },
      reloadCode: async (path) => { calls.push(["reload", path]); },
      selectCode: () => {},
    };
    const session = useAgentSession(bridge, workspace);
    const change = { path: "code/demo.py", oldText: "old", newText: "new" };
    await session.applyAgentFileChange(change);
    assert.deepEqual(calls, [["apply", root, "code/demo.py"], ["refresh"], ["reload", "code/demo.py"]]);
    assert.equal(change.applied, true);
    workspace.state.project = { name: "Other", root: String.raw`C:\projects\other` };
    const stale = { path: "code/demo.py", oldText: "new", newText: "stale" };
    await assert.rejects(() => session.applyAgentFileChange(stale), /项目已切换/);
    assert.equal(calls.length, 3);
  } finally {
    globalThis.window = previousWindow;
  }
});

test("a write followed by a project switch is marked applied with a refresh warning", async () => {
  const previousWindow = globalThis.window;
  globalThis.window = { localStorage: { getItem: () => null, setItem: () => {} } };
  try {
    const root = String.raw`C:\projects\demo`;
    const change = { path: "code/demo.py", oldText: "old", newText: "new", applied: false };
    const workspace = {
      state: { project: { name: "Demo", root }, selectedPath: "code/demo.py", file: { path: "code/demo.py", content: "old" }, codeSelection: null, theoryPath: null },
      refresh: async () => { workspace.state.project = { name: "Other", root: String.raw`C:\projects\other` }; },
      reloadCode: async () => {},
      selectCode: () => {},
    };
    const session = useAgentSession({
      getSettings: async () => ({ python: "", agentProgram: "agent.exe", agentRuntime: "acp", agentArgs: [], agentModel: null, dataDir: "", pluginsRoot: "", version: "0.0.63" }),
      listRuntimeCapabilities: async () => [],
      listLocalAgents: async () => [],
      applyAgentChange: async () => ({ path: change.path, created: false }),
    }, workspace);
    await assert.rejects(() => session.applyAgentFileChange(change), /已写入原项目/);
    assert.equal(change.applied, true);
  } finally {
    globalThis.window = previousWindow;
  }
});

test("a created agent file is selected and reread without reloading another open tab", async () => {
  const previousWindow = globalThis.window;
  globalThis.window = { localStorage: { getItem: () => null, setItem: () => {} } };
  try {
    const calls = [];
    const bridge = {
      getSettings: async () => ({ python: "", agentProgram: "agent.exe", agentRuntime: "acp", agentArgs: [], agentModel: null, dataDir: "", pluginsRoot: "", version: "0.0.63" }),
      listRuntimeCapabilities: async () => [],
      listLocalAgents: async () => [],
      applyAgentChange: async (_root, path) => ({ path, created: true }),
    };
    const workspace = {
      state: {
        project: { name: "Demo", root: String.raw`C:\projects\demo` },
        selectedPath: "code/other.py",
        file: { path: "code/other.py", content: "other" },
        codeSelection: null,
        theoryPath: null,
      },
      refresh: async () => { calls.push(["refresh"]); },
      reloadCode: async (path) => { calls.push(["reload", path]); },
      selectCode: (path) => { calls.push(["select", path]); },
    };
    const session = useAgentSession(bridge, workspace);
    await session.applyAgentFileChange({ path: "code/new.py", oldText: null, newText: "new" });
    assert.deepEqual(calls, [["refresh"], ["select", "code/new.py"], ["reload", "code/new.py"]]);
  } finally {
    globalThis.window = previousWindow;
  }
});

test("settings dialog renders options for the selected model and hides unsupported reasoning", async () => {
  const dialog = (
    await server.ssrLoadModule("/src/components/AgentSettingsDialog.vue")
  ).default;
  const sessionModule = await server.ssrLoadModule(
    "/src/composables/useAgentSession.ts",
  );
  const bridgeModule = await server.ssrLoadModule("/src/lib/bridge.ts");

  async function renderDialog(runtime, runtimeCapabilities, models, configOptions = []) {
    const state = {
      settingsOpen: true,
      settingsSection: "reasoning",
      settings: {
        python: "",
        agentProgram: "agent.exe",
        agentRuntime: runtime,
        agentArgs: [],
        agentModel: models[0]?.id ?? null,
        agentPermission: "ask",
        dataDir: "",
        pluginsRoot: "",
        version: "0.0.1",
      },
      localAgents: [],
      agentModels: models,
      agentModelsLoading: false,
      agentModelsError: null,
      agentModelsFetched: true,
      runtimeCapabilities,
      runtimeSettings: null,
      agentCatalog: { models, configOptions, discoveryError: null },
      agentCatalogLoading: false,
      agentCatalogError: null,
      error: null,
      settingsSaving: false,
    };
    const agent = {
      state,
      refreshModels() {},
      refreshCatalog: async () => {},
      loadRuntimeSettings: async () => null,
      clearModels() {},
      async refreshAgents() {},
      async saveSettings() {},
      closeSettings() {},
    };
    const app = createSSRApp({ render: () => h(dialog) });
    app.provide(sessionModule.AgentSessionKey, agent);
    app.provide(bridgeModule.BridgeKey, {
      probeAgent: async () => ({ ok: true, text: "OK", error: null }),
    });
    const context = {};
    await renderToString(app, context);
    return context.teleports.body;
  }

  const model = {
    id: "gpt-test",
    name: "GPT Test",
    current: true,
    defaultReasoning: "medium",
    reasoningLevels: [
      { id: "low", name: "Low" },
      { id: "high", name: "High" },
    ],
  };
  const codex = capability("codex", {
    state: "discovered",
    source: "model_catalog",
    modelDependent: true,
    optionId: "model_reasoning_effort",
    values: [],
    default: null,
    detail: "",
  });
  const html = await renderDialog("codex", [codex], [model]);
  assert.match(html, /data-reasoning-state="ready"/);
  assert.match(html, /value="low"/);
  assert.match(html, /value="high"/);
  assert.match(html, /当前模型：GPT Test/);

  const claude = capability("claude", {
    state: "unsupported",
    source: "none",
    modelDependent: false,
    optionId: null,
    values: [],
    default: null,
    detail: "Claude CLI 不支持思考强度设置。",
  });
  const hidden = await renderDialog("claude", [claude], []);
  assert.match(hidden, /data-reasoning-state="unsupported"/);
  assert.match(hidden, /已隐藏不可用的开关/);
  assert.doesNotMatch(hidden, /data-reasoning-state="ready"/);

  const pi = capability("pi", {
    state: "static",
    source: "static",
    modelDependent: false,
    optionId: "--thinking",
    values: ["low", "high", "max"].map((id) => ({ id, name: id })),
    default: null,
    detail: "",
  });
  const staticHtml = await renderDialog("pi", [pi], []);
  assert.match(staticHtml, /data-reasoning-state="ready"/);
  assert.match(staticHtml, /value="high"/);

  // Older ACP agents expose the option under a plain id with no category; the
  // dialog must still render it as the reasoning control, not as a raw option.
  const acp = capability("acp", {
    state: "discovered",
    source: "acp_session",
    modelDependent: true,
    optionId: null,
    values: [],
    default: null,
    detail: "",
  });
  const acpOption = {
    id: "reasoning",
    name: "Reasoning",
    description: null,
    category: null,
    kind: "select",
    current: "medium",
    values: [{ id: "medium", name: "Medium" }],
  };
  const acpHtml = await renderDialog("acp", [acp], [], [acpOption]);
  assert.match(acpHtml, /data-reasoning-state="ready"/);
  assert.match(acpHtml, /value="medium"/);
  assert.match(acpHtml, /ACP 配置项 reasoning/);
});

test("per-runtime saves never send unsupported reasoning and keep ACP config separate", async () => {
  const storage = new Map();
  const previousWindow = globalThis.window;
  globalThis.window = {
    localStorage: {
      getItem: (key) => storage.get(key) ?? null,
      setItem: (key, value) => storage.set(key, String(value)),
      removeItem: (key) => storage.delete(key),
      clear: () => storage.clear(),
    },
  };
  try {
    const calls = [];
    const bridge = {
      getSettings: async () => ({ agentRuntime: "claude" }),
      getAgentSettings: async (runtime) => ({
        runtime,
        program: null,
        args: [],
        model: null,
        reasoning: null,
        config: [],
      }),
      listAgentCatalog: async () => ({
        models: [],
        configOptions: [],
        discoveryError: null,
      }),
      listRuntimeCapabilities: async () => [],
      listLocalAgents: async () => [],
      updateAgentSettings: async (runtime, settings) => {
        calls.push({ runtime, settings });
        return { ...settings, runtime };
      },
      updateAgentRuntime: async () => ({ agentRuntime: "codex" }),
      runProjectAgent: async () => ({
        text: "",
        stopReason: null,
        notices: [],
        changes: [],
      }),
      cancelAgent: async () => {},
      respondPermission: async () => {},
    };
    const workspace = { state: { project: null } };
    const session = useAgentSession(bridge, workspace);
    await new Promise((resolve) => setTimeout(resolve, 20));
    session.state.runtimeCapabilities = [
      capability("codex", {
        state: "discovered",
        source: "model_catalog",
        modelDependent: true,
        optionId: "model_reasoning_effort",
        values: [],
        default: null,
        detail: "",
      }),
      capability("claude", {
        state: "unsupported",
        source: "none",
        modelDependent: false,
        optionId: null,
        values: [],
        default: null,
        detail: "",
      }),
    ];

    await session.saveSettings("agent.exe", [], "claude", "sonnet", "high", [
      { optionId: "thought_level", value: "high" },
    ]);
    assert.equal(calls.at(-1).settings.reasoning, null);
    assert.deepEqual(calls.at(-1).settings.config, []);

    await session.saveSettings("codex.exe", [], "codex", "gpt-test", "high", []);
    assert.equal(calls.at(-1).settings.reasoning, "high");
    assert.equal(calls.at(-1).settings.model, "gpt-test");

    const acp = capability("acp", {
      state: "discovered",
      source: "acp_session",
      modelDependent: true,
      optionId: null,
      values: [],
      default: null,
      detail: "",
    });
    session.state.runtimeCapabilities.push(acp);
    await session.saveSettings("agent.exe", [], "acp", "", "", [
      { optionId: "thought_level", value: "high" },
    ]);
    assert.equal(calls.at(-1).settings.reasoning, null);
    assert.deepEqual(calls.at(-1).settings.config, [
      { optionId: "thought_level", value: "high" },
    ]);

    session.state.runtimeCapabilities.push(
      capability("pi", {
        state: "static",
        source: "static",
        modelDependent: false,
        optionId: "--thinking",
        values: [{ id: "high", name: "high" }],
        default: null,
        detail: "",
      }),
    );
    await session.saveSettings("pi.exe", [], "pi", "", "high", []);
    assert.equal(calls.at(-1).settings.reasoning, "high");
    assert.deepEqual(calls.at(-1).settings.config, []);

    // Before capabilities load, keep the values and let the backend validate
    // instead of silently dropping a saved reasoning or ACP config.
    await session.saveSettings("agent.exe", [], "custom-acp", "", "high", [
      { optionId: "thought_level", value: "high" },
    ]);
    assert.equal(calls.at(-1).settings.reasoning, "high");
    assert.deepEqual(calls.at(-1).settings.config, [
      { optionId: "thought_level", value: "high" },
    ]);
  } finally {
    globalThis.window = previousWindow;
  }
});

test("catalog discovery failure is reported separately from unsupported capability", async () => {
  const storage = new Map();
  const previousWindow = globalThis.window;
  globalThis.window = {
    localStorage: {
      getItem: (key) => storage.get(key) ?? null,
      setItem: (key, value) => storage.set(key, String(value)),
      removeItem: (key) => storage.delete(key),
      clear: () => storage.clear(),
    },
  };
  try {
    const bridge = {
      getSettings: async () => ({}),
      getAgentSettings: async (runtime) => ({
        runtime,
        program: null,
        args: [],
        model: null,
        reasoning: null,
        config: [],
      }),
      listRuntimeCapabilities: async () => [],
      listAgentCatalog: async (runtime) => ({
        models: [],
        configOptions: [],
        discoveryError: runtime === "codex" ? "读取模型列表失败: exit 1" : null,
      }),
      listLocalAgents: async () => [],
      runProjectAgent: async () => ({
        text: "",
        stopReason: null,
        notices: [],
        changes: [],
      }),
      cancelAgent: async () => {},
      respondPermission: async () => {},
    };
    const session = useAgentSession(bridge, { state: { project: null } });
    await new Promise((resolve) => setTimeout(resolve, 20));

    await session.refreshCatalog("codex", "codex.cmd", [], null);
    assert.equal(session.state.agentModelsError, "读取模型列表失败: exit 1");
    assert.equal(session.state.agentModelsFetched, true);
    assert.equal(session.state.agentModelsLoading, false);

    await session.refreshCatalog("acp", "agent.exe", [], null);
    assert.equal(session.state.agentModelsError, null);
    assert.equal(session.state.agentModelsFetched, true);
    assert.deepEqual(session.state.agentModels, []);
  } finally {
    globalThis.window = previousWindow;
  }
});
