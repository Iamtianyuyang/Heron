const STORAGE_KEY = "heron.recent-opened";
const MAX_ENTRIES = 50;

type RecentTimes = Record<string, number>;

function normalizeRoot(value: string): string {
  return value.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
}

function read(): RecentTimes {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) {
      return {};
    }
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return {};
    }
    const entries: RecentTimes = {};
    for (const [key, value] of Object.entries(parsed)) {
      if (typeof value === "number" && Number.isFinite(value)) {
        entries[key] = value;
      }
    }
    return entries;
  } catch {
    return {};
  }
}

function write(entries: RecentTimes) {
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(entries));
  } catch {
    // The start page simply falls back to "最近打开" without a timestamp.
  }
}

export function recordRecentOpen(root: string) {
  if (!root) {
    return;
  }
  const entries = read();
  entries[normalizeRoot(root)] = Date.now();
  const kept = Object.entries(entries)
    .sort((a, b) => b[1] - a[1])
    .slice(0, MAX_ENTRIES);
  write(Object.fromEntries(kept));
}

export function recentOpenedLabel(root: string, now = Date.now()): string {
  const openedAt = read()[normalizeRoot(root)];
  if (!openedAt) {
    return "最近打开";
  }
  const minutes = Math.floor((now - openedAt) / 60_000);
  if (minutes < 1) {
    return "刚刚打开";
  }
  if (minutes < 60) {
    return `${minutes} 分钟前`;
  }
  const hours = Math.floor(minutes / 60);
  if (hours < 24) {
    return `${hours} 小时前`;
  }
  const days = Math.floor(hours / 24);
  if (days === 1) {
    return "昨天";
  }
  if (days < 30) {
    return `${days} 天前`;
  }
  const date = new Date(openedAt);
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${date.getFullYear()}-${month}-${day}`;
}
