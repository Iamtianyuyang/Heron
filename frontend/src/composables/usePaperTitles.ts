import { onBeforeUnmount, shallowRef, watch } from "vue";
import { localResearch } from "../lib/researchStore";
import type { WorkspaceState } from "./useWorkspace";

interface PaperTitle { path:string; title:string; id:string; name:string }

/** Keep the actual filenames in the explorer and path tooltips. Never
 * resolve paper titles by a partial hash across other projects. */
export function usePaperTitles(state:WorkspaceState) {
  const titles = shallowRef(new Map<string,string>());
  let request = 0;
  async function refresh() {
    const turn = ++request;
    const root = state.project?.root;
    if (!root || typeof IDBKeyRange === "undefined") return;
    const range = IDBKeyRange.bound(["paper-title",root],["paper-title",root,[]]);
    const records = await localResearch.list<PaperTitle>("study",range).catch(() => []);
    if (turn !== request) return;
    const next = new Map<string,string>();
    for (const item of records) {
      const {path,title,id} = item;
      if (!title || !id || !path) continue;
      if (path === "papers/paper-" + id.slice(0,16) + ".pdf") next.set(path,title);
      else if (path.startsWith("theory/paper-" + id.slice(0,16) + "-") && path.endsWith(".md")) {
        next.set(path,"笔记 · " + title);
      }
    }
    titles.value=next;
  }
  watch(() => state.project?.root, () => {
    titles.value=new Map();
    void refresh();
  }, {immediate:true});
  window.addEventListener("heron-paper-titles-changed",refresh);
  onBeforeUnmount(() => {
    request++;
    window.removeEventListener("heron-paper-titles-changed",refresh);
  });
  return titles;
}
