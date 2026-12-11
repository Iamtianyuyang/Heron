import { nextTick } from "vue";
import { afterEach, describe, expect, it, vi } from "vitest";
import { restoreMessages } from "../agentTranscript";
import type { AgentMessage } from "../agentTranscript";
import {
  AGENT_HISTORY_CHAR_BUDGET,
  useAgentSession,
} from "../useAgentSession";
import { ApplyRefreshError, WorkspaceRefreshError } from "../../lib/errors";
import type { AgentChange, Bridge } from "../../lib/types";
import type { WorkspaceApi } from "../useWorkspace";

const ROOT = "/work/demo";
const STORAGE_KEY = `heron.agent.history.v1:${ROOT}`;
const BACKUP_KEY = `heron.agent.history.backup.v1:${ROOT}`;

interface FakeStorage {
  map: Map<string, string>;
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem(key: string): void;
  clear(): void;
}

function fakeStorage(initial: Record<string, string> = {}): FakeStorage {
  const map = new Map(Object.entries(initial));
  return {
    map,
    getItem: (key) => map.get(key) ?? null,
    setItem: (key, value) => {
      map.set(key, value);
    },
    removeItem: (key) => {
      map.delete(key);
    },
    clear: () => map.clear(),
  };
}

function stubStorage(storage: FakeStorage) {
  vi.stubGlobal("window", { localStorage: storage });
}

function makeBridge(): Bridge {
  return {
    getSettings: async () => ({
      python: "",
      agentProgram: "agent.exe",
      agentRuntime: "",
      agentArgs: [],
      agentModel: null,
      dataDir: "",
      pluginsRoot: "",
      version: "test",
    }),
    listRuntimeCapabilities: async () => [],
    listLocalAgents: async () => [],
    runProjectAgent: async () => ({
      text: "reply",
      stopReason: "completed",
      notices: [],
      changes: [],
    }),
  } as unknown as Bridge;
}

function makeWorkspace(root = ROOT): WorkspaceApi {
  return {
    state: {
      project: { name: "Demo", root },
      file: null,
      selectedPath: null,
      codeSelection: null,
      theoryPath: null,
    },
  } as unknown as WorkspaceApi;
}

function message(id: number, text = `message ${id}`): AgentMessage {
  return {
    id,
    role: id % 2 === 1 ? "user" : "agent",
    text,
    blocks: [],
    notices: [],
    changes: [],
  };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { promise, resolve, reject };
}

afterEach(() => {
  vi.unstubAllGlobals();
});

it("keeps the draft runtime read independent of the startup settings read", async () => {
  const bridge = makeBridge();
  const startupSettings = await bridge.getSettings();
  const startup = deferred<typeof startupSettings>();
  const draft = deferred<Awaited<ReturnType<Bridge["getAgentSettings"]>>>();
  bridge.getSettings = () => startup.promise;
  bridge.getAgentSettings = vi.fn((runtime: string) => runtime === "opencode"
    ? draft.promise
    : Promise.resolve({ runtime, program: "saved.exe", args: [], model: null, reasoning: null, config: [] }));
  const agent = useAgentSession(bridge, makeWorkspace());
  const draftRead = agent.loadRuntimeSettings("opencode");
  startup.resolve({ ...startupSettings, agentRuntime: "codex" });
  await nextTick();
  const draftSettings = { runtime: "opencode", program: "draft.exe", args: [], model: null, reasoning: null, config: [] };
  draft.resolve(draftSettings);

  expect(await draftRead).toEqual(draftSettings);
  expect(agent.state.runtimeSettings?.runtime).toBe("codex");
});

it("reports a startup runtime settings read that fails", async () => {
  const bridge = makeBridge();
  const startup = { ...(await bridge.getSettings()), agentRuntime: "codex" };
  bridge.getSettings = async () => startup;
  bridge.getAgentSettings = vi.fn().mockRejectedValue(new Error("read failed"));
  const agent = useAgentSession(bridge, makeWorkspace());

  await vi.waitFor(() => expect(agent.state.error).toBe("无法读取当前运行时的已保存设置。"));
  expect(agent.state.runtimeSettings).toBeNull();
});

