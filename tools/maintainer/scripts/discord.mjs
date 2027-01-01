#!/usr/bin/env node
// Discord integration for the Heron Steward.
//
// The bot token is read from DISCORD_BOT_TOKEN or tools/maintainer/.env (gitignored).
// The guild is read from DISCORD_GUILD_ID or --guild.
//
// Usage:
//   node tools/maintainer/scripts/discord.mjs channels
//   node tools/maintainer/scripts/discord.mjs scan [--guild ID] [--lookback-hours 72] [--json out]
//   node tools/maintainer/scripts/discord.mjs mark --scan tmp/maintainer/discord-....json
//   node tools/maintainer/scripts/discord.mjs reply --channel ID --message ID --user ID --text "..." [--dry-run]
//   node tools/maintainer/scripts/discord.mjs self-test
//
// Replies always contain a real mention (<@USER_ID>) and a message reference,
// so the person is actually notified. Reading messages requires the Message
// Content intent enabled in the Discord Developer Portal.

import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

const root = path.resolve(import.meta.dirname, "..", "..", "..");
const apiBase = "https://discord.com/api/v10";
const args = process.argv.slice(2);
const command = args[0];
const flag = (name) => args.includes(name);
const value = (name) => {
  const index = args.indexOf(name);
  return index >= 0 ? args[index + 1] : undefined;
};

