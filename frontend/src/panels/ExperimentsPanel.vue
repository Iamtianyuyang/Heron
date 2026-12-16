<script setup lang="ts">
import {
  computed,
  defineAsyncComponent,
  inject,
  nextTick,
  ref,
  onBeforeUnmount,
  onMounted,
  watch,
} from "vue";
import { WorkspaceKey } from "../composables/useWorkspace";
import ExperimentMetrics from "../components/ExperimentMetrics.vue";
import ExperimentEnvironment from "../components/ExperimentEnvironment.vue";
import { environmentLabel, runFailureCopy } from "../lib/experimentEnvironment";
import {
  experimentDurationLabel,
  useExperiments,
} from "../composables/useExperiments";
import {
  createProjectRunAdapter,
  isPreviewableArtifact,
  projectRunCommandName,
  RUN_STATUS_LABELS,
  VALIDATION_STATUS_LABELS,
  type ExperimentArtifact,
  type ExperimentEvent,
  type ExperimentRun,
} from "../lib/projectRun";
import {
  parameterHint,
  type ExperimentParameter,
} from "../lib/experimentParameters";
import { basename, extensionOf, formatBytes } from "../lib/files";

const MarkdownView = defineAsyncComponent(
  () => import("../components/MarkdownView.vue"),
);

const workspace = inject(WorkspaceKey)!;
const adapter = createProjectRunAdapter();
const experiments = useExperiments(workspace, adapter);
const {
  state,
  parameters,
  runningRun,
  checkEnvironment,
  configureInterpreter,
  markInterpreterDraft,
  pickInterpreter,
  runDisabledReason,
  canRun,
  interfaceMissing,
} = experiments;

const experimentPaths = computed(() => workspace.state.experimentPaths);
const activeInfoPath = computed(() =>
  state.tab === "run" ? null : state.tab,
);
const infoFile = computed(() =>
  activeInfoPath.value && workspace.state.experimentPath === activeInfoPath.value
    ? workspace.state.experimentFile
    : null,
);
const infoLoading = computed(
  () =>
    activeInfoPath.value !== null &&
    (workspace.state.experimentPath !== activeInfoPath.value ||
      workspace.state.experimentLoading),
);
const infoError = computed(() =>
  activeInfoPath.value && workspace.state.experimentPath === activeInfoPath.value
    ? workspace.state.experimentError
    : null,
);

const environmentSummaryLabel = computed(() =>
  state.environmentPhase === "checking" ? "检查中" : environmentLabel(state.environment),
);

const capabilityLabel = computed(() => {
  if (adapter.kind === "unavailable") {
    return "执行器未接入";
  }
  if (state.configState === "ready") {
    return state.config?.runnerKind === "python"
      ? `运行环境 ${environmentSummaryLabel.value}`
      : "可执行文件运行器";
  }
  if (state.configState === "loading") {
    return "读取配置中";
  }
  if (state.configState === "missing") {
    return "无运行配置";
  }
  if (state.configState === "error") {
    return "配置读取失败";
  }
  return "执行器未接入";
});

const capabilityClass = computed(() => {
  if (state.configState === "error") {
    return "is-danger";
  }
  if (state.configState === "ready") {
    return "is-ok";
  }
  return "";
});

const viewport = ref<HTMLElement>();
const controls = ref<HTMLElement>();
const results = ref<HTMLElement>();
const gallery = ref<HTMLElement>();
const images = computed(() => state.artifacts.filter(isPreviewableArtifact));
const runDate = new Intl.DateTimeFormat("zh-CN", {
  year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false,
});
function when(run: ExperimentRun) {
  const time = run.startedAt ?? run.createdAt;
  return time == null || !Number.isFinite(new Date(time).valueOf()) ? "时间未知" : runDate.format(time);
}

function scrollToSection(section?: HTMLElement) {
  const panel = viewport.value;
  if (!panel || !controls.value) return;
  panel.scrollTop = section
    ? panel.scrollTop + section.getBoundingClientRect().top - controls.value.getBoundingClientRect().bottom - 8
    : 0;
}

function showResults() {
  scrollToSection(results.value);
  results.value?.focus({ preventScroll: true });
}

async function startRun() {
  const root = state.projectRoot;
  const previous = state.run?.id;
  await experiments.submit();
  await nextTick();
  if (root === state.projectRoot && state.run && state.run.id !== previous && state.run.id === state.runs[0]?.id) showResults();
}

async function preview(artifact: ExperimentArtifact) {
  const request = experiments.previewArtifact(artifact);
  await nextTick();
  scrollToSection(gallery.value);
  await request;
}

const fileNames = computed(() => {
  const counts = new Map<string, number>();
  for (const path of experimentPaths.value) {
    const name = basename(path);
    counts.set(name, (counts.get(name) ?? 0) + 1);
  }
  return counts;
});

const resultsEmptyNote = computed(() => {
  if (adapter.kind === "unavailable") {
    return "项目运行记录接口未接入；这里不会显示模拟状态、耗时或图表。";
  }
  if (state.configState === "missing") {
    return "项目没有注册运行配置，运行入口保持不可用。";
  }
  return "运行实验后，这里会显示真实状态、运行 ID、参数快照、执行环境与产物。";
});

const isRunActive = computed(() => {
  const status = state.run?.status;
  return status === "queued" || status === "running";
});

