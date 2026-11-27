<script setup lang="ts">
import { computed, inject, nextTick, ref, watch } from "vue";
import {
  AGENT_RUNTIMES,
  AgentSessionKey,
} from "../composables/useAgentSession";
import { BridgeKey } from "../lib/bridge";
import { errorMessage } from "../lib/errors";
import type { LocalAgent } from "../lib/types";

const agent = inject(AgentSessionKey)!;
const bridge = inject(BridgeKey)!;
const { state } = agent;

const program = ref("");
const args = ref("");
const runtime = ref(AGENT_RUNTIMES[0]?.id ?? "codex");
const model = ref("");
const scanning = ref(false);
const probing = ref(false);
const probeResult = ref<{ ok: boolean; text: string } | null>(null);

const RUNTIME_BY_AGENT: Record<string, string> = {
  codex: "codex",
  claude: "claude",
  opencode: "opencode",
  kimi: "kimi",
  pi: "pi",
  gemini: "gemini",
  qwen: "qwen",
  copilot: "copilot",
  goose: "goose",
  droid: "droid",
  cline: "cline",
  cursor: "cursor",
};

// Mirrors RuntimeDef::flags: the backend adds these itself, so the field stays empty.
const RUNTIME_FLAGS: Record<string, string> = {
  opencode: "acp",
  kimi: "acp",
  gemini: "--acp",
  qwen: "--acp",
  copilot: "--acp",
  goose: "acp",
  droid: "exec --output-format acp",
  cline: "--acp",
  cursor: "acp",
};

const argsList = () =>
  args.value
    .split("\n")
    .map((value) => value.trim())
    .filter(Boolean);

const currentModel = computed(
  () => state.agentModels.find((item) => item.current) ?? null,
);
const runtimeFlags = computed(() => RUNTIME_FLAGS[runtime.value] ?? "");

function refreshModels() {
  void agent.refreshModels(runtime.value, program.value, argsList());
}

watch(
  () => [state.settingsOpen, state.settings],
  () => {
    if (state.settingsOpen) {
      program.value = state.settings?.agentProgram ?? "";
      args.value = state.settings?.agentArgs.join("\n") ?? "";
      model.value = state.settings?.agentModel ?? "";
      runtime.value =
        state.settings?.agentRuntime ?? AGENT_RUNTIMES[0]?.id ?? "codex";
      probeResult.value = null;
      refreshModels();
    }
  },
  { immediate: true },
);

function onRuntimeChange(event: Event) {
  runtime.value = (event.target as HTMLSelectElement).value;
  model.value = "";
  probeResult.value = null;
  agent.clearModels();
}

function fillAgent(item: LocalAgent) {
  program.value = item.path;
  args.value = "";
  model.value = "";
  probeResult.value = null;
  const detected = RUNTIME_BY_AGENT[item.id];
  if (detected) {
    runtime.value = detected;
  }
  void nextTick(refreshModels);
}

async function scan() {
  scanning.value = true;
  try {
    await agent.refreshAgents(true);
  } finally {
    scanning.value = false;
  }
}

async function probe() {
  probing.value = true;
  probeResult.value = null;
  try {
    const result = await bridge.probeAgent(
      runtime.value,
      program.value,
      argsList(),
      model.value.trim(),
    );
    probeResult.value = {
      ok: result.ok,
      text: result.ok ? result.text.trim() : (result.error ?? "连接失败"),
    };
  } catch (cause) {
    probeResult.value = { ok: false, text: errorMessage(cause) };
  } finally {
    probing.value = false;
  }
}

async function save() {
  await agent.saveSettings(
    program.value,
    argsList(),
    runtime.value,
    model.value.trim(),
  );
}
</script>