function loadEnvFile() {
  const file = path.join(root, "maintainer", ".env");
  if (!existsSync(file)) return {};
  const env = {};
  for (const raw of readFileSync(file, "utf8").split(/\r?\n/u)) {
    const line = raw.trim();
    if (!line || line.startsWith("#")) continue;
    const match = /^([A-Za-z_][A-Za-z0-9_]*)=(.*)$/u.exec(line);
    if (!match) continue;
    env[match[1]] = match[2].replace(/^["']|["']$/gu, "");
  }
  return env;
}

const fileEnv = loadEnvFile();
const token = process.env.DISCORD_BOT_TOKEN || fileEnv.DISCORD_BOT_TOKEN;
const defaultGuild = process.env.DISCORD_GUILD_ID || fileEnv.DISCORD_GUILD_ID;

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function redact(text) {
  let output = String(text ?? "");
  if (token) output = output.replaceAll(token, "<redacted-token>");
  return output;
}

async function api(method, endpoint, body) {
  if (!token) {
    throw new Error(
      "DISCORD_BOT_TOKEN is not set. Create a bot in the Discord Developer Portal, " +
        "enable Message Content Intent, invite it with View Channels/Read Message History/Send Messages, " +
        "then put DISCORD_BOT_TOKEN and DISCORD_GUILD_ID in tools/maintainer/.env.",
    );
  }
  for (let attempt = 0; attempt < 4; attempt += 1) {
    const response = await fetch(`${apiBase}${endpoint}`, {
      method,
      headers: {
        Authorization: `Bot ${token}`,
        "Content-Type": "application/json",
        "User-Agent": "HeronSteward/1.0 (https://github.com/Iamtianyuyang/Heron)",
      },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: AbortSignal.timeout(30_000),
    });
    if (response.status === 429) {
      const data = await response.json().catch(() => ({}));
      const waitMs = Math.ceil((data.retry_after ?? 1) * 1000) + 250;
      console.error(`rate limited on ${endpoint}; waiting ${waitMs}ms`);
      await sleep(waitMs);
      continue;
    }
    if (response.status >= 500 && attempt < 3) {
      await sleep(500 * 2 ** attempt);
      continue;
    }
    if (!response.ok) {
      const text = await response.text().catch(() => "");
      throw new Error(`${method} ${endpoint} failed: HTTP ${response.status} ${redact(text).slice(0, 600)}`);
    }
    if (response.status === 204) return null;
    return response.json();
  }
  throw new Error(`${method} ${endpoint} failed after retries`);
}

function isSnowflake(id) {
  return typeof id === "string" && /^\d{5,25}$/u.test(id);
}

function snowflakeFromDate(date) {
  return ((BigInt(date.getTime()) - 1420070400000n) << 22n).toString();
}

function channelKind(type) {
  switch (type) {
    case 0:
      return "text";
    case 5:
      return "announcement";
    case 10:
      return "news-thread";
    case 11:
      return "public-thread";
    case 12:
      return "private-thread";
    case 15:
      return "forum";
    default:
      return "other";
  }
}

function mention(userId) {
  if (!isSnowflake(userId)) throw new Error(`Invalid Discord user id: ${userId}`);
  return `<@${userId}>`;
}

function ensureMention(text, userId) {
  const tag = mention(userId);
  return text.includes(tag) ? text : `${tag} ${text}`;
}

async function listGuilds() {
  return api("GET", "/users/@me/guilds");
}

async function resolveGuild() {
  if (value("--guild")) return value("--guild");
  if (defaultGuild) return defaultGuild;
  const guilds = await listGuilds();
  if (guilds.length === 1) return guilds[0].id;
  throw new Error(
    `DISCORD_GUILD_ID is not set and the bot is in ${guilds.length} guilds. Pass --guild <id>. ` +
      `Guilds: ${guilds.map((guild) => `${guild.name} (${guild.id})`).join(", ")}`,
  );
}

async function listChannels(guildId) {
  const channels = await api("GET", `/guilds/${guildId}/channels`);
  return channels.filter((channel) =>
    [0, 5, 10, 11, 12, 15].includes(channel.type) || channel.is_thread === true,
  );
}

async function listActiveThreads(guildId) {
  const data = await api("GET", `/guilds/${guildId}/threads/active`);
  return data?.threads ?? [];
}

async function listArchivedForumThreads(channelId) {
  try {
    const data = await api("GET", `/channels/${channelId}/threads/archived/public?limit=100`);
    return data?.threads ?? [];
  } catch (error) {
    console.error(`archived threads unavailable for ${channelId}: ${error.message}`);
    return [];
  }
}

async function listMessages(channelId, after, cap = 500) {
  const collected = [];
  let cursor = after;
  while (collected.length < cap) {
    const page = await api("GET", `/channels/${channelId}/messages?limit=100&after=${cursor}`);
    if (!page.length) break;
    collected.push(...page);
    const newest = page.reduce((max, message) => (BigInt(message.id) > BigInt(max) ? message.id : max), "0");
    if (newest === cursor) break;
    cursor = newest;
    if (page.length < 100) break;
  }
  return collected
    .sort((a, b) => (BigInt(a.id) < BigInt(b.id) ? -1 : 1))
    .slice(-cap);
}

function readState() {
  const file = path.join(root, "maintainer", "STATE.json");
  if (!existsSync(file)) return { schema: 1, discord: { lastMessageIds: {} } };
  const state = JSON.parse(readFileSync(file, "utf8"));
  state.discord ??= { lastMessageIds: {} };
  state.discord.lastMessageIds ??= {};
  return state;
}

function writeState(state) {
  const file = path.join(root, "maintainer", "STATE.json");
  writeFileSync(file, `${JSON.stringify(state, null, 2)}\n`);
}

async function channelsCommand() {
  const guildId = await resolveGuild();
  const guilds = await listGuilds();
  const guild = guilds.find((item) => item.id === guildId);
  console.log(`Bot guild: ${guild ? guild.name : "(unknown)"} (${guildId})`);
  const channels = await listChannels(guildId);
  const threads = await listActiveThreads(guildId);
  for (const channel of channels) {
    console.log(`  ${channelKind(channel.type).padEnd(14)} ${channel.id}  #${channel.name}`);
    if (channel.type === 15) {
      const archived = await listArchivedForumThreads(channel.id);
      for (const thread of archived) {
        console.log(`    forum-thread   ${thread.id}  ${thread.name}`);
      }
    }
  }
  for (const thread of threads) {
    console.log(`  active-thread  ${thread.id}  ${thread.name} (parent ${thread.parent_id})`);
  }
}

async function scanCommand() {
  const guildId = await resolveGuild();
  const lookbackHours = Number(value("--lookback-hours") ?? 72);
  const cutoff = snowflakeFromDate(new Date(Date.now() - lookbackHours * 3600 * 1000));
  const state = readState();
  const channels = await listChannels(guildId);
  const activeThreads = await listActiveThreads(guildId);
  for (const thread of activeThreads) {
    if (!channels.some((channel) => channel.id === thread.id)) channels.push(thread);
  }
  for (const channel of channels.filter((item) => item.type === 15)) {
    for (const thread of await listArchivedForumThreads(channel.id)) {
      if (!channels.some((item) => item.id === thread.id)) channels.push(thread);
    }
  }

  const report = {
    scannedAt: new Date().toISOString(),
    guildId,
    lookbackHours,
    channels: [],
    messages: [],
  };

  for (const channel of channels) {
    const lastId = state.discord.lastMessageIds[channel.id];
    const after = isSnowflake(lastId) && BigInt(lastId) > BigInt(cutoff) ? lastId : cutoff;
    let messages = [];
    try {
      messages = await listMessages(channel.id, after);
    } catch (error) {
      console.error(`skip ${channel.id}: ${error.message}`);
      report.channels.push({
        id: channel.id,
        name: channel.name,
        kind: channelKind(channel.type),
        error: error.message,
        messages: 0,
      });
      continue;
    }
    const compact = messages.map((message) => ({
      id: message.id,
      channelId: channel.id,
      channelName: channel.name,
      channelKind: channelKind(channel.type),
      authorId: message.author?.id,
      author: message.author?.username,
      bot: Boolean(message.author?.bot),
      timestamp: message.timestamp,
      content: message.content ?? "",
      referencedMessageId: message.referenced_message?.id ?? null,
      attachments: (message.attachments ?? []).map((attachment) => attachment.url),
    }));
    report.messages.push(...compact);
    report.channels.push({
      id: channel.id,
      name: channel.name,
      kind: channelKind(channel.type),
      messages: compact.length,
      newestId: compact.at(-1)?.id ?? null,
    });
  }

  const outDir = path.join(root, "tmp", "maintainer");
  mkdirSync(outDir, { recursive: true });
  const stamp = report.scannedAt.replace(/[:.]/g, "-");
  const target = value("--json") ? path.resolve(root, value("--json")) : path.join(outDir, `discord-${stamp}.json`);
  mkdirSync(path.dirname(target), { recursive: true });
  writeFileSync(target, `${JSON.stringify(report, null, 2)}\n`);

  const withMessages = report.channels.filter((channel) => channel.messages > 0);
  console.log(`Scanned ${report.channels.length} channels/threads in guild ${guildId}.`);
  console.log(`Messages: ${report.messages.length} across ${withMessages.length} channels.`);
  for (const channel of withMessages) {
    console.log(`  #${channel.name} (${channel.kind}): ${channel.messages}`);
  }
  console.log(`Scan: ${path.relative(root, target)}`);
  console.log("Review the scan, reply with real mentions, then run `discord.mjs mark --scan <file>` to advance the cursor.");
}

function markCommand() {
  const scanFile = value("--scan");
  if (!scanFile) throw new Error("mark requires --scan <file>");
  const scan = JSON.parse(readFileSync(path.resolve(root, scanFile), "utf8"));
  const state = readState();
  for (const channel of scan.channels ?? []) {
    if (channel.newestId) state.discord.lastMessageIds[channel.id] = channel.newestId;
  }
  state.discord.lastScanAt = scan.scannedAt;
  writeState(state);
  console.log(`Updated ${Object.keys(state.discord.lastMessageIds).length} channel cursor(s) in tools/maintainer/STATE.json.`);
}

async function replyCommand() {
  const channelId = value("--channel");
  const messageId = value("--message");
  const userId = value("--user");
  const text = value("--text") ?? (value("--text-file") ? readFileSync(path.resolve(root, value("--text-file")), "utf8") : undefined);
  if (!channelId || !messageId || !userId || !text) {
    throw new Error("reply requires --channel <id> --message <id> --user <id> --text <text>");
  }
  const content = ensureMention(text, userId);
  const payload = {
    content,
    message_reference: { message_id: messageId, channel_id: channelId, fail_if_not_exists: false },
    allowed_mentions: { parse: [], users: [userId], replied_user: true },
  };
  if (flag("--dry-run")) {
    console.log(JSON.stringify(payload, null, 2));
    return;
  }
  const message = await api("POST", `/channels/${channelId}/messages`, payload);
  console.log(`Replied: https://discord.com/channels/${value("--guild") ?? defaultGuild ?? "@me"}/${channelId}/${message.id}`);
}

function selfTest() {
  const assert = (condition, message) => {
    if (!condition) throw new Error(`self-test failed: ${message}`);
  };
  assert(isSnowflake("123456789012345678"), "snowflake validation");
  assert(!isSnowflake("abc"), "snowflake rejection");
  assert(mention("123456789012345678") === "<@123456789012345678>", "mention format");
  assert(
    ensureMention("hello", "123456789012345678") === "<@123456789012345678> hello",
    "mention prepend",
  );
  assert(
    ensureMention("<@123456789012345678> hello", "123456789012345678") === "<@123456789012345678> hello",
    "mention dedupe",
  );
  const snowflake = snowflakeFromDate(new Date("2026-12-03T00:00:00Z"));
  assert(BigInt(snowflake) > 0n, "snowflake from date");
  assert(channelKind(0) === "text" && channelKind(15) === "forum", "channel kinds");
  console.log("discord self-test: PASS");
}

try {
  switch (command) {
    case "channels":
      await channelsCommand();
      break;
    case "scan":
      await scanCommand();
      break;
    case "mark":
      markCommand();
      break;
    case "reply":
      await replyCommand();
      break;
    case "self-test":
      selfTest();
      break;
    default:
      console.error("Usage: discord.mjs <channels|scan|mark|reply|self-test> [options]");
      process.exit(2);
  }
} catch (error) {
  console.error(`discord: ${error.message}`);
  process.exit(1);
}