const LIVE_EVENT_LIMIT = 256;

const runnerHelp =
  "运行只使用后端已注册的 Runner；README 与脚本中的命令行不会被自动执行。";

const hasDetailErrors = computed(() =>
  Object.values(state.detailErrors).some((value) => Boolean(value)),
);

const failureCopy = computed(() => {
  const run = state.run;
  if (!run) return null;
  if (run.failure) return runFailureCopy(run.failure, state.config?.parameters.map((item) => item.name) ?? []);
  if (run.error) return { title: run.error.split(String.fromCharCode(10))[0], detail: "展开下方 stdout / stderr 查看详情。" };
  return null;
});

function openRunLog() {
  const detail = document.querySelector(".exp-run-detail");
  const details = detail?.querySelectorAll("details");
  const logs = details?.[details.length - 1];
  if (logs) {
    logs.open = true;
    logs.scrollIntoView({ block: "nearest" });
  }
}

const latestProgress = computed(() => {
  for (let index = state.events.length - 1; index >= 0; index -= 1) {
    const event = state.events[index];
    if (event.progress !== null) {
      return Math.round(event.progress * 100);
    }
  }
  return null;
});

let mounted = false;

onMounted(() => {
  mounted = true;
  experiments.start();
});

onBeforeUnmount(() => {
  experiments.dispose();
});

watch(
  () => experimentPaths.value,
  (paths) => {
    if (state.tab !== "run" && !paths.includes(state.tab)) {
      experiments.setTab("run");
    }
  },
);

watch(
  () => workspace.state.experimentPath,
  (path, previous) => {
    if (!mounted || !path || path === previous) {
      return;
    }
    experiments.setTab(path);
  },
);

function openInfo(path: string) {
  experiments.setTab(path);
  if (workspace.state.experimentPath !== path) {
    workspace.selectExperiment(path);
  }
}

function retryInfo() {
  if (activeInfoPath.value) {
    workspace.selectExperiment(activeInfoPath.value);
  }
}

function statusLabel(status: string): string {
  if (status === "idle") {
    return "无运行";
  }
  return RUN_STATUS_LABELS[status] ?? status;
}

function validationLabel(status: string | null): string {
  if (!status) {
    return "未验证";
  }
  return VALIDATION_STATUS_LABELS[status] ?? status;
}

function statusClass(status: string): string {
  if (status === "succeeded") {
    return "is-ok";
  }
  if (status === "failed") {
    return "is-danger";
  }
  if (status === "queued" || status === "running") {
    return "is-active";
  }
  return "";
}

function validationClass(status: string | null): string {
  if (status === "passed") {
    return "is-ok";
  }
  if (status === "failed") {
    return "is-danger";
  }
  return "";
}

function durationLabel(run: ExperimentRun): string | null {
  return experimentDurationLabel(run);
}

function prettyJson(text: string | null): string {
  if (!text) {
    return "—";
  }
  try {
    return JSON.stringify(JSON.parse(text), null, 2);
  } catch {
    return text;
  }
}

function revisionLabel(run: ExperimentRun): string {
  const revision = run.revision ? run.revision.slice(0, 12) : "—";
  return run.dirty ? `${revision} · 有改动` : revision;
}

function artifactType(artifact: ExperimentArtifact): string {
  const extension = extensionOf(artifact.path);
  return extension ? extension.toUpperCase() : "文件";
}

function canPreview(artifact: ExperimentArtifact): boolean {
  return isPreviewableArtifact(artifact);
}

function eventText(event: ExperimentEvent): string {
  if (event.message) {
    return event.message;
  }
  if (event.progress !== null) {
    return `${Math.round(event.progress * 100)}%`;
  }
  return "—";
}

const EVENT_TYPE_LABELS: Record<string, string> = {
  progress: "进度",
  message: "消息",
  warning: "警告",
  error: "错误",
};

function eventTypeLabel(type: string): string {
  return EVENT_TYPE_LABELS[type] ?? type;
}

function onTextInput(name: string, event: Event) {
  experiments.updateDraft(name, (event.target as HTMLInputElement).value);
}

function onBooleanInput(name: string, event: Event) {
  experiments.updateDraft(name, (event.target as HTMLInputElement).checked);
}

function inputValue(parameter: ExperimentParameter): string {
  const value = state.draft[parameter.name];
  return typeof value === "string" ? value : "";
}
</script>