<template>
  <div class="agent-settings-backdrop" @mousedown.self="agent.closeSettings">
    <section class="agent-settings" role="dialog" aria-modal="true" aria-labelledby="agent-settings-title">
      <header class="agent-settings-head">
        <h2 id="agent-settings-title">Coding Agent 设置</h2>
        <button class="icon-button" type="button" aria-label="关闭 Agent 设置" title="关闭" @click="agent.closeSettings">
          <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true">
            <path d="m6.5 6.5 11 11M17.5 6.5l-11 11" />
          </svg>
        </button>
      </header>
      <div class="agent-settings-body">
        <p class="agent-settings-help">
          Agent 通过本地运行时在打开的项目目录内运行。先选择运行时，再填写
          可执行文件和参数；参数每行一个。解释是协助，不是验证结论。
        </p>
        <label class="settings-field">
          <span>运行时</span>
          <select v-model="runtime" @change="onRuntimeChange">
            <option
              v-for="item in AGENT_RUNTIMES"
              :key="item.id"
              :value="item.id"
            >
              {{ item.label }}
            </option>
          </select>
        </label>
        <label class="settings-field">
          <span>Agent 程序</span>
          <input v-model="program" type="text" spellcheck="false" placeholder="可执行文件或解释器路径" />
        </label>
        <label class="settings-field">
          <span>参数</span>
          <textarea v-model="args" rows="3" spellcheck="false" placeholder="每行一个参数" />
          <p v-if="runtimeFlags" class="agent-settings-help">
            运行时自动附加 {{ runtimeFlags }}，参数里无需重复。
          </p>
          <p v-else-if="runtime === 'acp'" class="agent-settings-help">
            自定义 ACP 需要自己填写适配器的 ACP 启动参数。
          </p>
        </label>
        <label class="settings-field">
          <span>模型</span>
          <div
            class="model-field"
            :data-models-state="
              state.agentModelsLoading
                ? 'loading'
                : state.agentModelsError
                  ? 'error'
                  : state.agentModelsFetched
                    ? 'ready'
                    : 'idle'
            "
          >
            <input
              v-model="model"
              type="text"
              list="agent-model-options"
              spellcheck="false"
              placeholder="留空使用 Agent 默认模型"
            />
            <button
              class="secondary-button is-small"
              type="button"
              :disabled="state.agentModelsLoading || !program.trim()"
              @click="refreshModels"
            >
              {{ state.agentModelsLoading ? "读取中…" : "读取模型" }}
            </button>
          </div>
          <datalist id="agent-model-options">
            <option
              v-for="item in state.agentModels"
              :key="item.id"
              :value="item.id"
              :data-current="item.current ? 'true' : null"
            >
              {{ item.name }}{{ item.current ? "（当前默认）" : "" }}
            </option>
          </datalist>
          <p v-if="state.agentModelsLoading" class="agent-settings-help">
            正在读取可用模型…
          </p>
          <p v-else-if="state.agentModelsError" class="inline-error" role="alert">
            {{ state.agentModelsError }}
          </p>
          <p v-else-if="!state.agentModelsFetched && program" class="agent-settings-help">
            点击“读取模型”加载当前运行时的模型；也可手动输入模型 ID，留空使用默认。
          </p>
          <p v-else-if="state.agentModels.length === 0" class="agent-settings-help">
            该运行时未提供模型列表；可手动输入模型 ID，留空使用默认。
          </p>
          <p v-else-if="!model && currentModel" class="agent-settings-help">
            当前默认：{{ currentModel.name }}
          </p>
        </label>
        <div class="detected-agents">
          <div class="detected-head">
            <p class="detected-title">检测到的本机命令</p>
            <button
              class="secondary-button is-small"
              type="button"
              :disabled="scanning"
              @click="scan"
            >
              {{ scanning ? "扫描中…" : "扫描本机" }}
            </button>
          </div>
          <p class="agent-settings-help">
            只作路径参考；这里只检测可执行命令，不验证它是否支持当前运行时。
          </p>
          <p v-if="!state.localAgents.length" class="agent-settings-help">
            没有找到已知命令；填写程序路径，或点“扫描本机”再试。
          </p>
          <button
            v-for="item in state.localAgents"
            :key="item.id"
            class="detected-agent"
            type="button"
            :title="item.path"
            @click="fillAgent(item)"
          >
            <span class="detected-name">{{ item.name }}</span>
            <span class="detected-command">{{ item.command }}</span>
            <span class="detected-path">{{ item.path }}</span>
          </button>
        </div>
        <p v-if="state.error" class="inline-error" role="alert">{{ state.error }}</p>
        <p v-if="probeResult" class="probe-result" :data-ok="probeResult.ok ? 'true' : null" role="status">
          {{ probeResult.ok ? `连接成功：${probeResult.text}` : `连接失败：${probeResult.text}` }}
        </p>
      </div>
      <footer class="agent-settings-foot">
        <span class="agent-small-note">只保存程序与参数；不安装或登录 Agent。</span>
        <button class="secondary-button" type="button" :disabled="probing || !program.trim()" @click="probe">
          {{ probing ? "连接中…" : "测试连接" }}
        </button>
        <button class="secondary-button" type="button" :disabled="state.settingsSaving" @click="agent.closeSettings">
          取消
        </button>
        <button class="primary-button" type="button" :disabled="state.settingsSaving" @click="save">
          {{ state.settingsSaving ? "保存中…" : "保存" }}
        </button>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.model-field {
  display: flex;
  align-items: center;
  gap: 6px;
}

.model-field input {
  min-width: 0;
  flex: 1;
}

.model-field .secondary-button {
  flex: none;
}

.detected-head {
  display: flex;
  align-items: center;
  gap: 8px;
}

.detected-head .detected-title {
  flex: 1;
}

.probe-result {
  margin: 10px 0 0;
  padding: 6px 8px;
  border: 1px solid #e2dbe6;
  border-radius: 4px;
  background: var(--shell);
  color: var(--ink);
  font-size: 10.5px;
  line-height: 1.5;
  white-space: pre-wrap;
}

.probe-result[data-ok="true"] {
  border-color: #cfe0d4;
  background: #f1f7f2;
}
</style>
