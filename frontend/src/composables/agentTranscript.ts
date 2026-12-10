import type { AgentChange, AgentResult, PermissionRequest } from "../lib/types";

export type AgentToolStatus =
  | "requested"
  | "running"
  | "approval"
  | "approved"
  | "denied"
  | "done"
  | "error"
  | "changed";

export interface AgentTextBlock {
  type: "text";
  text: string;
}

export interface AgentNoticeBlock {
  type: "notice";
  text: string;
  error: boolean;
}

export type AgentPermissionDecision = "allowed" | "rejected" | null;

export interface AgentToolBlock {
  type: "tool";
  id?: string;
  name: string;
  status: AgentToolStatus;
  decision: AgentPermissionDecision;
  events: number;
  notes: string[];
  input: string | null;
  output: string | null;
  error: string | null;
  changes: AgentChange[];
}

export type AgentBlock = AgentTextBlock | AgentNoticeBlock | AgentToolBlock;

export type PartitionTask =
  | { kind: "partition"; status: "pending" }
  | { kind: "partition"; status: "success"; count: number }
  | { kind: "partition"; status: "failed" };

export interface AgentTurn {
  task?: PartitionTask;
  text: string;
  blocks: AgentBlock[];
  notices: string[];
  changes: AgentChange[];
}

export interface AgentMessage extends AgentTurn {
  id: number;
  role: "user" | "agent";
}

export interface AgentPromptContext {
  projectName: string;
  projectRoot: string;
  filePath: string | null;
  startLine: number | null;
  endLine: number | null;
  selectionText: string;
  theoryPath: string | null;
}

export interface AgentContext extends AgentPromptContext {
  fileLabel: string;
  selectionChars: number;
}

const TOOL_NOTICE = /^agent 请求执行工具调用(?:（(.+)）)?$/;
const GRANTED_NOTICE = /^已授权权限请求[：:](.*)$/;
const DENIED_NOTICE = /^已拒绝权限请求[：:](.*)$/;
const ERROR_NOTICE = /失败|错误|异常|已中止|超时|error|failed/i;

export function emptyTurn(): AgentTurn {
  return { text: "", blocks: [], notices: [], changes: [] };
}

function lastBlock(turn: AgentTurn): AgentBlock | null {
  return turn.blocks.length ? turn.blocks[turn.blocks.length - 1] : null;
}

function hasChange(turn: AgentTurn, change: AgentChange): boolean {
  return turn.changes.some(
    (existing) =>
      existing.path === change.path &&
      existing.toolCallId === change.toolCallId &&
      existing.oldText === change.oldText &&
      existing.newText === change.newText &&
      Boolean(existing.applied) === Boolean(change.applied),
  );
}