<template>
  <section class="center-view experiments-view" aria-label="实验">
    <header class="view-head exp-head">
      <h1>{{ state.config?.experimentName || workspace.state.project?.name || "实验" }}</h1>
      <span class="exp-chip exp-capability" :class="capabilityClass">
        {{ capabilityLabel }}
      </span>
    </header>

    <div class="exp-tabs" role="tablist" aria-label="实验视图">
      <button
        class="exp-tab"
        :class="{ 'is-active': state.tab === 'run' }"
        type="button"
        role="tab"
        :aria-selected="state.tab === 'run'"
        @click="experiments.setTab('run')"
      >
        运行
      </button>
      <button
        v-for="path in experimentPaths"
        :key="path"
        class="exp-tab"
        :class="{ 'is-active': state.tab === path }"
        type="button"
        role="tab"
        :aria-selected="state.tab === path"
        :title="path"
        @click="openInfo(path)"
      >
        {{ (fileNames.get(basename(path)) ?? 0) > 1 ? path : basename(path) }}
      </button>
    </div>

    <div ref="viewport" class="exp-body" data-testid="experiment-result-viewport">
      <div v-if="state.tab === 'run'" class="exp-view">
        <div ref="controls" class="exp-sticky-controls">
          <div class="exp-section-head">
            <div class="exp-run-row">
              <button type="button" class="text-button" @click="scrollToSection()">调整参数</button>
              <button type="button" class="secondary-button" :disabled="!state.runs.length" @click="showResults">查看结果</button>
              <span class="exp-chip" :class="statusClass(runningRun?.status ?? state.run?.status ?? 'idle')">
                {{ statusLabel(runningRun?.status ?? state.run?.status ?? "idle") }}
              </span>
            </div>
            <div class="exp-run-row">
              <button
                class="primary-button"
                type="button"
                :disabled="!canRun"
                :title="runDisabledReason ?? '运行实验'"
                :aria-describedby="runDisabledReason ? 'exp-run-reason' : undefined"
                @click="startRun"
              >
                运行实验
              </button>
              <button
                v-if="runningRun"
                class="secondary-button"
                type="button"
                :disabled="state.canceling"
                @click="experiments.cancel"
              >
                {{ state.canceling ? "取消中…" : "取消运行" }}
              </button>
              <button
                class="secondary-button"
                type="button"
                :disabled="state.submitting || runningRun !== null || adapter.kind === 'unavailable'"
                @click="experiments.refresh"
              >
                刷新
              </button>
            </div>
          </div>
          <p v-if="runningRun || runDisabledReason" id="exp-run-reason" class="exp-run-note exp-run-status-note" role="status">
            <template v-if="runningRun && state.run?.id !== runningRun.id">
              当前查看历史运行 {{ state.run?.id }}。取消操作只影响正在执行的 {{ runningRun.id }}。
            </template>
            <template v-else-if="runningRun && latestProgress !== null">
              进度 {{ latestProgress }}% · {{ runningRun.id }}
            </template>
            <template v-else>{{ runDisabledReason }}</template>
          </p>
          <p v-if="state.error" class="inline-error" role="alert">
            {{ state.error }}
            <button class="text-button" type="button" @click="experiments.clearError">关闭</button>
          </p>
        </div>

        <div class="exp-operation">
          <section class="exp-section" aria-labelledby="exp-params-title">
            <div class="exp-section-head">
              <h2 id="exp-params-title">参数设置</h2>
              <span class="exp-section-note">{{ parameters.length }} 项</span>
            </div>

            <p v-if="state.configState === 'loading'" class="exp-muted">
              正在读取项目运行配置…
            </p>

            <div v-else-if="state.configState === 'ready'" class="exp-config-ready">
              <dl class="exp-meta is-compact">
                <div>
                  <dt :title="runnerHelp">运行入口</dt>
                  <dd>{{ state.config?.runnerKind }} · {{ state.config?.entry }}</dd>
                </div>
                <div v-if="state.config?.timeoutSeconds">
                  <dt>超时</dt>
                  <dd>{{ state.config.timeoutSeconds }} 秒</dd>
                </div>
              </dl>

              <p v-if="parameters.length === 0" class="exp-muted">
                运行配置没有声明参数，可以直接运行。
              </p>
              <div v-else class="exp-fields">
                <div
                  v-for="parameter in parameters"
                  :key="parameter.name"
                  class="exp-field"
                >
                  <div class="exp-field-label">
                    <span class="exp-field-name">{{ parameter.name }}</span>
                    <span class="exp-field-hint">{{ parameterHint(parameter) }}</span>
                  </div>

                  <label
                    v-if="parameter.kind === 'boolean'"
                    class="exp-check"
                  >
                    <input
                      type="checkbox"
                      :checked="state.draft[parameter.name] === true"
                      @change="onBooleanInput(parameter.name, $event)"
                    />
                    <span>启用</span>
                  </label>

                  <select
                    v-else-if="parameter.kind === 'enum'"
                    class="exp-input"
                    :class="{ 'is-invalid': state.validation.errors[parameter.name] }"
                    :value="inputValue(parameter)"
                    :aria-label="parameter.name"
                    @change="onTextInput(parameter.name, $event)"
                  >
                    <option value="">未设置</option>
                    <option
                      v-for="option in parameter.options"
                      :key="option"
                      :value="option"
                    >
                      {{ option }}
                    </option>
                  </select>

                  <div v-else-if="parameter.kind === 'file'" class="exp-file">
                    <span class="exp-file-value">
                      {{ state.inputLabels[parameter.name] ?? "未选择文件" }}
                    </span>
                    <button
                      class="secondary-button is-small"
                      type="button"
                      :disabled="state.selectingInput === parameter.name"
                      @click="experiments.selectInput(parameter.name)"
                    >
                      {{ state.selectingInput === parameter.name ? "选择中…" : "选择文件" }}
                    </button>
                  </div>

                  <input
                    v-else
                    class="exp-input"
                    :class="{ 'is-invalid': state.validation.errors[parameter.name] }"
                    :type="parameter.kind === 'string' ? 'text' : 'number'"
                    :step="parameter.kind === 'integer' ? '1' : 'any'"
                    :min="parameter.minimum ?? undefined"
                    :max="parameter.maximum ?? undefined"
                    :value="inputValue(parameter)"
                    :aria-label="parameter.name"
                    spellcheck="false"
                    @input="onTextInput(parameter.name, $event)"
                  />

                  <p
                    v-if="state.validation.errors[parameter.name]"
                    class="exp-field-error"
                    role="alert"
                  >
                    {{ state.validation.errors[parameter.name] }}
                  </p>
                </div>
              </div>
            </div>

            <div v-else-if="state.configState === 'missing'" class="exp-blocker">
              <p>
                <strong>项目没有注册运行配置。</strong>
                当前没有可信的参数 schema，因此不生成参数表单，也不会从 README 或脚本推断默认值。
              </p>
            </div>

            <div v-else-if="state.configState === 'error'" class="exp-blocker">
              <p>
                <strong>项目运行配置读取失败。</strong>
                {{ state.configError }}
              </p>
              <button class="secondary-button is-small" type="button" @click="experiments.refresh">
                重试
              </button>
            </div>

            <div v-else class="exp-blocker">
              <p>
                <strong>项目运行配置与参数 schema 接口尚未接入。</strong>
                本页不会解析 README、脚本参数或说明文字来伪造运行表单。
              </p>
            </div>
          </section>

          <ExperimentEnvironment
            v-if="state.config?.runnerKind === 'python' && adapter.kind !== 'unavailable'"
            :view="state.environment"
            :candidate="state.candidateEnvironment"
            :phase="state.environmentPhase"
            :dirty="state.environmentDirty"
            :error="state.environmentError"
            :check="() => checkEnvironment()"
            :configure="configureInterpreter"
            :mark-draft="markInterpreterDraft"
            :pick="pickInterpreter"
          />

          <section v-if="adapter.kind === 'unavailable' || interfaceMissing.length" class="exp-section" aria-label="运行环境说明">
            <div v-if="adapter.kind === 'unavailable'" class="exp-blocker">
              <p>
                <strong>执行器未接入。</strong>
                当前后端只提供插件运行协议，还没有项目 experiments/ 的运行配置、参数校验、运行记录和产物接口。
              </p>
            </div>

            <details v-if="interfaceMissing.length" class="exp-details">
              <summary>后端接口请求（{{ interfaceMissing.length }} 项缺失）</summary>
              <p>
                需要项目作用域的命令，复用现有 Runner 协议、服务端参数校验、取消和产物哈希；
                不通过 shell 执行命令，也不执行 README 或脚本说明中的命令。
              </p>
              <ul>
                <li v-for="name in interfaceMissing" :key="name">
                  <code>{{ projectRunCommandName(name) }}</code>
                </li>
              </ul>
            </details>
          </section>

          <section ref="results" class="exp-section exp-results" tabindex="-1" aria-labelledby="exp-results-title">
            <div class="exp-section-head">
              <h2 id="exp-results-title">结果概览</h2>
              <span class="exp-section-note">{{ state.runs.length }} 次运行</span>
            </div>

            <div v-if="state.runs.length > 0" class="exp-results-grid">
              <div class="exp-history" aria-label="运行历史">
                <button
                  v-for="item in state.runs"
                  :key="item.id"
                  class="exp-history-row"
                  :class="{ 'is-active': state.run?.id === item.id }"
                  type="button"
                  :title="item.id"
                  :aria-pressed="state.run?.id === item.id"
                  :disabled="state.submitting || state.historyLoading"
                  @click="experiments.selectRun(item); scrollToSection(results)"
                >
                  <time>{{ when(item) }}</time>
                  <span class="exp-history-id">{{ item.id }}</span>
                  <span class="exp-history-meta">
                    {{ statusLabel(item.status) }} · {{ validationLabel(item.validationStatus) }}
                  </span>
                </button>
              </div>

              <div v-if="state.run" class="exp-run-detail">
                <div class="exp-run-head">
                  <span class="exp-chip" :class="statusClass(state.run.status)">
                    {{ statusLabel(state.run.status) }}
                  </span>
                  <span
                    class="exp-chip"
                    :class="validationClass(state.run.validationStatus)"
                  >
                    {{ validationLabel(state.run.validationStatus) }}
                  </span>
                  <span
                    v-if="durationLabel(state.run)"
                    class="exp-section-note"
                  >
                    耗时 {{ durationLabel(state.run) }}
                  </span>
                </div>

                <div v-if="images.length" ref="gallery" class="exp-gallery">
                  <div class="exp-gallery-tools" role="group" aria-label="查看本次运行的图片">
                    <button v-for="image in images" :key="image.name" type="button" class="exp-image-choice"
                      :aria-pressed="state.preview?.name === image.name" :title="image.path" @click="preview(image)">
                      <svg viewBox="0 0 20 20" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true"><rect x="2" y="3" width="16" height="14" rx="2"/><circle cx="7" cy="8" r="1.5"/><path d="m3 15 4-4 3 3 4-5 4 5"/></svg>
                      <span>{{ image.name }}</span>
                    </button>
                    <button v-if="state.preview || state.previewLoading" type="button" class="text-button" @click="experiments.closePreview">关闭预览</button>
                  </div>
                  <div v-if="state.preview" class="exp-preview">
                    <img :key="state.preview.name" :src="state.preview.dataUrl" :alt="state.preview.name" />
                  </div>
                  <p v-else-if="state.previewLoading" role="status" class="exp-muted">正在读取图片…</p>
                </div>

                <dl class="exp-meta">
                  <div>
                    <dt>运行 ID</dt>
                    <dd>{{ state.run.id }}</dd>
                  </div>
                  <div>
                    <dt>退出码</dt>
                    <dd>{{ state.run.exitCode ?? "—" }}</dd>
                  </div>
                  <div>
                    <dt>版本</dt>
                    <dd>{{ revisionLabel(state.run) }}</dd>
                  </div>
                  <div>
                    <dt>产物目录</dt>
                    <dd class="exp-path" :title="state.run.runDir">
                      {{ state.run.runDir }}
                    </dd>
                  </div>
                </dl>

                <div v-if="failureCopy" class="exp-run-error" role="alert">
                  <strong>{{ failureCopy.title }}</strong>
                  <span class="exp-run-error-detail">{{ failureCopy.detail }}</span>
                  <span class="exp-run-error-actions">
                    <button class="text-button" type="button" @click="checkEnvironment()">检查运行环境</button>
                    <button class="text-button" type="button" @click="openRunLog">查看日志</button>
                  </span>
                </div>

                <details class="exp-details">
                  <summary>参数快照</summary>
                  <pre class="exp-pre">{{ prettyJson(state.run.parametersJson) }}</pre>
                </details>

                <details class="exp-details">
                  <summary>执行环境</summary>
                  <pre class="exp-pre">{{ prettyJson(state.run.environmentJson) }}</pre>
                </details>

                <div v-if="state.detailLoading || hasDetailErrors" class="exp-detail-state">
                  <p v-if="state.detailLoading" class="exp-muted" role="status">
                    正在读取运行详情…
                  </p>
                  <button
                    v-if="hasDetailErrors"
                    class="secondary-button is-small"
                    type="button"
                    :disabled="state.detailLoading"
                    @click="experiments.retryDetails"
                  >
                    {{ state.detailLoading ? "读取中…" : "重新读取详情" }}
                  </button>
                </div>

                <div class="exp-subsection">
                  <h3>指标</h3>
                  <p v-if="state.detailLoading" class="exp-muted">正在读取指标…</p>
                  <p v-else-if="state.detailErrors.metrics" class="panel-error" role="alert">
                    指标读取失败：{{ state.detailErrors.metrics }}
                  </p>
                  <p v-else-if="state.metrics.length === 0" class="exp-muted">
                    {{ isRunActive ? "运行结束后生成指标。" : "本次运行没有登记指标。" }}
                  </p>
                  <ExperimentMetrics v-else :metrics="state.metrics" />
                </div>

                <div class="exp-subsection">
                  <h3>产物</h3>
                  <p v-if="state.detailLoading && state.artifacts.length === 0" class="exp-muted">
                    正在读取产物…
                  </p>
                  <p v-else-if="state.detailErrors.artifacts" class="panel-error" role="alert">
                    产物读取失败：{{ state.detailErrors.artifacts }}
                  </p>
                  <p v-else-if="state.artifacts.length === 0" class="exp-muted">
                    {{ isRunActive ? "运行中，尚未产生产物。" : "本次运行没有登记产物。" }}
                  </p>
                  <ul v-else class="exp-artifacts">
                    <li
                      v-for="artifact in state.artifacts"
                      :key="artifact.name"
                      class="exp-artifact"
                    >
                      <div class="exp-artifact-main">
                        <span class="exp-artifact-name">{{ artifact.name }}</span>
                        <span class="exp-artifact-meta">
                          {{ artifactType(artifact) }} · {{ formatBytes(artifact.size) }}
                        </span>
                        <span class="exp-artifact-path" :title="artifact.path">
                          {{ artifact.path }}
                        </span>
                      </div>
                      <div class="exp-artifact-actions">
                        <button
                          v-if="canPreview(artifact)"
                          class="secondary-button is-small"
                          type="button"
                          @click="preview(artifact)"
                        >
                          预览
                        </button>
                        <button
                          class="secondary-button is-small"
                          type="button"
                          @click="experiments.exportArtifact(artifact)"
                        >
                          导出
                        </button>
                      </div>
                    </li>
                  </ul>

                  <p v-if="state.exportedPath" class="exp-muted">
                    已导出：{{ state.exportedPath }}
                  </p>
                </div>

                <div class="exp-subsection">
                  <h3>事件</h3>
                  <p v-if="state.eventsTruncated" class="panel-error" role="status">
                    实时事件超过 {{ LIVE_EVENT_LIMIT }} 条上限，已丢弃较早的 {{ state.eventsDropped }} 条；完整记录请以运行结束后的存储事件为准。
                  </p>
                  <p v-if="state.detailLoading && state.events.length === 0" class="exp-muted">
                    正在读取事件…
                  </p>
                  <p v-else-if="state.detailErrors.events" class="panel-error" role="alert">
                    事件读取失败：{{ state.detailErrors.events }}
                  </p>
                  <p v-else-if="state.events.length === 0" class="exp-muted">
                    没有进度或消息事件。
                  </p>
                  <ul v-else class="exp-events">
                    <li v-for="event in state.events" :key="event.seq">
                      <span class="exp-event-seq">{{ event.seq }}</span>
                      <span
                        class="exp-event-type"
                        :class="{ 'is-error': event.type === 'error' }"
                      >
                        {{ eventTypeLabel(event.type) }}
                      </span>
                      <span class="exp-event-message">{{ eventText(event) }}</span>
                    </li>
                  </ul>
                </div>

                <details class="exp-details">
                  <summary>stdout / stderr</summary>
                  <p v-if="state.detailLoading && !state.stdout && !state.stderr" class="exp-muted">
                    正在读取日志…
                  </p>
                  <p v-if="state.detailErrors.stdout" class="panel-error" role="alert">
                    stdout 读取失败：{{ state.detailErrors.stdout }}
                  </p>
                  <pre v-if="state.stdout" class="exp-pre">{{ state.stdout }}</pre>
                  <p v-if="state.detailErrors.stderr" class="panel-error" role="alert">
                    stderr 读取失败：{{ state.detailErrors.stderr }}
                  </p>
                  <pre v-if="state.stderr" class="exp-pre is-stderr">{{ state.stderr }}</pre>
                  <p v-if="!state.detailLoading && !state.detailErrors.stdout && !state.detailErrors.stderr && !state.stdout && !state.stderr" class="exp-muted">
                    没有读取到日志。
                  </p>
                </details>
              </div>
            </div>

            <div v-else class="exp-empty">
              <p>还没有项目运行记录。</p>
              <p>{{ resultsEmptyNote }}</p>
            </div>
          </section>
        </div>
      </div>

      <div v-else class="exp-info-view">
        <p class="exp-info-note">
          实验说明文件 · 只读，不作为执行入口
        </p>
        <p v-if="infoLoading" class="panel-loading">正在读取实验文件…</p>
        <div v-else-if="infoError" class="panel-error" role="alert">
          <p>{{ infoError }}</p>
          <button class="secondary-button" type="button" @click="retryInfo">
            重新读取
          </button>
        </div>
        <Suspense v-else-if="infoFile && activeInfoPath?.toLowerCase().endsWith('.md')">
          <MarkdownView :source="infoFile.content" />
          <template #fallback>
            <p class="panel-loading">正在排版实验说明…</p>
          </template>
        </Suspense>
        <pre v-else-if="infoFile" class="experiment-code">{{ infoFile.content }}</pre>
        <p v-else class="panel-empty-small">没有可读取的实验文件内容。</p>
      </div>
    </div>
  </section>