describe("agent history persistence", () => {
  it("reports a quota or security failure without throwing", async () => {
    const storage = fakeStorage();
    storage.setItem = () => {
      throw new DOMException("quota exceeded", "QuotaExceededError");
    };
    stubStorage(storage);
    const session = useAgentSession(makeBridge(), makeWorkspace());

    session.state.messages.push(message(1));
    await nextTick();

    expect(session.state.messages).toHaveLength(1);
    expect(session.state.historyWarning).toContain("保存失败");
    expect(session.state.historyWarning).toContain("quota exceeded");
    session.dismissHistoryWarning();
    expect(session.state.historyWarning).toBeNull();

    const blocked = fakeStorage();
    blocked.getItem = () => {
      throw new DOMException("denied", "SecurityError");
    };
    stubStorage(blocked);
    const unreadable = useAgentSession(makeBridge(), makeWorkspace());
    expect(unreadable.state.historyWarning).toContain("无法读取");
    expect(unreadable.state.messages).toEqual([]);
  });

  it("persists only the newest messages that fit the character budget", async () => {
    const storage = fakeStorage();
    stubStorage(storage);
    const session = useAgentSession(makeBridge(), makeWorkspace());
    const filler = "x".repeat(30_000);
    for (let id = 1; id <= 12; id += 1) {
      session.state.messages.push(message(id, `${id}:${filler}`));
    }
    await nextTick();
    session.dispose();

    const saved = storage.map.get(STORAGE_KEY);
    expect(saved).toBeTruthy();
    expect(saved!.length).toBeLessThanOrEqual(AGENT_HISTORY_CHAR_BUDGET);
    const restored = restoreMessages(JSON.parse(saved!));
    expect(restored.length).toBeGreaterThan(0);
    expect(restored.length).toBeLessThan(12);
    expect(restored[0].id).toBeGreaterThan(1);
    expect(restored.at(-1)?.id).toBe(12);
    // The in-memory conversation keeps every message.
    expect(session.state.messages).toHaveLength(12);
    expect(session.state.historyWarning).toContain("已只保留最近");

    // The same transcript serializes to the same bounded payload.
    session.dispose();
    expect(storage.map.get(STORAGE_KEY)).toBe(saved);

    const reopened = useAgentSession(makeBridge(), makeWorkspace());
    expect(reopened.state.messages.map((item) => item.id)).toEqual(
      restored.map((item) => item.id),
    );
  });

  it("keeps the last saved history when the newest message alone exceeds the budget", async () => {
    const saved = JSON.stringify([message(1)]);
    const storage = fakeStorage({ [STORAGE_KEY]: saved });
    stubStorage(storage);
    const session = useAgentSession(makeBridge(), makeWorkspace());
    const oversized = message(2, "y".repeat(AGENT_HISTORY_CHAR_BUDGET + 1));
    session.state.messages.push(oversized);
    await nextTick();

    expect(session.state.messages[1]).toEqual(oversized);
    expect(storage.map.get(STORAGE_KEY)).toBe(saved);
    expect(session.state.historyWarning).toContain("最新一条消息超过");
    expect(session.state.historyWarning).toContain("已保存的记录保持原样");

    session.state.messages.push(message(3));
    await nextTick();
    const later = storage.map.get(STORAGE_KEY)!;
    expect(later.length).toBeLessThanOrEqual(AGENT_HISTORY_CHAR_BUDGET);
    expect(restoreMessages(JSON.parse(later)).map((item) => item.id)).toEqual([3]);
    expect(session.state.historyWarning).toContain("已只保留最近");
  });

  it("stores a message that fits the character budget exactly", async () => {
    const storage = fakeStorage();
    stubStorage(storage);
    const session = useAgentSession(makeBridge(), makeWorkspace());
    const overhead = JSON.stringify([message(1, "")]).length;
    session.state.messages.push(message(1, "字".repeat(AGENT_HISTORY_CHAR_BUDGET - overhead)));
    await nextTick();

    expect(storage.map.get(STORAGE_KEY)?.length).toBe(AGENT_HISTORY_CHAR_BUDGET);
    expect(session.state.historyWarning).toBeNull();
  });

  it("keeps malformed history instead of replacing it with an empty array", async () => {
    const raw = '{"broken":';
    const storage = fakeStorage({ [STORAGE_KEY]: raw });
    stubStorage(storage);
    const session = useAgentSession(makeBridge(), makeWorkspace());

    expect(session.state.messages).toEqual([]);
    expect(session.state.historyWarning).toContain("不是有效的 JSON");
    expect(storage.map.get(STORAGE_KEY)).toBe(raw);
    expect(storage.map.get(BACKUP_KEY)).toBe(raw);

    session.state.messages.push(message(1));
    await nextTick();
    expect(() => JSON.parse(storage.map.get(STORAGE_KEY)!)).not.toThrow();
    expect(storage.map.get(BACKUP_KEY)).toBe(raw);

    const nonList = fakeStorage({ [STORAGE_KEY]: "null" });
    stubStorage(nonList);
    const second = useAgentSession(makeBridge(), makeWorkspace());
    expect(second.state.historyWarning).toContain("不是消息列表");
    expect(nonList.map.get(STORAGE_KEY)).toBe("null");
  });

  it("backs up malformed history without overwriting a project whose root ends in .unreadable", () => {
    const siblingRoot = `${ROOT}.unreadable`;
    const siblingKey = `heron.agent.history.v1:${siblingRoot}`;
    const siblingHistory = JSON.stringify([message(1, "sibling history")]);
    const raw = "malformed";
    const storage = fakeStorage({ [STORAGE_KEY]: raw, [siblingKey]: siblingHistory });
    stubStorage(storage);

    useAgentSession(makeBridge(), makeWorkspace()).dispose();

    expect(storage.map.get(siblingKey)).toBe(siblingHistory);
    expect(storage.map.get(BACKUP_KEY)).toBe(raw);
    expect(storage.map.get(STORAGE_KEY)).toBe(raw);
    const sibling = useAgentSession(makeBridge(), makeWorkspace(siblingRoot));
    expect(sibling.state.messages[0].text).toBe("sibling history");
  });

  it("preserves an existing backup when a different malformed value is found", async () => {
    const raw = "new malformed value";
    const previous = "earlier malformed value";
    const storage = fakeStorage({ [STORAGE_KEY]: raw, [BACKUP_KEY]: previous });
    stubStorage(storage);
    const session = useAgentSession(makeBridge(), makeWorkspace());
    session.state.messages.push(message(1));
    await nextTick();

    expect(storage.map.get(BACKUP_KEY)).toBe(previous);
    expect(storage.map.get(STORAGE_KEY)).toBe(raw);
    expect(session.canCopyHistoryRaw.value).toBe(true);
  });

  it("resumes saving after a successful copy when the backup write fails", async () => {
    const raw = "not json at all";
    const storage = fakeStorage({ [STORAGE_KEY]: raw });
    storage.setItem = (key, value) => {
      if (key !== STORAGE_KEY) {
        throw new DOMException("quota exceeded", "QuotaExceededError");
      }
      storage.map.set(key, value);
    };
    stubStorage(storage);
    const bridge = makeBridge();
    bridge.copyText = vi.fn(async () => {});
    const session = useAgentSession(bridge, makeWorkspace());

    expect(session.state.historyWarning).toContain("无法备份");
    session.state.messages.push(message(1));
    await nextTick();
    expect(storage.map.get(STORAGE_KEY)).toBe(raw);

    expect(await session.copyHistoryRaw()).toBe(true);
    expect(bridge.copyText).toHaveBeenCalledWith(raw);
    expect(storage.map.get(STORAGE_KEY)).toBe(raw);
    session.dismissHistoryWarning();
    expect(JSON.parse(storage.map.get(STORAGE_KEY)!)).toHaveLength(1);
  });

  it.each(["skipped", "failed"])("keeps history recovery available when copying is %s", async (copy) => {
    const raw = "not json at all";
    const storage = fakeStorage({ [STORAGE_KEY]: raw });
    storage.setItem = (key, value) => {
      if (key !== STORAGE_KEY) {
        throw new DOMException("quota exceeded", "QuotaExceededError");
      }
      storage.map.set(key, value);
    };
    stubStorage(storage);
    const bridge = makeBridge();
    const copyText = vi.fn<NonNullable<Bridge["copyText"]>>().mockResolvedValue(undefined);
    bridge.copyText = copyText;
    const session = useAgentSession(bridge, makeWorkspace());
    session.state.messages.push(message(1));
    await nextTick();
    if (copy === "failed") {
      copyText.mockRejectedValueOnce(new Error("clipboard unavailable"));
      expect(await session.copyHistoryRaw()).toBe(false);
    }
    session.dismissHistoryWarning();
    expect(session.state.historyWarning).toContain("无法备份");
    expect(session.canCopyHistoryRaw.value).toBe(true);
    expect(session.historyReplacementRequired.value).toBe(true);
    session.state.messages.push(message(2));
    await nextTick();
    expect(storage.map.get(STORAGE_KEY)).toBe(raw);

    expect(await session.copyHistoryRaw()).toBe(true);
    session.dismissHistoryWarning();
    expect(session.state.historyWarning).toBeNull();
    expect(session.historyReplacementRequired.value).toBe(false);
    expect(restoreMessages(JSON.parse(storage.map.get(STORAGE_KEY)!)).map(({ id }) => id)).toEqual([1, 2]);
  });

  it("preserves a stored value when reading fails but writing would succeed", async () => {
    const raw = JSON.stringify([message(1)]);
    const storage = fakeStorage({ [STORAGE_KEY]: raw });
    storage.getItem = () => { throw new DOMException("denied", "SecurityError"); };
    stubStorage(storage);
    const session = useAgentSession(makeBridge(), makeWorkspace());
    session.dismissHistoryWarning();
    session.state.messages.push(message(2));
    await nextTick();
    session.dispose();

    expect(storage.map.get(STORAGE_KEY)).toBe(raw);
  });

  it("warns once when trimming and can warn again after the conversation is cleared", async () => {
    const storage = fakeStorage();
    stubStorage(storage);
    const session = useAgentSession(makeBridge(), makeWorkspace());
    const filler = "z".repeat(150_000);
    session.state.messages.push(message(1, `1:${filler}`));
    session.state.messages.push(message(2, `2:${filler}`));
    await nextTick();

    expect(session.state.historyWarning).toContain("已只保留最近");
    session.dismissHistoryWarning();
    expect(session.state.historyWarning).toBeNull();

    session.state.messages.push(message(3, `3:${filler}`));
    await nextTick();
    expect(session.state.historyWarning).toBeNull();

    session.clear();
    expect(session.state.historyWarning).toBeNull();
    expect(storage.map.get(STORAGE_KEY)).toBe("[]");

    session.state.messages.push(message(4, `4:${filler}`));
    session.state.messages.push(message(5, `5:${filler}`));
    await nextTick();
    expect(session.state.historyWarning).toContain("已只保留最近");
  });

  it("refuses to clear while a reply is running or live", async () => {
    const storage = fakeStorage();
    stubStorage(storage);
    const session = useAgentSession(makeBridge(), makeWorkspace());
    session.state.messages.push(message(1));
    await nextTick();
    const before = storage.map.get(STORAGE_KEY);

    session.state.running = true;
    session.clear();
    expect(session.state.messages).toHaveLength(1);
    expect(storage.map.get(STORAGE_KEY)).toBe(before);
    expect(session.state.error).toContain("请先停止");

    session.state.running = false;
    session.state.live = { text: "streaming" } as never;
    session.clear();
    expect(session.state.messages).toHaveLength(1);
    expect(storage.map.get(STORAGE_KEY)).toBe(before);
    session.dispose();
  });

  it("persists an applied change without waiting for the message ids to change", async () => {
    const change = {
      path: "code/a.py",
      oldText: "old",
      newText: "new",
    };
    const stored = [
      message(1, "apply the change"),
      {
        id: 2,
        role: "agent",
        text: "proposal",
        blocks: [
          {
            type: "tool",
            name: "Edit code/a.py",
            status: "changed",
            decision: "allowed",
            events: 1,
            notes: [],
            input: null,
            output: null,
            error: null,
            changes: [change],
          },
        ],
        notices: [],
        changes: [change],
      },
    ];
    const storage = fakeStorage({ [STORAGE_KEY]: JSON.stringify(stored) });
    stubStorage(storage);
    const workspace = makeWorkspace();
    workspace.refresh = async () => {};
    workspace.reloadCode = async () => {};
    workspace.selectCode = () => {};
    const bridge = makeBridge();
    bridge.applyAgentChange = async (_root, path) => ({ path, created: false });
    const session = useAgentSession(bridge, workspace);
    await nextTick();

    const block = session.state.messages[1].blocks[0];
    if (block.type !== "tool") throw new Error("expected a tool block");
    await session.applyAgentFileChange(block.changes[0]);

    const saved = JSON.parse(storage.map.get(STORAGE_KEY)!);
    expect(saved[1].blocks[0].changes[0].applied).toBe(true);
  });

  it("recovers a backed-up corrupt history on dismiss and does not warn again", () => {
    const raw = '{"broken":';
    const storage = fakeStorage({ [STORAGE_KEY]: raw });
    stubStorage(storage);
    const session = useAgentSession(makeBridge(), makeWorkspace());

    expect(session.state.historyWarning).toBe("本地 Agent 历史记录损坏：不是有效的 JSON。原始内容已备份。");
    expect(session.state.historyWarning).not.toContain(BACKUP_KEY);
    expect(session.state.historyWarning).not.toContain(ROOT);
    expect(session.state.historyWarningDetail).toContain(BACKUP_KEY);
    session.dismissHistoryWarning();

    expect(storage.map.get(STORAGE_KEY)).toBe("[]");
    expect(storage.map.get(BACKUP_KEY)).toBe(raw);
    expect(session.state.historyWarning).toBeNull();
    session.dispose();

    const reopened = useAgentSession(makeBridge(), makeWorkspace());
    expect(reopened.state.historyWarning).toBeNull();
    expect(reopened.state.messages).toEqual([]);
    expect(storage.map.get(BACKUP_KEY)).toBe(raw);
    reopened.dispose();
  });

  it("loads an existing valid history and continues its message ids", async () => {
    const stored = [
      message(3, "earlier question"),
      {
        id: 4,
        role: "agent",
        text: "earlier answer",
        blocks: [{ type: "text", text: "earlier answer" }],
        notices: [],
        changes: [],
      },
    ];
    const storage = fakeStorage({ [STORAGE_KEY]: JSON.stringify(stored) });
    stubStorage(storage);
    const session = useAgentSession(makeBridge(), makeWorkspace());
    await nextTick();

    expect(session.state.historyWarning).toBeNull();
    expect(session.state.messages.map((item) => item.id)).toEqual([3, 4]);
    expect(session.state.messages[1].text).toBe("earlier answer");

    session.state.prompt = "next question";
    await session.send();
    expect(session.state.messages.map((item) => item.id)).toEqual([
      3, 4, 5, 6,
    ]);
  });
});

