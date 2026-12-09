import { nextTick } from "vue";
import { afterEach, describe, expect, it, vi } from "vitest";
import { restoreMessages } from "../agentTranscript";
import type { AgentMessage } from "../agentTranscript";
import {
  AGENT_HISTORY_CHAR_BUDGET,
  useAgentSession,
} from "../useAgentSession";
import type { Bridge } from "../../lib/types";
import type { WorkspaceApi } from "../useWorkspace";

const ROOT = "/work/demo";
const STORAGE_KEY = `heron.agent.history.v1:${ROOT}`;
const BACKUP_KEY = `${STORAGE_KEY}.unreadable`;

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

function makeWorkspace(): WorkspaceApi {
  return {
    state: {
      project: { name: "Demo", root: ROOT },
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

afterEach(() => {
  vi.unstubAllGlobals();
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

  it("keeps the newest message even when it alone exceeds the budget", async () => {
    const storage = fakeStorage();
    stubStorage(storage);
    const session = useAgentSession(makeBridge(), makeWorkspace());
    session.state.messages.push(
      message(1, "y".repeat(AGENT_HISTORY_CHAR_BUDGET + 1_000)),
    );
    await nextTick();

    const saved = storage.map.get(STORAGE_KEY);
    expect(saved!.length).toBeGreaterThan(AGENT_HISTORY_CHAR_BUDGET);
    expect(restoreMessages(JSON.parse(saved!)).map((item) => item.id)).toEqual([
      1,
    ]);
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

  it("pauses saving until an unreadable history without a backup is acknowledged", async () => {
    const raw = "not json at all";
    const storage = fakeStorage({ [STORAGE_KEY]: raw });
    storage.setItem = (key, value) => {
      if (key === BACKUP_KEY) {
        throw new DOMException("quota exceeded", "QuotaExceededError");
      }
      storage.map.set(key, value);
    };
    stubStorage(storage);
    const bridge = makeBridge();
    bridge.copyText = vi.fn(async () => {});
    const session = useAgentSession(bridge, makeWorkspace());

    expect(session.state.historyWarning).toContain("无法备份");
    expect(session.canCopyHistoryRaw.value).toBe(true);
    expect(await session.copyHistoryRaw()).toBe(true);
    expect(bridge.copyText).toHaveBeenCalledWith(raw);

    session.state.messages.push(message(1));
    await nextTick();
    expect(storage.map.get(STORAGE_KEY)).toBe(raw);
    expect(session.state.historyWarning).toContain("历史保存已暂停");

    session.dismissHistoryWarning();
    expect(storage.map.get(STORAGE_KEY)).not.toBe(raw);
    expect(JSON.parse(storage.map.get(STORAGE_KEY)!)).toHaveLength(1);
    expect(session.canCopyHistoryRaw.value).toBe(false);
  });

  it("does not overwrite unreadable history when the warning is dismissed with no conversation", async () => {
    const raw = "not json at all";
    const storage = fakeStorage({ [STORAGE_KEY]: raw });
    storage.setItem = (key, value) => {
      if (key === BACKUP_KEY) {
        throw new DOMException("quota exceeded", "QuotaExceededError");
      }
      storage.map.set(key, value);
    };
    stubStorage(storage);
    const session = useAgentSession(makeBridge(), makeWorkspace());

    expect(session.canCopyHistoryRaw.value).toBe(true);
    session.dismissHistoryWarning();
    expect(storage.map.get(STORAGE_KEY)).toBe(raw);

    session.state.messages.push(message(1));
    await nextTick();
    expect(JSON.parse(storage.map.get(STORAGE_KEY)!)).toHaveLength(1);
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
