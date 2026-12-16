import { computed, onBeforeUnmount, reactive, ref, watch } from "vue";
import type { WorkspaceApi } from "./useWorkspace";
import type { Bridge, TheoryLinksFile } from "../lib/types";
import { recommendPosition, saveSuggestion, savedRange } from "../lib/researchResume";
import {resolveCodeRange} from "../lib/resolveCodeRange";
import { editableText, writeProjectText } from "../lib/projectText";
import { revision, writeRevision } from "../lib/researchHistory";
import { errorMessage } from "../lib/errors";

interface Draft { base: string; text: string }

export function useSourceDrafts(workspace: WorkspaceApi, bridge: Bridge, registry?:()=>TheoryLinksFile|undefined) {
  const { state } = workspace;
  const root = state.project?.root ?? "";
  const drafts = reactive(new Map<string, Draft>());
  const messages = reactive(new Map<string, string>());
  const pending = reactive(new Set<string>());
  const discardPath = ref("");
  const path = computed(() => state.file?.path ?? "");
  const editable = computed(() => Boolean(bridge?.applyAgentChange && root &&
    state.project?.root === root && !state.fileLoading && path.value === state.selectedPath && editableText(path.value)));
  const dirty = computed(() => drafts.has(path.value));
  const key = (name: string) => "heron.draft:" + JSON.stringify([root, name]);
  const timers = new Map<string, number>();

  function flush(name: string) {
    clearTimeout(timers.get(name));
    timers.delete(name);
    try {
      const draft = drafts.get(name);
      if (draft) localStorage.setItem(key(name), JSON.stringify(draft));
      else localStorage.removeItem(key(name));
    } catch {
      messages.set(name, "无法缓存草稿，请在离开前保存。");
    }
  }
  function flushAll() { for (const name of timers.keys()) flush(name); }
  window.addEventListener("beforeunload", flushAll);
  onBeforeUnmount(() => {
    window.removeEventListener("beforeunload", flushAll);
    flushAll();
  });

  watch(() => state.file, file => {
    discardPath.value = "";
    if (!file || !bridge?.applyAgentChange || state.project?.root !== root || !editableText(file.path)) return;
    const name = file.path;
    if (!drafts.has(name)) {
      try {
        const cached = JSON.parse(localStorage.getItem(key(name)) ?? "null");
        if (typeof cached?.base === "string" && typeof cached.text === "string") drafts.set(name, cached);
      } catch { /* Keep the on-disk text available. */ }
    }
    const draft = drafts.get(name);
    if (!draft) return;
    if (draft.text === file.content) {
      drafts.delete(name);
      flush(name);
      return;
    }
    messages.set(name, draft.base === file.content ? "已恢复本地草稿" : "磁盘文件已更改，当前显示本地草稿。");
    file.content = draft.text;
  }, { immediate: true, flush: "sync" });

  function change(name: string, text: string) {
    const file = state.file;
    if (!editable.value || !file || name !== file.path) return;
    const base = drafts.get(name)?.base ?? file.content;
    messages.delete(name);
    discardPath.value = "";
    if (text === base && !pending.has(name)) drafts.delete(name);
    else drafts.set(name, { base, text });
    file.content = text;
    clearTimeout(timers.get(name));
    timers.set(name, window.setTimeout(() => flush(name), 250));
  }

  async function save() {
    const name = path.value;
    const draft = drafts.get(name);
    if (!editable.value || !draft || pending.has(name)) return;
    pending.add(name);
    messages.delete(name);
    discardPath.value = "";
    try {
      let recorded = true;
      if (bridge.mode === "tauri" && state.project) {
        const row = revision(state.project, name, draft.base, draft.text, state.theoryPath ?? "", state.activeLine, "save");
        row.selection = state.codeSelection ? { ...state.codeSelection } : null;
        const links=registry?.();
        const hint=links&&recommendPosition(row,links);
        if (hint) {
          row.card=hint.card;
          row.link=hint.link;
          const code=links?.links.find(l=>l.id===hint.link)?.code;
          if (code) {
            const located=resolveCodeRange(row.before,code);
            row.range=savedRange(row.before,row.after,located.start,located.end);
          }
        }
        recorded = await writeRevision(bridge, root, row);
        if (recorded && hint && state.project?.root===root) await saveSuggestion(root,row.paper,hint);
      } else await writeProjectText(bridge, root, name, draft.base, draft.text);
      const latest = drafts.get(name);
      if (latest && latest.text !== draft.text) latest.base = draft.text;
      else {
        drafts.delete(name);
        messages.set(name, recorded ? "已保存" : "文件已保存，历史记录有待核对。");
      }
      flush(name);
      if (state.project?.root === root && state.theoryPath === name) workspace.selectTheory(name);
    } catch (cause) {
      messages.set(name, errorMessage(cause));
    } finally {
      pending.delete(name);
    }
  }

  async function discard() {
    const name = path.value;
    if (!dirty.value || pending.has(name)) return;
    if (discardPath.value !== name) { discardPath.value = name; return; }
    pending.add(name);
    try {
      const original = drafts.get(name);
      const disk = await bridge.readProjectFile(name);
      if (state.project?.root !== root || path.value !== name || original !== drafts.get(name)) return;
      drafts.delete(name);
      messages.delete(name);
      discardPath.value = "";
      flush(name);
      state.file = disk;
    } catch (cause) {
      messages.set(name, errorMessage(cause));
    } finally { pending.delete(name); }
  }
  return { editable, dirty, drafts, messages, pending, discardPath, change, save, discard };
}