it("ignores a startup settings failure that a settings save superseded", async () => {
  const startupSettings = await makeBridge().getSettings();
  const startup = deferred<Awaited<ReturnType<Bridge["getSettings"]>>>();
  const savedSettings = {
    ...startupSettings,
    agentProgram: "saved.exe",
    agentRuntime: "codex",
  };
  const bridge = makeBridge();
  bridge.getSettings = vi.fn()
    .mockReturnValueOnce(startup.promise)
    .mockResolvedValueOnce(savedSettings);
  bridge.updateAgentSettings = vi.fn(async (runtime: string) => ({
    runtime,
    program: "saved.exe",
    args: [],
    model: null,
    reasoning: null,
    config: [],
  }));
  bridge.updateAgentRuntime = vi.fn(async () => savedSettings);
  const session = useAgentSession(bridge, makeWorkspace());
  await Promise.resolve();

  // Saving bumps the settings request token; the startup read is now stale.
  await session.saveSettings("saved.exe", [], "codex", "", null, []);
  expect(session.state.error).toBeNull();

  startup.reject(new Error("启动读取失败"));
  await new Promise((resolve) => setTimeout(resolve, 0));

  expect(session.state.error).toBeNull();
  expect(session.state.settings).toEqual(savedSettings);
  expect(session.state.settingsLoading).toBe(false);
});

