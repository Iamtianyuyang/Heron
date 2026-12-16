import { computed, inject, onScopeDispose, ref, watch } from "vue";
import { BridgeKey } from "../lib/bridge";
import {
  extractCodeSymbols,
  hasCbmSourceExtension,
  outlineReportFromMemory,
  type CodeSymbolReport,
} from "../lib/codeSymbols";
import type { CodeMemoryOutline } from "../lib/types";
import { WorkspaceKey } from "./useWorkspace";

export type OutlineProvider = "memory" | "local" | "loading" | "unavailable" | "error";

interface CachedOutline {
  root: string;
  path: string;
  content: string;
  outline: CodeMemoryOutline;
}

/**
 * Code structure for the selected source file. codebase-memory-mcp is the
 * default provider; the local line parser is used while the index starts,
 * when the tool is unavailable, or for unsaved editor text.
 */
export function useCodeOutline(enabled: () => boolean = () => true) {
  const workspace = inject(WorkspaceKey)!;
  const bridge = inject(BridgeKey, null);
  const state = workspace.state;
  const remote = ref<CachedOutline | null>(null);
  const phase = ref<"idle" | "loading" | "ready" | "error">("idle");
  const error = ref<string | null>(null);
  let generation = 0;

  const source = computed(() => {
    const path = state.selectedPath;
    const file = state.file;
    if (!path || !file || file.path !== path || state.fileLoading) return null;
    return { root: state.project?.root ?? "", path, content: file.content };
  });

  const localReport = computed<CodeSymbolReport | null>(() =>
    source.value
      ? extractCodeSymbols(source.value.path, source.value.content)
      : null,
  );

  const memoryReport = computed<CodeSymbolReport | null>(() => {
    const now = source.value;
    const cached = remote.value;
    if (!now || !cached) return null;
    if (
      cached.root !== now.root ||
      cached.path !== now.path ||
      cached.content !== now.content
    ) {
      return null;
    }
    if (cached.outline.symbols.length === 0) {
      // Keep local declarations when the external outline is empty (for
      // example a partially parsed file or a language the local parser
      // covers). Non-source files keep the local empty state too.
      if (localReport.value && localReport.value.symbols.length > 0) return null;
      if (
        localReport.value?.language === "plain" &&
        !hasCbmSourceExtension(now.path)
      ) {
        return null;
      }
    }
    return outlineReportFromMemory(now.path, now.content, cached.outline);
  });

  const report = computed(() => memoryReport.value ?? localReport.value);

  const provider = computed<OutlineProvider>(() => {
    if (memoryReport.value) return "memory";
    if (phase.value === "loading") return "loading";
    if (phase.value === "error") {
      return error.value?.includes("未找到 codebase-memory-mcp")
        ? "unavailable"
        : "error";
    }
    return "local";
  });

  async function load(): Promise<void> {
    generation += 1;
    const ticket = generation;
    error.value = null;
    const now = source.value;
    const outline = bridge?.codeMemoryOutline;
    if (!enabled() || !now || !bridge || !outline) {
      phase.value = "idle";
      return;
    }
    phase.value = "loading";
    try {
      const result = await outline.call(bridge, now.path);
      if (ticket !== generation) return;
      const current = source.value;
      if (!current || current.root !== now.root || current.path !== now.path) {
        return;
      }
      remote.value = {
        root: now.root,
        path: now.path,
        content: now.content,
        outline: result,
      };
      phase.value = "ready";
    } catch (cause) {
      if (ticket !== generation) return;
      const current = source.value;
      if (!current || current.root !== now.root || current.path !== now.path) {
        return;
      }
      error.value = cause instanceof Error ? cause.message : String(cause);
      phase.value = "error";
    }
  }

  watch(
    () =>
      [
        state.project?.root ?? "",
        state.selectedPath ?? "",
        state.fileLoading,
        state.file,
        enabled(),
      ] as const,
    () => {
      void load();
    },
    { immediate: true },
  );

  const onSourceWritten = () => {
    if (enabled()) void load();
  };
  if (typeof window !== "undefined") {
    window.addEventListener("heron:source-written", onSourceWritten);
    onScopeDispose(() => window.removeEventListener("heron:source-written", onSourceWritten));
  }

  return { source, report, localReport, memoryReport, provider, error, reload: load };
}
