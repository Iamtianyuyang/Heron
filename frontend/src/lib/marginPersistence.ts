import { readMarginPositions, type MarginPosition } from "./notePlacement";
import { localResearch } from "./researchStore";

// WebView2 may discard the last localStorage writes at process exit.
// Store only the local geometry, including an empty list on reset.
interface Snapshot {
  time: number;
  margins: [string, MarginPosition][];
}

export function marginTime(time: unknown): number {
  return typeof time === "number" && Number.isSafeInteger(time) && time>0 ? time : 0;
}

export async function newerMargins(session: string, time: number) {
  if (typeof indexedDB === "undefined") return;
  try {
    const saved=await localResearch.get<Snapshot>("study",["reading-margins",session]);
    if (!saved || !Array.isArray(saved.margins) || marginTime(saved.time)<=time) return;
    return {time:saved.time, positions:readMarginPositions(saved.margins)};
  } catch { return; } // The synchronous layout preference remains usable.
}

export async function storeMargins(session: string, time: number, positions: ReadonlyMap<string,MarginPosition>) {
  if (typeof indexedDB === "undefined") return;
  const value:Snapshot={time,margins:[...positions]};
  try { await localResearch.writePosition([{key:["reading-margins",session],value}]); }
  catch { /* The synchronous preference may still have been saved. */ }
}
