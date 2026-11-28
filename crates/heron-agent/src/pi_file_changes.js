import { constants } from "node:fs";
import { lstat, open, realpath } from "node:fs/promises";
import { dirname, isAbsolute, relative, resolve, sep } from "node:path";

const maxBytes = 256 * 1024;

function inside(root, path) {
  const name = relative(root, path);
  return name && name !== ".." && !name.startsWith(`..${sep}`) && !isAbsolute(name);
}

async function snapshot(root, path) {
  if (!inside(root, path)) return undefined;
  try {
    const entry = await lstat(path);
    const target = await realpath(path);
    if (!entry.isFile() || !inside(root, target) || entry.size > maxBytes) return undefined;
    const file = await open(target, constants.O_RDONLY | (constants.O_NONBLOCK ?? 0));
    try {
      if (!(await file.stat()).isFile()) return undefined;
      const bytes = Buffer.alloc(maxBytes + 1);
      let size = 0;
      while (size < bytes.length) {
        const { bytesRead } = await file.read(bytes, size, bytes.length - size, null);
        if (bytesRead === 0) break;
        size += bytesRead;
      }
      if (size > maxBytes || bytes.subarray(0, size).includes(0)) return undefined;
      return { target, text: new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes.subarray(0, size)) };
    } finally {
      await file.close();
    }
  } catch (error) {
    if (error?.code !== "ENOENT") return undefined;
    // A new file can have missing parents. Check the nearest existing parent.
    for (let parent = dirname(path); ; parent = dirname(parent)) {
      try {
        const target = await realpath(parent);
        if (target !== root && !inside(root, target)) return undefined;
        return { target: resolve(target, relative(parent, path)), text: null };
      } catch (parentError) {
        if (parentError?.code !== "ENOENT" || parent === root) return undefined;
      }
    }
  }
}

export default function (pi) {
  const pending = new Map();
  const root = realpath(process.cwd()).catch(() => null);
  // Pi awaits these hooks on either side of execution. RPC notifications alone do not order file reads.
  pi.on("tool_call", async (event, ctx) => {
    if (event.toolName !== "edit" && event.toolName !== "write") return;
    const rawPath = event.input.path ?? event.input.file_path;
    if (typeof rawPath !== "string" || !rawPath) return;
    const project = await root;
    if (!project) return;
    const path = resolve(ctx.cwd, rawPath);
    const before = await snapshot(project, path);
    if (!before || (event.toolName === "edit" && before.text === null)) return;
    const call = { path, before, overlaps: false };
    for (const other of pending.values()) {
      if (other.before.target === before.target) {
        other.overlaps = true;
        call.overlaps = true;
      }
    }
    pending.set(event.toolCallId, call);
  });

  pi.on("tool_result", async (event) => {
    const call = pending.get(event.toolCallId);
    if (!call) return;
    try {
      if (event.isError || call.overlaps) return;
      const project = await root;
      const after = await snapshot(project, call.path);
      if (call.overlaps || !after || after.target !== call.before.target || after.text === null || after.text === call.before.text) return;
      return {
        details: {
          ...event.details,
          heronFileChange: {
            path: relative(project, call.path).split(sep).join("/"),
            old_text: call.before.text,
            new_text: after.text,
          },
        },
      };
    } finally {
      pending.delete(event.toolCallId);
    }
  });
}