</template>

<style scoped>
.experiments-view {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: var(--canvas);
}

.exp-head {
  flex: none;
  align-items: center;
  gap: 12px;
  padding: 14px 22px;
  background: var(--surface);
}
.exp-head h1 { margin: 0; font-size: var(--type-section); font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }

.exp-capability {
  flex: none;
}

.exp-tabs {
  flex: none;
  display: flex;
  align-items: stretch;
  min-height: 34px;
  padding: 0 10px;
  overflow-x: auto;
  border-bottom: 1px solid var(--line);
  background: var(--shell);
}

.exp-tab {
  max-width: 200px;
  padding: 0 12px;
  overflow: hidden;
  border: 0;
  border-bottom: 2px solid transparent;
  background: transparent;
  color: var(--muted);
  font-size: var(--type-meta);
  white-space: nowrap;
  text-overflow: ellipsis;
}

.exp-tab:hover {
  color: var(--ink);
}

.exp-tab.is-active {
  border-bottom-color: var(--accent);
  background: var(--canvas);
  color: var(--ink);
}

.exp-body {
  flex: 1;
  min-width: 0;
  min-height: 0;
  overflow: auto;
}

.exp-view {
  container-name: exp;
  container-type: inline-size;
  padding: 14px 22px 28px;
}

.exp-info-view {
  padding: 16px 22px 28px;
}

