import { Channel } from "@tauri-apps/api/core";
import {
  commands,
  type AgentAcpView_Serialize,
  type AgentEvent as AgentEventBinding,
  type ProjectView_Serialize,
  type SettingsView_Serialize,
} from "./bindings";
import type {
  AgentResult,
  Bridge,
  ProjectInfo,
  Settings,
} from "./types";

function toProject(view: ProjectView_Serialize): ProjectInfo {
  return {
    name: view.name,
    description: view.description,
    root: view.root,
    branch: view.branch,
    revision: view.revision,
    dirty: view.dirty,
    missingDirs: view.missing_dirs,
  };
}

function toSettings(view: SettingsView_Serialize): Settings {
  return {
    python: view.python,
    agentProgram: view.agent_program,
    agentArgs: view.agent_args,
    dataDir: view.data_dir,
    pluginsRoot: view.plugins_root,
    version: view.version,
  };
}

function toResult(view: AgentAcpView_Serialize): AgentResult {
  return {
    text: view.text,
    stopReason: view.stop_reason,
    notices: view.notices,
    changes: view.changes.map((change) => ({
      path: change.path,
      oldText: change.old_text,
      newText: change.new_text,
    })),
  };
}

function nullIfEmpty(value: string): string | null {
  const trimmed = value.trim();
  return trimmed ? trimmed : null;
}

export function createTauriBridge(): Bridge {
  return {
    mode: "tauri",
    canOpenExample: import.meta.env.DEV,
    async openProject() {
      const view = await commands.openProject();
      return view ? toProject(view) : null;
    },
    async openExampleProject() {
      return toProject(await commands.openExampleProject());
    },
    async getOpenProject() {
      const view = await commands.getOpenProject();
      return view ? toProject(view) : null;
    },
    async closeProject() {
      await commands.closeProject();
    },
    async getProjectTree() {
      const tree = await commands.getProjectTree();
      return {
        entries: tree.entries.map((entry) => ({
          path: entry.path,
          kind: entry.kind === "dir" ? "dir" : "file",
          size: entry.size ?? null,
        })),
        truncated: tree.truncated,
      };
    },
    async readProjectFile(path: string) {
      return await commands.readProjectFile(path);
    },
    async getSettings() {
      return toSettings(await commands.getSettings());
    },
    async updateSettings(input) {
      return toSettings(
        await commands.updateSettings(
          nullIfEmpty(input.python),
          nullIfEmpty(input.agentProgram),
          input.agentArgs,
        ),
      );
    },
    async runProjectAgent(prompt, onEvent) {
      const channel = new Channel<AgentEventBinding>();
      channel.onmessage = (event) => {
        onEvent({ kind: event.kind, value: event.value });
      };
      return toResult(await commands.runProjectAgentAcp(prompt, channel));
    },
    async cancelAgent() {
      await commands.cancelAgentAcp();
    },
    async respondPermission(id, optionId) {
      await commands.respondAgentPermission(id, optionId);
    },
  };
}
