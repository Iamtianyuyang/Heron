import { readingOptions } from "./researchPins";
export const strokes = { auto: "自动疏密", focus: "只显示当前组", all: "显示全部", hidden: "隐藏连线" };
export const scrollModes = { independent: "独立滚动", paper: "论文带动源码", both: "双向跟随" };
export const startModes = {
  resume: "恢复画面并显示继续研究",
  last: "仅恢复上次画面",
  pinned: "直接回到固定的研究位置",
};
export const changeModes={
  diff:"打开最新版并对照变化",
  notice:"只提示变化",
  snapshot:"先看只读快照",
};
export type ChangeMode=keyof typeof changeModes;
export function changePreference(root:string):ChangeMode{
  const pref = readingOptions(root);
  if (pref) return pref.change;
  try {
    const saved=localStorage.getItem("heron.resumeChanges:"+root);
    if(saved&&Object.hasOwn(changeModes,saved))return saved as ChangeMode;
  }catch{ /* Use the standard comparison. */ }
  return "diff";
}
export type StartMode=keyof typeof startModes;
export function startPreference(root:string):StartMode {
  const pref = readingOptions(root);
  if (pref) return pref.startup;
  try {
    const value=localStorage.getItem("heron.startMode:"+root);
    if (value && Object.hasOwn(startModes,value)) return value as StartMode;
  } catch { /* session default */ }
  return "resume";
}
export type StrokeMode = keyof typeof strokes;
export type ScrollMode = keyof typeof scrollModes;
export function readingPreferences(root: string) {
  const key = "heron.reading.options:" + root;
  let lines: StrokeMode = "auto";
  let scroll: ScrollMode = "independent";
  let locked=false;
  try {
    const value = JSON.parse(localStorage.getItem(key) ?? "{}");
    if (Object.hasOwn(strokes, value.lines)) lines = value.lines;
    if (Object.hasOwn(scrollModes, value.scroll)) scroll = value.scroll;
    locked=value.locked===true;
  } catch { /* Private windows still have usable defaults. */ }
  return { lines, scroll, locked, key };
}

export function compactLines(mode: StrokeMode, endpoints: Array<[number, number]>) {
  if (mode !== "auto") return mode === "focus";
  return endpoints.length > 3 || endpoints.some(([x, y], i) =>
    endpoints.slice(0, i).some(([a, b]) => (x - a) * (y - b) < 0));
}
