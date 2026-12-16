// An explicit pin survives process shutdown independently of the WebView's
// delayed localStorage flush. Keep this metadata in the local project profile,
// never in the shared paper library or in a project's working directory.
import type { ReadingPin } from "./theorySession";
import type { ChangeMode, StartMode } from "./readingPreferences";
import type { Revision } from "./researchHistory";
import type { Suggestion } from "./researchResume";

interface Position {
  paper: string;
  pin: ReadingPin | null;
  time: number;
}
interface Options {
  startup: StartMode;
  change: ChangeMode;
}
type Pointer = Pick<Revision,"path"|"id">;
const settings = new Map<string, Options>();
const pins = new Map<string, ReadingPin | null>();
const recovered = new Map<string, Suggestion>();
const recommendations = new Map<string, Suggestion>();
type Recommendation = {paper:string;suggestion:Suggestion};
const validSuggestion=(s?:Suggestion):s is Suggestion=>!!s&&[s.path,s.id,s.card,s.link].every(validPart=>valid(validPart));
const store = () => import("./researchStore").then(x => x.localResearch);
const docKey = (root:string, paper:string) => root + "::" + paper;
const valid = (value: unknown):value is string => typeof value === "string" && value.length>0;
const optionsOK = (value?: Options):value is Options => !!value &&
  ["resume","last","pinned"].includes(value.startup) && ["diff","notice","snapshot"].includes(value.change);
export const readingOptions = (root:string) => settings.get(root);
export const durablePin = (key:string) => pins.get(key);
export const recoveredPosition = (key:string) => recovered.get(key);
export const recommendedPosition = (key:string) => recommendations.get(key);
export async function rememberRecommendation(root:string,paper:string,s:Suggestion) {
  if (!validSuggestion(s) || !valid(paper)) return;
  const key=docKey(root,paper);
  const suggestion={card:s.card,link:s.link,id:s.id,path:s.path};
  if (typeof indexedDB!=="undefined") {
    const entry={key:["reading-suggestion",root,paper],value:{paper,suggestion}};
    // Never turn a successful code save into a failure over an optional hint.
    try {await (await store()).writePosition([entry]);} catch { /* In-memory for this session. */ }
  }
  recommendations.set(key,suggestion);
  recovered.delete(key);
}

export function legacyPosition(row:Revision | undefined, paper:string, pointer:Pointer):Suggestion|undefined {
  if (!row || row.status!=="saved" || row.kind!=="snapshot" || row.paper!==paper || row.id!==pointer.id ||
      row.path!==pointer.path || !valid(row.card) || !valid(row.link) || !valid(row.id) || !valid(row.path)) return;
  const card=row.registry?.regions.find(r=>r.id===row.card && r.theory.path===paper && !r.muted);
  const target=row.registry?.links.find(l=>l.id===row.link && l.regionId===row.card && !l.muted && l.code.path===row.path);
  if (!card || !target) return;
  return {card:row.card, link:row.link, path:row.path, id:row.id, recovered:true};
}

export function choosePinnedDocument(items:Position[], documents:string[]) {
  return items.filter(e=>e && documents.includes(e.paper) && valid(e.pin?.card) &&
    (e.pin?.link===undefined || valid(e.pin.link)) && Number.isFinite(e.time))
    .sort((a,b)=>b.time-a.time)[0]?.paper;
}

/** Called before the first document is mounted. A legacy pointer proves a
 * snapshot was made, not that auto-open was enabled. Offer a single click,
 * without silently restoring a cleared pin or writing a preference. */
export async function loadReadingSetup(root:string,documents:string[],fallback:string|undefined,isCurrent:()=>boolean) {
  if (!documents.length || typeof indexedDB==="undefined") return fallback;
  try {
    const db=await store();
    const [modes,items,suggestions]=await Promise.all([
      db.get<Options>("study",["reading-modes",root]),
      db.list<Position>("study", IDBKeyRange.bound(["reading-pin",root],["reading-pin",root,[]])),
      db.list<Recommendation>("study",IDBKeyRange.bound(["reading-suggestion",root],["reading-suggestion",root,[]])),
    ]);
    if (!isCurrent()) return fallback;
    const pref=optionsOK(modes)?modes:undefined;
    const first=pref?.startup==="pinned"?choosePinnedDocument(items,documents)??fallback:fallback;
    if (pref) settings.set(root,pref);
    else settings.delete(root);
    for (const paper of documents) {
      const key=docKey(root,paper);
      pins.delete(key);
      recommendations.delete(key);
      recovered.delete(key);
    }
    const available=new Set(documents);
    for (const entry of suggestions) {
      if (entry && available.has(entry.paper) && validSuggestion(entry.suggestion))
        recommendations.set(docKey(root,entry.paper),entry.suggestion);
    }
    for (const item of items) {
      if (!item || !available.has(item.paper) ||
        !(item.pin===null || (valid(item.pin?.card) && (item.pin.link===undefined || valid(item.pin.link))))) continue;
      pins.set(docKey(root,item.paper),item.pin);
    }
    if (first && !pins.has(docKey(root,first))) {
      const key=docKey(root,first);
      const pointer=await db.get<Pointer>("study",["resume",key]);
      if (pointer && valid(pointer.id) && valid(pointer.path)) {
        const row=await db.get<Revision>("history",[root,pointer.path,pointer.id]);
        const position=legacyPosition(row,first,pointer);
        if (isCurrent() && !pins.has(key) && position) recovered.set(key,position);
      }
    }
    return first;
  } catch {
    // A storage failure must not prevent opening the user's files.
    return fallback;
  }
}

export async function storeReadingModes(root:string,startup:StartMode,change:ChangeMode) {
  const modes={startup,change};
  if (!optionsOK(modes)) throw new Error("无效的启动设置。");
  if (typeof indexedDB!=="undefined") {
    await (await store()).writePosition([{key:["reading-modes",root],value:modes}]);
  }
  settings.set(root,modes);
  try {
    localStorage.setItem("heron.startMode:"+root,startup);
    localStorage.setItem("heron.resumeChanges:"+root,change);
  } catch (error) {
    if (typeof indexedDB==="undefined") { settings.delete(root); throw error; }
  }
}

export async function storeReadingPosition(root:string,paper:string,pin:ReadingPin|null,pointer?:Pointer) {
  const key=docKey(root,paper);
  const position:Position={paper,pin,time:Date.now()};
  if (typeof indexedDB!=="undefined") {
    await (await store()).writePosition([
      {key:["reading-pin",root,paper],value:position},
      // A later manual pin, even on the same card, must not reopen an old snapshot.
      {key:["resume",key],value:pointer??null},
    ]);
  }
  try {
    if (pin) localStorage.setItem("heron.reading-pin:"+key,JSON.stringify(pin));
    else localStorage.removeItem("heron.reading-pin:"+key);
  } catch (error) {
    if (typeof indexedDB==="undefined") throw error;
  }
  pins.set(key,pin);
  recovered.delete(key);
}
