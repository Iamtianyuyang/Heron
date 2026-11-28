import { Channel } from "@tauri-apps/api/core";
import {
  commands,
  type AgentEvent as AgentEventBinding,
  type ProjectView_Serialize,
  type RecentProjectView,
  type SettingsView_Serialize,
} from "./bindings";
import type {
  AgentModel,
  AgentResult,
  AppSettings,
  Bridge,
  LocalAgent,
  MemoryObservation,
  MemoryStatus,
  ProjectEntry,
  ProjectInfo,
  ProjectTree,
  RecentProject,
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

function toRecent(view: RecentProjectView): RecentProject {
  return {
    root: view.root,
    name: view.name,
    available: view.available,
  };
}

function toSettings(view: SettingsView_Serialize): AppSettings {
  return {
    python: view.python,
    agentProgram: view.agent_program,
    agentRuntime: view.agent_runtime,
    agentArgs: view.agent_args,
    agentModel: view.agent_model,
    agentPermission: view.agent_permission,
    dataDir: view.data_dir,
    pluginsRoot: view.plugins_root,
    version: view.version,
  };
}

function toEntry(entry: { path: string; kind: string; size: number | null }): ProjectEntry {
  return {
    path: entry.path,
    kind: entry.kind === "dir" ? "dir" : "file",
    size: entry.size ?? null,
  };
}

function toTree(tree: { entries: ProjectEntry[]; truncated: boolean }): ProjectTree {
  return {
    entries: tree.entries.map(toEntry),
    truncated: tree.truncated,
  };
}

function memoryStatusView(
  view: Awaited<ReturnType<typeof commands.memoryStatus>>,
): MemoryStatus {
  return {
    binary: view.binary ?? null,
    version: view.version ?? null,
    daemon: view.daemon,
    port: view.port ?? null,
    piPackage: view.pi_package ?? null,
    piSettings: view.pi_settings ?? null,
    project: view.project ?? null,
    error: view.error ?? null,
  };
}

function memoryObservationView(view: {
  id: number;
  type: string;
  title: string;
  content: string;
  project: string;
  scope: string;
  created_at: string;
}): MemoryObservation {
  return {
    id: view.id,
    type: view.type,
    title: view.title,
    content: view.content,
    project: view.project,
    scope: view.scope,
    createdAt: view.created_at,
  };
}

export function createTauriBridge(): Bridge {
  return {
    mode: "tauri",
    async openProject() {
      const view = await commands.openProject();
      return view ? toProject(view) : null;
    },
    async openProjectAt(root) {
      return toProject(await commands.openProjectAt(root));
    },
    async listRecentProjects() {
      return (await commands.listRecentProjects()).map(toRecent);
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
      return toTree({
        entries: tree.entries.map((entry) => ({
          path: entry.path,
          kind: entry.kind === "dir" ? "dir" : "file",
          size: entry.size ?? null,
        })),
        truncated: tree.truncated,
      });
    },
    async readProjectFile(path) {
      return await commands.readProjectFile(path);
    },
    async getSettings() {
      return toSettings(await commands.getSettings());
    },
    async updateSettings(input) {
      const current = await commands.updateSettings(
        nullIfEmpty(input.python),
        nullIfEmpty(input.agentProgram),
        input.agentArgs,
        nullIfEmpty(input.agentModel),
      );
      return toSettings(current);
    },
    async updateAgentRuntime(runtime) {
      return toSettings(await commands.updateAgentRuntime(runtime));
    },
    async updateAgentPermission(permission) {
      return toSettings(await commands.updateAgentPermission(permission));
    },
    async listAgentModels(runtime, program, args) {
      return (await commands.listAgentModels(runtime, nullIfEmpty(program), args)).map(
        (model): AgentModel => ({
          id: model.id,
          name: model.name,
          current: model.current,
        }),
      );
    },
    async listLocalAgents(scan = false) {
      return (await commands.listLocalAgents(scan)).map((agent): LocalAgent => ({
        id: agent.id,
        name: agent.name,
        command: agent.command,
        path: agent.path,
      }));
    },
    async probeAgent(runtime, program, args, model) {
      const view = await commands.probeAgent(
        runtime,
        nullIfEmpty(program),
        args,
        nullIfEmpty(model),
      );
      return { ok: view.ok, text: view.text, error: view.error };
    },
    async runProjectAgent(prompt, onEvent) {
      const channel = new Channel<AgentEventBinding>();
      channel.onmessage = (event) => {
        onEvent({ kind: event.kind, value: event.value });
      };
      const view = await commands.runProjectAgent(prompt, channel);
      return {
        text: view.text,
        stopReason: view.stop_reason,
        notices: view.notices,
        changes: view.changes.map((change) => ({
          path: change.path,
          oldText: change.old_text,
          newText: change.new_text,
          applied: change.applied,
          toolCallId: change.tool_call_id ?? undefined,
        })),
      } satisfies AgentResult;
    },
    async cancelAgent() {
      await commands.cancelAgentAcp();
    },
    async resetAgentSession() {
      return commands.resetAgentSession();
    },
    async memoryStatus() {
      return memoryStatusView(await commands.memoryStatus());
    },
    async memoryStart() {
      return memoryStatusView(await commands.memoryStart());
    },
    async memoryStop() {
      return memoryStatusView(await commands.memoryStop());
    },
    async memoryInstallPi() {
      return commands.memoryInstallPi();
    },
    async memoryRecent(limit?: number) {
      const items = await commands.memoryRecent(limit ?? null);
      return items.map(memoryObservationView);
    },
    async memorySearch(query: string, limit?: number) {
      const items = await commands.memorySearch(query, limit ?? null);
      return items.map(memoryObservationView);
    },
    async respondPermission(id, optionId) {
      await commands.respondAgentPermission(id, optionId);
    },
  };
}

function nullIfEmpty(value: string): string | null {
  const trimmed = value.trim();
  return trimmed ? trimmed : null;
}