.exp-info-note {
  margin: 0 0 12px;
  padding-bottom: 8px;
  border-bottom: 1px solid var(--line);
  color: var(--muted);
  font-size: var(--type-meta);
}

.exp-operation {
  display: grid;
  grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr);
  column-gap: clamp(24px, 4cqw, 64px);
  align-items: start;
}
.exp-section { min-width: 0; padding: 18px 0 24px; }
.exp-section:only-child, .exp-results, .exp-operation:not(:has(.exp-environment)) > .exp-section { grid-column: 1 / -1; }
.exp-results { border-top: 1px solid var(--line-strong); outline: none; }
.exp-results:focus-visible h2 { text-decoration: underline; text-underline-offset: 4px; text-decoration-color: var(--accent); }
@container exp (max-width: 680px) {
  .exp-operation { grid-template-columns: minmax(0, 1fr); }
  .exp-environment { border-top: 1px solid var(--line); }
}
.exp-view button:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
.exp-view button:enabled { cursor: pointer; }

.exp-section-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 10px;
}

.exp-sticky-controls {
  position: sticky;
  top: 0;
  z-index: 5;
  background: var(--canvas);
  border-bottom: 1px solid var(--line);
  padding: 10px 0;
  margin-top: -14px;
  overflow-wrap: anywhere;
}
.exp-sticky-controls .exp-section-head { flex-wrap: wrap; margin-bottom: 0; }
.exp-sticky-controls .inline-error { max-height: 14vh; overflow: auto; }
.exp-sticky-controls button { min-height: 32px; }
.exp-sticky-controls .exp-run-row { align-items: center; gap: 10px; }

