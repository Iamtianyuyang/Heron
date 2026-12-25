import { access, readFile, realpath, rename, unlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import readline from "node:readline";
import { channelId, desktopSession } from "../../../frontend/src/lib/mcpChannel.ts";
import { readPeer, verifyReply } from "../../../frontend/src/lib/mcpGrants.ts";

const [receiptPath, projectRoot] = process.argv.slice(2);
if (!receiptPath || !projectRoot) throw new Error("receipt and project root are required");

const receipt = JSON.parse(await readFile(receiptPath, "utf8"));
receipt.peer = await readPeer(JSON.stringify(receipt.peer), projectRoot);
const address = await channelId(receipt);
const folder = path.join(await realpath(tmpdir()), `heron-mcp-v1-${address}`);
const prefix = `heron-mcp-v1/${address}/${receipt.peer.project}\n`;
const limit = 192 * 1024;

async function requestFrame() {
  const content = await readFile(path.join(folder, "request"), "utf8");
  if (!content.startsWith(prefix)) throw new Error("unexpected channel prefix");
  const frame = content.slice(prefix.length);
  if (!frame || frame.length > limit || !/^[A-Za-z0-9+/=.]+$/.test(frame)) {
    throw new Error("invalid request frame");
  }
  return frame;
}

const offer = await requestFrame();
const session = await desktopSession(receipt, offer);
let staged = 0;

async function reply(body) {
  const value = await session.reply(body);
  const target = path.join(folder, "response");
  const temporary = path.join(folder, `.legacy-response-${process.pid}-${++staged}`);
  try {
    await writeFile(temporary, prefix + value, { mode: 0o600 });
    await rename(temporary, target);
  } catch (error) {
    await unlink(temporary).catch(() => {});
    throw error;
  }
}

const sleep = (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds));

async function waitFor(description, predicate, timeout = 10_000) {
  const deadline = Date.now() + timeout;
  let lastError;
  while (Date.now() < deadline) {
    try {
      const snapshot = await session.read(await requestFrame());
      if (predicate(snapshot)) return snapshot;
    } catch (error) {
      lastError = error;
    }
    await sleep(60);
  }
  throw new Error(`timed out waiting for ${description}: ${lastError?.message ?? "no snapshot"}`);
}

async function waitClosed(timeout = 10_000) {
  const deadline = Date.now() + timeout;
  while (Date.now() < deadline) {
    try {
      await access(path.join(folder, "request"));
    } catch {
      return;
    }
    await sleep(60);
  }
  throw new Error("channel files were not removed after disconnect");
}

async function handle(command) {
  switch (command.cmd) {
    case "reply":
      await reply(command.body);
      return { ok: true };
    case "wait_sequence": {
      const snapshot = await waitFor("sequence", (value) => value.sequence >= command.min);
      return { ok: true, sequence: snapshot.sequence };
    }
    case "wait_audit": {
      const snapshot = await waitFor("audit", (value) =>
        value.audit.some((entry) =>
          entry.tool === command.tool && entry.paths.includes(command.path)));
      return { ok: true, sequence: snapshot.sequence };
    }
    case "wait_request": {
      const snapshot = await waitFor("request", (value) => value.request?.id === command.id);
      return { ok: true, request: snapshot.request };
    }
    case "wait_no_request": {
      const snapshot = await waitFor("cleared request", (value) => value.request === undefined);
      return { ok: true, sequence: snapshot.sequence };
    }
    case "verify_reply": {
      const now = Date.now();
      const created = Number.isSafeInteger(command.created) ? command.created : now - 60_000;
      const ticket = { id: command.ticketId, challenge: command.challenge, created };
      const grant = {
        id: ticket.id,
        peer: receipt.peer,
        label: "legacy-interop",
        lifetime: "once",
        scope: "project",
        paused: false,
        consumed: false,
        runtime: "legacy-interop",
      };
      const packet = JSON.parse(await verifyReply(command.reply, grant, ticket, now));
      return { ok: true, format: packet.format, file: packet.changes?.[0]?.file };
    }
    case "wait_closed":
      await waitClosed();
      return { ok: true };
    case "quit":
      return { ok: true, quit: true };
    default:
      throw new Error("unknown command");
  }
}

process.stdout.write(`${JSON.stringify({ ok: true, ready: true, address })}\n`);
const lines = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
for await (const line of lines) {
  if (!line.trim()) continue;
  let response;
  try {
    response = await handle(JSON.parse(line));
  } catch (error) {
    response = { ok: false, error: error instanceof Error ? error.message : String(error) };
  }
  process.stdout.write(`${JSON.stringify(response)}\n`);
  if (response.quit) break;
}