it("persists a turn that finishes after dispose", async () => {
  const storage = fakeStorage();
  stubStorage(storage);
  const pending = deferred<Awaited<ReturnType<Bridge["runProjectAgent"]>>>();
  const bridge = makeBridge();
  bridge.runProjectAgent = vi.fn(() => pending.promise);
  bridge.cancelAgent = vi.fn(async () => {});
  const session = useAgentSession(bridge, makeWorkspace());
  await vi.waitFor(() => expect(session.configured.value).toBe(true));

  session.state.prompt = "hello";
  const sent = session.send();
  session.dispose();

  pending.resolve({
    text: "final reply",
    stopReason: "completed",
    notices: [],
    changes: [],
  });
  await sent;

  const saved = JSON.parse(storage.map.get(STORAGE_KEY)!);
  expect(saved.map((item: { role: string }) => item.role)).toEqual([
    "user",
    "agent",
  ]);
  expect(saved[1].text).toContain("final reply");
  expect(session.state.live).toBeNull();
});

it("does not turn a workspace refresh error into a successful apply", async () => {
  const bridge = makeBridge();
  bridge.applyAgentChange = vi.fn(async (_root, path) => ({ path, created: false }));
  const workspace = makeWorkspace();
  workspace.state.file = { path: "code/demo.py", content: "old\n" } as never;
  workspace.state.selectedPath = "code/demo.py";
  workspace.selectCode = vi.fn();
  workspace.reloadCode = vi.fn(async () => {});
  const refresh = vi.fn()
    .mockRejectedValueOnce(new WorkspaceRefreshError("项目树读取失败", "tree"))
    .mockResolvedValue(undefined);
  workspace.refresh = refresh;
  const session = useAgentSession(bridge, workspace);
  await nextTick();
  const change: AgentChange = {
    path: "code/demo.py",
    oldText: "old\n",
    newText: "new\n",
    applied: false,
    toolCallId: "call-refresh",
  };

  await expect(session.applyAgentFileChange(change)).rejects.toBeInstanceOf(ApplyRefreshError);
  expect(change.applied).toBe(true);
  expect(bridge.applyAgentChange).toHaveBeenCalledOnce();
  await expect(session.applyAgentFileChange(change, { refreshOnly: true })).resolves.toEqual({
    path: "code/demo.py",
    created: false,
  });
  expect(refresh).toHaveBeenCalledTimes(2);
  expect(bridge.applyAgentChange).toHaveBeenCalledOnce();
  session.dispose();
});