.exp-section-head h2 {
  margin: 0;
  color: var(--ink-strong);
  font-size: var(--type-prose);
  font-weight: 600;
}

.exp-section-note {
  color: var(--muted);
  font-size: var(--type-meta);
  white-space: nowrap;
}

.exp-chip {
  display: inline-flex;
  align-items: center;
  padding: 2px 7px;
  border: 1px solid var(--line);
  border-radius: 999px;
  background: var(--shell);
  color: var(--muted);
  font-size: var(--type-meta);
  line-height: 1.5;
  white-space: nowrap;
}

.exp-chip.is-ok,
.exp-chip.is-active {
  border-color: var(--accent-line);
  background: var(--accent-soft);
  color: var(--accent);
}

.exp-chip.is-danger {
  border-color: #ecd7d2;
  background: var(--danger-soft);
  color: var(--danger);
}

.exp-muted {
  margin: 0;
  color: var(--muted);
  font-size: var(--type-meta);
  line-height: 1.6;
}

.exp-blocker {
  margin-top: 10px;
  padding: 9px 10px;
  border: 1px solid var(--line);
  border-radius: 5px;
  background: var(--shell);
  color: var(--body);
  font-size: var(--type-meta);
  line-height: 1.6;
}

.exp-blocker p {
  margin: 0;
}

