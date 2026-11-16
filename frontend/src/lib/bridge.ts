import type { Bridge } from "./types";

const message = "请在 Heron 桌面应用中打开项目。";

function unavailable(): never {
  throw new Error(message);
}

export async function createBridge(): Promise<Bridge> {
  if ("__TAURI_INTERNALS__" in window) {
    const { createTauriBridge } = await import("./tauriBridge");
    return createTauriBridge();
  }
  if (import.meta.env.DEV) {
    const { createPreviewBridge } = await import("../preview/previewBridge");
    return createPreviewBridge();
  }
  return {
    mode: "unavailable",
    canOpenExample: false,
    async openProject() {
      unavailable();
    },
    async openExampleProject() {
      unavailable();
    },
    async getOpenProject() {
      unavailable();
    },
    async closeProject() {
      unavailable();
    },
    async getProjectTree() {
      unavailable();
    },
    async readProjectFile() {
      unavailable();
    },
    async getSettings() {
      unavailable();
    },
    async updateSettings() {
      unavailable();
    },
    async runProjectAgent() {
      unavailable();
    },
    async cancelAgent() {
      unavailable();
    },
    async respondPermission() {
      unavailable();
    },
  };
}