function fnv1a64(value: string): string {
  let hash = 0xcbf29ce484222325n;
  for (let index = 0; index < value.length; index += 1) {
    hash ^= BigInt(value.charCodeAt(index));
    hash = (hash * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  return hash.toString(16).padStart(16, "0");
}

/** Stable per-proposal identity for UI state and streaming replacement. */
export function proposalKey(change: AgentChange, ordinal: number): string {
  if (change.toolCallId) {
    return `tool:${change.toolCallId}:${change.path}`;
  }
  return `legacy:${change.path}:${ordinal}:${fnv1a64(change.oldText ?? "\u0000null")}:${fnv1a64(change.newText)}`;
}

function attachChange(
  block: AgentToolBlock,
  change: AgentChange,
): void {
  const existingIndex = change.toolCallId
    ? block.changes.findIndex(
        (item) => item.toolCallId === change.toolCallId && item.path === change.path,
      )
    : block.changes.findIndex(
        (item) =>
          !item.toolCallId &&
          item.path === change.path &&
          item.oldText === change.oldText &&
          item.newText === change.newText,
      );
  if (existingIndex >= 0) {
    block.changes[existingIndex] = change;
  } else {
    block.changes.push(change);
  }
}

export function appendText(turn: AgentTurn, chunk: string): void {
  if (!chunk) {
    return;
  }
  const previous = lastBlock(turn);
  if (previous?.type === "text") {
    previous.text += chunk;
  } else {
    turn.blocks.push({ type: "text", text: chunk });
  }
  turn.text += chunk;
}

function findTool(
  turn: AgentTurn,
  title: string | null,
): AgentToolBlock | null {
  for (let index = turn.blocks.length - 1; index >= 0; index -= 1) {
    const block = turn.blocks[index];
    if (block.type !== "tool") {
      continue;
    }
    if (title === null) {
      if (block.status !== "denied") {
        return block;
      }
      continue;
    }
    if (block.name === title || block.notes.some((note) => note.includes(title))) {
      return block;
    }
  }
  return null;
}

function toolBlock(name: string): AgentToolBlock {
  return {
    type: "tool",
    name,
    status: "requested",
    decision: null,
    events: 0,
    notes: [],
    input: null,
    output: null,
    error: null,
    changes: [],
  };
}

export function appendNotice(
  turn: AgentTurn,
  notice: string,
  forceError = false,
): void {
  const text = notice.trim();
  if (!text) {
    return;
  }
  const granted = GRANTED_NOTICE.exec(text);
  if (granted) {
    const title = granted[1].trim();
    const block = (title ? findTool(turn, title) : null) ?? findTool(turn, null);
    if (block) {
      if (block.decision === "rejected") {
        turn.notices.push(text);
        return;
      }
      block.status = block.changes.length > 0 ? "changed" : "approved";
      block.notes.push(text);
      if (title) {
        block.name = title;
      }
    } else {
      const created = toolBlock(title || "权限请求");
      created.status = "approved";
      created.notes.push(text);
      turn.blocks.push(created);
    }
    turn.notices.push(text);
    return;
  }
  const denied = DENIED_NOTICE.exec(text);
  if (denied) {
    const title = denied[1].trim();
    const block = (title ? findTool(turn, title) : null) ?? findTool(turn, null);
    if (block) {
      if (block.decision === "allowed") {
        turn.notices.push(text);
        return;
      }
      block.status = "denied";
      block.notes.push(text);
      if (title) {
        block.name = title;
      }
    } else {
      const created = toolBlock(title || "权限请求");
      created.status = "denied";
      created.notes.push(text);
      turn.blocks.push(created);
    }
    turn.notices.push(text);
    return;
  }
  const tool = TOOL_NOTICE.exec(text);
  if (tool) {
    const name = tool[1]?.trim() || "工具调用";
    const previous = lastBlock(turn);
    if (
      previous?.type === "tool" &&
      previous.status === "requested" &&
      previous.name === name
    ) {
      previous.events += 1;
      if (!previous.notes.includes(text)) {
        previous.notes.push(text);
      }
    } else {
      const block = toolBlock(name);
      block.events = 1;
      block.notes.push(text);
      turn.blocks.push(block);
    }
    turn.notices.push(text);
    return;
  }
  turn.blocks.push({
    type: "notice",
    text,
    error: forceError || ERROR_NOTICE.test(text),
  });
  turn.notices.push(text);
}

export interface AgentToolEvent {
  id: string;
  name: string;
  status: "running" | "done" | "error";
  input: string;
  output: string;
  error: string;
}

export function parseToolEvent(value: string): AgentToolEvent | null {
  try {
    const data = JSON.parse(value) as Record<string, unknown>;
    if (typeof data.name !== "string" || typeof data.status !== "string") {
      return null;
    }
    if (data.status !== "running" && data.status !== "done" && data.status !== "error") {
      return null;
    }
    const text = (field: unknown) => (typeof field === "string" ? field : "");
    return {
      id: text(data.id),
      name: data.name,
      status: data.status,
      input: text(data.input),
      output: text(data.output),
      error: text(data.error),
    };
  } catch {
    return null;
  }
}

export function applyToolEvent(turn: AgentTurn, event: AgentToolEvent): void {
  const name = event.name.trim() || "工具调用";
  let block =
    (event.id
      ? turn.blocks.find(
          (item): item is AgentToolBlock =>
            item.type === "tool" && item.id === event.id,
        )
      : undefined) ?? null;
  if (!block) {
    block = toolBlock(name);
    turn.blocks.push(block);
  }
  if (event.id) {
    block.id = event.id;
  }
  block.name = name;
  block.events += 1;
  block.status =
    event.status === "error"
      ? "error"
      : event.status === "done"
        ? "done"
        : "running";
  if (event.input && event.input !== "null") {
    block.input = event.input;
  }
  if (event.output) {
    block.output = event.output;
  }
  if (event.error) {
    block.error = event.error;
  }
}

export function applyPermission(
  turn: AgentTurn,
  request: PermissionRequest,
): void {
  const block = findTool(turn, request.title) ?? findTool(turn, null);
  const note = `等待授权：${request.title}`;
  if (block) {
    block.name = request.title;
    block.status = "approval";
    if (!block.notes.includes(note)) {
      block.notes.push(note);
    }
    return;
  }
  const created = toolBlock(request.title);
  created.status = "approval";
  created.notes.push(note);
  turn.blocks.push(created);
}

export function resolvePermission(
  turn: AgentTurn,
  request: PermissionRequest,
  optionId: string,
): void {
  const option = request.options.find((item) => item.optionId === optionId);
  if (!option) {
    return;
  }
  const approved = option.kind.startsWith("allow");
  const denied = option.kind.startsWith("reject");
  if (!approved && !denied) {
    return;
  }
  const block = findTool(turn, request.title) ?? findTool(turn, null);
  if (!block) {
    return;
  }
  block.decision = approved ? "allowed" : "rejected";
  block.status = approved ? "approved" : "denied";
  block.notes = block.notes.filter((note) =>
    approved ? !DENIED_NOTICE.test(note) : !GRANTED_NOTICE.test(note),
  );
}

export function applyChange(turn: AgentTurn, change: AgentChange): void {
  if (!change.path || typeof change.newText !== "string") {
    return;
  }
  if (!hasChange(turn, change)) {
    turn.changes = turn.changes.filter(
      (item) => item.path !== change.path || item.toolCallId !== change.toolCallId,
    );
    turn.changes.push(change);
  }
  let block = change.toolCallId
    ? turn.blocks.find(
        (item): item is AgentToolBlock => item.type === "tool" && item.id === change.toolCallId,
      )
    : findTool(turn, null);
  if (!block) {
    block = toolBlock("文件修改");
    block.id = change.toolCallId;
    turn.blocks.push(block);
  }
  attachChange(block, change);
  block.status = "changed";
  if (!change.applied) {
    const note = `适配器返回文件修改：${change.path}`;
    if (!block.notes.includes(note)) {
      block.notes.push(note);
    }
  }
}

export function parseChange(value: string): AgentChange | null {
  try {
    const data = JSON.parse(value) as {
      path?: unknown;
      old_text?: unknown;
      new_text?: unknown;
      oldText?: unknown;
      newText?: unknown;
      applied?: unknown;
      created?: unknown;
      tool_call_id?: unknown;
    };
    const newText =
      typeof data.new_text === "string"
        ? data.new_text
        : typeof data.newText === "string"
          ? data.newText
          : null;
    if (typeof data.path !== "string" || newText === null) {
      return null;
    }
    const oldText =
      typeof data.old_text === "string"
        ? data.old_text
        : typeof data.oldText === "string"
          ? data.oldText
          : null;
    return {
      path: data.path,
      oldText,
      newText,
      ...(data.applied === true ? { applied: true } : {}),
      ...(typeof data.created === "boolean" ? { created: data.created } : {}),
      ...(typeof data.tool_call_id === "string" ? { toolCallId: data.tool_call_id } : {}),
    };
  } catch {
    return null;
  }
}

function ensureFinalText(turn: AgentTurn, finalText: string): void {
  if (!finalText || finalText === turn.text) {
    return;
  }
  if (finalText.startsWith(turn.text)) {
    appendText(turn, finalText.slice(turn.text.length));
    return;
  }
  const index = turn.blocks.findIndex((block) => block.type === "text");
  if (index >= 0) {
    turn.blocks = turn.blocks.filter(
      (block, blockIndex) => block.type !== "text" || blockIndex === index,
    );
    const target = turn.blocks[index];
    if (target?.type === "text") {
      target.text = finalText;
    }
  } else {
    turn.blocks.unshift({ type: "text", text: finalText });
  }
  turn.text = finalText;
}

export function finishTurn(turn: AgentTurn, result: AgentResult): void {
  ensureFinalText(turn, result.text);
  for (const notice of result.notices) {
    if (!turn.notices.includes(notice)) {
      appendNotice(turn, notice);
    }
  }
  for (const change of result.changes) {
    if (!turn.changes.some((item) => item.path === change.path && item.toolCallId === change.toolCallId)) {
      applyChange(turn, change);
    }
  }
}

export function parsePermission(value: string): PermissionRequest | null {
  try {
    const data = JSON.parse(value) as {
      id?: unknown;
      title?: unknown;
      options?: unknown;
    };
    if (typeof data.id !== "string") {
      return null;
    }
    const options = Array.isArray(data.options)
      ? data.options.flatMap((option) => {
          if (
            option &&
            typeof option === "object" &&
            typeof (option as Record<string, unknown>).id === "string" &&
            typeof (option as Record<string, unknown>).name === "string"
          ) {
            const record = option as Record<string, unknown>;
            return [
              {
                optionId: record.id as string,
                name: record.name as string,
                kind: typeof record.kind === "string" ? record.kind : "",
              },
            ];
          }
          return [];
        })
      : [];
    return {
      id: data.id,
      title: typeof data.title === "string" ? data.title : "Coding Agent 请求权限",
      options,
    };
  } catch {
    return null;
  }
}

export function buildAgentPrompt(
  context: AgentPromptContext,
  question: string,
): string {
  const lines = [`项目目录：${context.projectRoot}`];
  if (context.filePath) {
    lines.push(`当前文件：${context.filePath}`);
  }
  if (context.startLine !== null) {
    if (context.selectionText.trim()) {
      lines.push(
        `选区范围：L${context.startLine}–L${context.endLine ?? context.startLine}`,
      );
    } else {
      lines.push(`当前行：L${context.startLine}`);
    }
  } else if (context.filePath) {
    lines.push("当前未选择代码范围。");
  }
  if (context.theoryPath) {
    lines.push(
      `当前理论文档：${context.theoryPath}（当前只是打开文档，未建立形式关联）`,
    );
  }
  lines.push("");
  lines.push("上下文只提供路径与范围；请直接读取项目文件获取内容。");
  lines.push(
    "回答要求：区分源码可以直接证明的行为与尚未验证的理论推断；不要把解释当作验证结论，也不要声称执行过未运行的内容。",
  );
  lines.push("");
  lines.push(`问题：${question}`);
  return lines.join("\n");
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function validChange(value: unknown): AgentChange | null {
  if (!isRecord(value) || typeof value.path !== "string") {
    return null;
  }
  if (typeof value.newText !== "string") {
    return null;
  }
  return {
    path: value.path,
    oldText: typeof value.oldText === "string" ? value.oldText : null,
    newText: value.newText,
    ...(value.applied === true ? { applied: true } : {}),
    ...(typeof value.created === "boolean" ? { created: value.created } : {}),
    ...(typeof value.toolCallId === "string" ? { toolCallId: value.toolCallId } : {}),
  };
}

function validChanges(value: unknown): AgentChange[] {
  return Array.isArray(value)
    ? value.flatMap((item) => {
        const change = validChange(item);
        return change ? [change] : [];
      })
    : [];
}

function validBlocks(value: unknown): AgentBlock[] | null {
  if (!Array.isArray(value)) {
    return null;
  }
  const blocks = value.flatMap((item): AgentBlock[] => {
    if (!isRecord(item) || typeof item.type !== "string") {
      return [];
    }
    if (item.type === "text" && typeof item.text === "string") {
      return [{ type: "text", text: item.text }];
    }
    if (item.type === "notice" && typeof item.text === "string") {
      return [
        {
          type: "notice",
          text: item.text,
          error: item.error === true,
        },
      ];
    }
    if (item.type === "tool" && typeof item.name === "string") {
      const status = item.status;
      if (
        status !== "requested" &&
        status !== "approval" &&
        status !== "approved" &&
        status !== "denied" &&
        status !== "running" &&
        status !== "done" &&
        status !== "error" &&
        status !== "changed"
      ) {
        return [];
      }
      const notes = Array.isArray(item.notes)
        ? item.notes.filter((note): note is string => typeof note === "string")
        : [];
      const decision =
        item.decision === "allowed" || item.decision === "rejected"
          ? item.decision
          : null;
      return [
        {
          type: "tool",
          id: typeof item.id === "string" ? item.id : undefined,
          name: item.name,
          status,
          decision,
          events:
            typeof item.events === "number" && item.events >= 1
              ? item.events
              : Math.max(notes.length, 1),
          notes,
          input: typeof item.input === "string" ? item.input : null,
          output: typeof item.output === "string" ? item.output : null,
          error: typeof item.error === "string" ? item.error : null,
          changes: validChanges(item.changes),
        },
      ];
    }
    return [];
  });
  return blocks.length ? blocks : null;
}

function turnFromBlocks(blocks: AgentBlock[], fallbackText: string): AgentTurn {
  const turn = emptyTurn();
  turn.blocks = blocks;
  turn.text =
    blocks
      .filter((block): block is AgentTextBlock => block.type === "text")
      .map((block) => block.text)
      .join("") || fallbackText;
  turn.notices = blocks.flatMap((block) =>
    block.type === "notice"
      ? [block.text]
      : block.type === "tool"
        ? block.notes
        : [],
  );
  turn.changes = blocks.flatMap((block) =>
    block.type === "tool" ? block.changes : [],
  );
  return turn;
}

function turnFromLegacy(message: Record<string, unknown>): AgentTurn {
  const turn = emptyTurn();
  if (typeof message.text === "string" && message.text) {
    appendText(turn, message.text);
  }
  if (Array.isArray(message.notices)) {
    for (const notice of message.notices) {
      if (typeof notice === "string") {
        appendNotice(turn, notice);
      }
    }
  }
  for (const change of validChanges(message.changes)) {
    applyChange(turn, change);
  }
  return turn;
}

function restorePartitionTask(value: unknown): PartitionTask | undefined {
  if (!isRecord(value) || value.kind !== "partition") {
    return undefined;
  }
  if (value.status === "success") {
    return typeof value.count === "number" && Number.isInteger(value.count) && value.count > 0
      ? { kind: "partition", status: "success", count: value.count }
      : { kind: "partition", status: "failed" };
  }
  if (value.status === "pending" || value.status === "failed") {
    return { kind: "partition", status: value.status };
  }
  return undefined;
}

export function restoreMessages(value: unknown): AgentMessage[] {
  if (!Array.isArray(value)) {
    return [];
  }
  return value.flatMap((item): AgentMessage[] => {
    if (
      !isRecord(item) ||
      typeof item.id !== "number" ||
      (item.role !== "user" && item.role !== "agent") ||
      typeof item.text !== "string"
    ) {
      return [];
    }
    const task = restorePartitionTask(item.task);
    if (item.role === "user") {
      return [
        {
          id: item.id,
          role: "user",
          task,
          text: item.text,
          blocks: [],
          notices: [],
          changes: [],
        },
      ];
    }
    const blocks = validBlocks(item.blocks);
    const turn = blocks ? turnFromBlocks(blocks, item.text) : turnFromLegacy(item);
    return [
      {
        id: item.id,
        role: "agent",
        task,
        text: turn.text,
        blocks: turn.blocks,
        notices: turn.notices,
        changes: turn.changes,
      },
    ];
  });
}

export function userMessage(id: number, text: string): AgentMessage {
  return {
    id,
    role: "user",
    text,
    blocks: [],
    notices: [],
    changes: [],
  };
}

export function messageFromTurn(id: number, turn: AgentTurn): AgentMessage {
  return {
    id,
    role: "agent",
    task: turn.task,
    text: turn.text,
    blocks: turn.blocks,
    notices: turn.notices,
    changes: turn.changes,
  };
}