.exp-blocker strong {
  color: var(--ink);
}

.exp-blocker .secondary-button {
  margin-top: 8px;
}

.exp-config-ready {
  display: grid;
  gap: 10px;
}

.exp-fields {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 196px), 1fr));
  gap: 16px;
  margin-top: 6px;
}
.exp-field {
  min-width: 0;
  display: grid;
  align-content: start;
  gap: 6px;
  overflow-wrap: anywhere;
}
.exp-field:has(.exp-file) { grid-column: 1 / -1; }

.exp-field-label {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
}

.exp-field-name {
  color: var(--ink);
  font: var(--type-meta) var(--mono);
}

.exp-field-hint {
  color: var(--muted);
  font-size: var(--type-meta);
  text-align: right;
}

.exp-input {
  width: 100%;
  min-width: 0;
  height: 29px;
  padding: 0 8px;
  border: 1px solid var(--line-strong);
  border-radius: 4px;
  outline: none;
  background: var(--canvas);
  color: var(--ink);
  font-size: var(--type-meta);
}

.exp-input:focus {
  border-color: var(--accent-line);
  box-shadow: 0 0 0 2px rgba(8, 70, 109, 0.06);
}

.exp-input.is-invalid {
  border-color: var(--danger);
}

.exp-check {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--body);
  font-size: var(--type-meta);
}

.exp-file {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.exp-file-value {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  color: var(--muted);
  font-size: var(--type-meta);
  white-space: nowrap;
  text-overflow: ellipsis;
}

.exp-field-error {
  margin: 0;
  color: var(--danger);
  font-size: var(--type-meta);
}

.exp-run-row {
  display: flex;
  flex-wrap: wrap;
  gap: 7px;
}

.exp-run-row .primary-button:disabled {
  border-color: var(--line-strong);
  background: var(--shell-strong);
  color: var(--muted);
  opacity: 1;
}

.exp-run-note {
  margin: 8px 0 0;
  color: var(--muted);
  font-size: var(--type-meta);
  line-height: 1.55;
}

.exp-details {
  margin-top: 10px;
  padding-top: 8px;
  border-top: 1px dashed var(--line);
  color: var(--muted);
  font-size: var(--type-meta);
  line-height: 1.6;
}

.exp-details summary {
  cursor: pointer;
  color: var(--body);
}

.exp-details p {
  margin: 6px 0;
}

.exp-details ul {
  margin: 6px 0 0;
  padding-left: 16px;
}

.exp-details code {
  color: var(--body);
  font: var(--type-meta) var(--mono);
}

.exp-results-grid {
  display: grid;
  grid-template-columns: clamp(172px, 20cqw, 228px) minmax(0, 1fr);
  gap: 24px;
  align-items: start;
}

.exp-history {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 4px;
  min-width: 0;
  position: sticky;
  top: 96px;
  max-height: max(140px, calc(100vh - 320px));
  overflow-y: auto;
  padding: 3px;
}
.exp-history time { font-size: var(--type-meta); font-weight: 600; color: var(--ink); font-variant-numeric: tabular-nums; }
@container exp (max-width: 586px) {
  .exp-results-grid { grid-template-columns: minmax(0, 1fr); gap: 12px; }
  .exp-history { position: static; display: flex; overflow: auto; }
  .exp-history-row { flex: 0 0 174px; }
}

.exp-history-row {
  display: grid;
  gap: 1px;
  padding: 6px 7px;
  border: 1px solid transparent;
  border-radius: 4px;
  background: transparent;
  text-align: left;
}

.exp-history-row:hover {
  background: var(--shell);
}

.exp-history-row.is-active {
  border-color: var(--accent-line);
  background: var(--accent-soft);
}

.exp-history-id {
  overflow: hidden;
  color: var(--ink);
  font: var(--type-meta) var(--mono);
  white-space: nowrap;
  text-overflow: ellipsis;
}

.exp-history-meta {
  color: var(--muted);
  font-size: var(--type-meta);
}

.exp-detail-state {
  display: flex;
  align-items: center;
  gap: 10px;
  margin: 10px 0;
}

.exp-detail-state .exp-muted {
  margin: 0;
  flex: 1;
}

.exp-run-detail {
  min-width: 0;
}

.exp-run-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  margin-bottom: 9px;
}

