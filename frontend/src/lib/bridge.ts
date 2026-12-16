import type { InjectionKey } from "vue";
import { createTauriBridge } from "./tauriBridge";
import { installKnowledgeStore } from "./knowledgeLibrary";
import type { Bridge } from "./types";

export const BridgeKey: InjectionKey<Bridge> = Symbol("bridge");

const unavailableMessage = "请在 Heron 桌面应用中运行";

function unavailable<T>(): Promise<T> {
  return Promise.reject(new Error(unavailableMessage));
}

function createUnavailableBridge(): Bridge {
  return {
    mode: "unavailable",
    openProject: () => unavailable(),
    openProjectAt: () => unavailable(),
    openExampleProject: () => unavailable(),
    lookupResearch: () => unavailable(),
    createPaperProject: () => unavailable(),
    attachLibraryPdf: () => unavailable(),
    attachWritingImage: () => unavailable(),
    createProject: () => unavailable(),
    importProject: () => unavailable(),
    copyText: () => unavailable(),
    applyAgentChange: () => unavailable(),
    exportAlignment: () => unavailable(),
    openExternalUrl: () => unavailable(),
    searchProject: () => unavailable(),
    listRecentProjects: () => unavailable(),
    getOpenProject: () => unavailable(),
    closeProject: () => unavailable(),
    getProjectTree: () => unavailable(),
    readProjectFile: () => unavailable(),
    getSettings: () => unavailable(),
    updateSettings: () => unavailable(),
    updateAgentRuntime: () => unavailable(),
    updateAgentPermission: () => unavailable(),
    listLocalAgents: () => unavailable(),
    listAgentModels: () => unavailable(),
    listRuntimeCapabilities: () => unavailable(),
    listAgentCatalog: () => unavailable(),
    getAgentSettings: () => unavailable(),
    updateAgentSettings: () => unavailable(),
    probeAgent: () => unavailable(),
    runProjectAgent: () => unavailable(),
    cancelAgent: () => unavailable(),
    respondPermission: () => unavailable(),
    getCloseState: async () => ({ pending: false, phase: null, message: null }),
    confirmClose: async () => ({ pending: false, phase: null, message: null }),
    cancelClose: async () => {},
    onCloseRequested: async () => () => {},
    onCloseCancelled: async () => () => {},
    onCloseFailed: async () => () => {},
  };
}

export function createBridge(): Bridge {
  if ("__TAURI_INTERNALS__" in window) {
    const bridge=createTauriBridge();
    installKnowledgeStore(bridge);
    return bridge;
  }
  return createUnavailableBridge();
}