.exp-meta {
  display: grid;
  gap: 5px;
  margin: 0;
}

.exp-meta.is-compact { gap: 6px; }
.exp-meta.is-compact div { grid-template-columns: 56px minmax(0, 1fr); }
.exp-meta.is-compact dt, .exp-meta.is-compact dd { font-size: var(--type-meta); }
.exp-meta dd { user-select: text; }

.exp-meta div {
  display: grid;
  grid-template-columns: 64px minmax(0, 1fr);
  gap: 8px;
  font-size: var(--type-meta);
}

.exp-meta dt {
  color: var(--muted);
}

.exp-meta dd {
  margin: 0;
  color: var(--body);
  font-family: var(--mono);
  font-size: var(--type-meta);
  overflow-wrap: anywhere;
}

.exp-path {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.exp-run-error {
  display: grid;
  gap: 2px;
  max-height: 96px;
  overflow: hidden;
  margin: 9px 0 0;
  padding: 6px 8px;
  border: 1px solid #ecd7d2;
  border-radius: 4px;
  background: var(--danger-soft);
  color: var(--danger);
  font-size: var(--type-meta);
  line-height: 1.5;
}

.exp-run-error-detail {
  display: -webkit-box;
  overflow: hidden;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}

.exp-run-error-actions {
  display: flex;
  gap: 8px;
}

.exp-subsection {
  margin-top: 12px;
}

.exp-subsection h3 {
  margin: 0 0 6px;
  color: var(--ink);
  font-size: var(--type-meta);
  font-weight: 650;
}

.exp-pre {
  max-height: 220px;
  margin: 6px 0 0;
  padding: 8px;
  overflow: auto;
  border: 1px solid var(--line);
  border-radius: 4px;
  background: var(--shell);
  color: var(--body);
  font: var(--type-meta)/1.6 var(--mono);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.exp-pre.is-stderr {
  border-color: #ecd7d2;
  color: var(--danger);
}

.exp-artifacts {
  display: grid;
  gap: 4px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.exp-artifact {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  padding: 5px 0;
  border-top: 1px solid var(--line);
}

.exp-artifact-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 2px 10px;
}

.exp-artifact-name {
  color: var(--ink);
  font: var(--type-meta) var(--mono);
}

.exp-artifact-meta {
  color: var(--muted);
  font-size: var(--type-meta);
}

.exp-artifact-path {
  min-width: 0;
  overflow: hidden;
  color: var(--muted);
  font: var(--type-meta) var(--mono);
  white-space: nowrap;
  text-overflow: ellipsis;
}

.exp-artifact-actions {
  flex: none;
  display: flex;
  gap: 5px;
}

.exp-gallery { margin: 12px 0 16px; }
.exp-gallery-tools { display: flex; align-items: center; gap: 8px; overflow-x: auto; padding: 3px 2px; }
.exp-gallery-tools button { flex: none; white-space: nowrap; min-height: 32px; }
.exp-gallery-tools .text-button { margin-left: auto; }
.exp-image-choice {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  max-width: min(70%, 320px);
  padding: 5px 10px;
  border: 1px solid var(--line-strong);
  border-radius: 5px;
  background: var(--surface);
  color: var(--body);
  font-size: var(--type-meta);
}
.exp-image-choice span { overflow: hidden; text-overflow: ellipsis; }
.exp-image-choice[aria-pressed=true], .exp-image-choice:hover {
  background: var(--accent-soft);
  border-color: var(--accent-line);
  color: var(--accent);
}
.exp-preview { margin-top: 8px; background: var(--surface); border: 1px solid var(--line); }
.exp-preview img { display: block; width: 100%; height: clamp(160px, calc(100vh - 367px), 570px); object-fit: contain; }

.exp-events {
  display: grid;
  gap: 2px;
  max-height: 160px;
  margin: 0;
  padding: 0;
  overflow: auto;
  list-style: none;
}

.exp-events li {
  display: grid;
  grid-template-columns: 28px 58px minmax(0, 1fr);
  gap: 6px;
  padding: 2px 0;
  font-size: var(--type-meta);
}

.exp-event-seq {
  color: var(--muted);
  font: var(--type-meta) var(--mono);
  text-align: right;
}

.exp-event-type {
  color: var(--muted);
  font: var(--type-meta) var(--mono);
}

.exp-event-type.is-error {
  color: var(--danger);
}

.exp-event-message {
  min-width: 0;
  overflow-wrap: anywhere;
  color: var(--body);
}

.exp-empty {
  padding: 6px 0 2px;
  color: var(--muted);
  font-size: var(--type-meta);
  line-height: 1.6;
}

.exp-empty p {
  margin: 0 0 3px;
}

.exp-empty p:first-child {
  color: var(--ink);
}
</style>
