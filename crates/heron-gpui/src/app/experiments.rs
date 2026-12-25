use std::ops::Range;
use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    div, fill, point, prelude::*, px, relative, rgb, size, AnyElement, Bounds, Context,
    CursorStyle, Element, ElementId, ElementInputHandler, Entity, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, MouseButton, PaintQuad, ShapedLine, SharedString,
    Style, TextRun, UTF16Selection, Window,
};
use heron_app::{
    ExperimentArtifactData, ExperimentArtifactView, ExperimentConfigView, ExperimentContext,
    ExperimentEventView, ExperimentInputSelection, ExperimentMetricView, ExperimentParameterView,
    ExperimentRunView,
};
use heron_domain::parameters::ParameterSpec;
use heron_domain::EventType;
use heron_exec::{EnvironmentState, ExperimentEnvironmentView};
use serde_json::{Map, Value};

use super::{
    code_font, next_char_boundary, offset_from_utf16, offset_to_utf16, previous_char_boundary,
    CenterView, HeronApp, Status, Tone, ACCENT, ACCENT_SOFT, BG, BORDER, ERROR, FAINT, MUTED,
    PANEL, SIDEBAR, TEXT, WARN,
};

const DETAIL_POLL_INTERVAL: Duration = Duration::from_millis(120);
const ENVIRONMENT_TIMEOUT: Duration = Duration::from_secs(10);
const VISIBLE_EVENT_LIMIT: usize = 80;
const LOG_TAIL_CHARS: usize = 12_000;
const ARTIFACT_PREVIEW_CHARS: usize = 12_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ExperimentField {
    PythonPath,
    Parameter(String),
}

#[derive(Clone)]
pub(super) struct ExperimentParameterDraft {
    pub(super) name: String,
    pub(super) spec: ParameterSpec,
    pub(super) required: bool,
    pub(super) default: Option<Value>,
    pub(super) text: String,
    pub(super) bool_value: bool,
    pub(super) enum_value: Option<String>,
    pub(super) file_value: Option<String>,
    pub(super) file_label: Option<String>,
    pub(super) error: Option<String>,
}

impl ExperimentParameterDraft {
    fn from_view(view: &ExperimentParameterView) -> Self {
        let mut draft = Self {
            name: view.name.clone(),
            spec: view.spec.clone(),
            required: view.required,
            default: view.default.clone(),
            text: String::new(),
            bool_value: view
                .default
                .as_ref()
                .and_then(Value::as_bool)
                .unwrap_or(false),
            enum_value: view
                .default
                .as_ref()
                .and_then(Value::as_str)
                .map(str::to_string),
            file_value: None,
            file_label: None,
            error: None,
        };
        match &view.spec {
            ParameterSpec::Integer(_) | ParameterSpec::Number(_) => {
                if let Some(default) = &view.default {
                    draft.text = default.to_string();
                }
            }
            ParameterSpec::String(_) => {
                if let Some(default) = view.default.as_ref().and_then(Value::as_str) {
                    draft.text = default.to_string();
                }
            }
            ParameterSpec::Boolean(_) | ParameterSpec::Enum(_) | ParameterSpec::File(_) => {}
        }
        draft
    }
}

#[derive(Default)]
pub(super) struct ExperimentUiState {
    pub(super) active_field: Option<ExperimentField>,
    pub(super) cursor: usize,
    pub(super) anchor: Option<usize>,
    pub(super) marked_range: Option<Range<usize>>,
    pub(super) last_layout: Option<ShapedLine>,
    pub(super) last_bounds: Option<Bounds<gpui::Pixels>>,
    pub(super) config: Option<ExperimentConfigView>,
    pub(super) config_loaded: bool,
    pub(super) config_loading: bool,
    pub(super) config_error: Option<String>,
    pub(super) config_request: u64,
    pub(super) python_input: String,
    pub(super) python_loaded: bool,
    pub(super) saved_python: Option<String>,
    pub(super) selecting_python: bool,
    pub(super) environment: Option<ExperimentEnvironmentView>,
    pub(super) environment_loading: bool,
    pub(super) environment_dirty: bool,
    pub(super) environment_error: Option<String>,
    pub(super) environment_request: u64,
    pub(super) parameters: Vec<ExperimentParameterDraft>,
    pub(super) selecting_input: Option<String>,
    pub(super) runs: Vec<ExperimentRunView>,
    pub(super) runs_loaded: bool,
    pub(super) runs_loading: bool,
    pub(super) runs_error: Option<String>,
    pub(super) runs_request: u64,
    pub(super) active_run_id: Option<String>,
    pub(super) polling_run_id: Option<String>,
    pub(super) selected_run_id: Option<String>,
    pub(super) selected_run: Option<ExperimentRunView>,
    pub(super) detail_for_run_id: Option<String>,
    pub(super) detail_request: u64,
    pub(super) detail_loading: bool,
    pub(super) detail_error: Option<String>,
    pub(super) detail_errors: ExperimentDetailErrors,
    pub(super) events: Vec<ExperimentEventView>,
    pub(super) metrics: Vec<ExperimentMetricView>,
    pub(super) artifacts: Vec<ExperimentArtifactView>,
    pub(super) stdout: String,
    pub(super) stderr: String,
    pub(super) selected_artifact: Option<String>,
    pub(super) artifact_preview: Option<ExperimentArtifactData>,
    pub(super) artifact_loading: bool,
    pub(super) artifact_error: Option<String>,
    pub(super) artifact_request: u64,
    pub(super) starting: bool,
    pub(super) canceling: bool,
    pub(super) start_error: Option<String>,
    pub(super) validation_error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ExperimentDetailErrors {
    pub(super) events: Option<String>,
    pub(super) metrics: Option<String>,
    pub(super) artifacts: Option<String>,
    pub(super) stdout: Option<String>,
    pub(super) stderr: Option<String>,
}

impl ExperimentDetailErrors {
    pub(super) fn is_empty(&self) -> bool {
        self.events.is_none()
            && self.metrics.is_none()
            && self.artifacts.is_none()
            && self.stdout.is_none()
            && self.stderr.is_none()
    }
}

impl ExperimentUiState {
    pub(super) fn clear_input_focus(&mut self) {
        self.active_field = None;
        self.cursor = 0;
        self.anchor = None;
        self.marked_range = None;
        self.last_layout = None;
        self.last_bounds = None;
    }

    fn has_active_experiment(&self) -> bool {
        self.active_run_id.is_some() || self.starting || self.polling_run_id.is_some()
    }

    pub(super) fn has_detail_errors(&self) -> bool {
        self.detail_error.is_some() || !self.detail_errors.is_empty()
    }

    fn environment_is_ready(&self) -> bool {
        !self.environment_loading
            && !self.environment_dirty
            && self.environment_error.is_none()
            && matches!(
                self.environment
                    .as_ref()
                    .map(|environment| environment.state),
                Some(EnvironmentState::Ready | EnvironmentState::NotApplicable)
            )
    }

    pub(super) fn clear_detail_payload(&mut self) {
        self.selected_run = None;
        self.detail_for_run_id = None;
        self.detail_request = self.detail_request.wrapping_add(1);
        self.detail_loading = false;
        self.events.clear();
        self.metrics.clear();
        self.artifacts.clear();
        self.stdout.clear();
        self.stderr.clear();
        self.selected_artifact = None;
        self.artifact_preview = None;
        self.artifact_loading = false;
        self.artifact_error = None;
        self.artifact_request = self.artifact_request.wrapping_add(1);
        self.detail_error = None;
        self.detail_errors = ExperimentDetailErrors::default();
    }

    pub(super) fn apply_detail_snapshot(&mut self, run_id: &str, snapshot: RunDetailSnapshot) {
        self.detail_for_run_id = Some(run_id.to_string());
        self.detail_error = None;
        match snapshot.events {
            Ok(events) => {
                self.events = events;
                self.detail_errors.events = None;
            }
            Err(error) => {
                self.events.clear();
                self.detail_errors.events = Some(error);
            }
        }
        match snapshot.metrics {
            Ok(metrics) => {
                self.metrics = metrics;
                self.detail_errors.metrics = None;
            }
            Err(error) => {
                self.metrics.clear();
                self.detail_errors.metrics = Some(error);
            }
        }
        match snapshot.artifacts {
            Ok(artifacts) => {
                self.artifacts = artifacts;
                self.detail_errors.artifacts = None;
            }
            Err(error) => {
                self.artifacts.clear();
                self.detail_errors.artifacts = Some(error);
            }
        }
        match snapshot.stdout {
            Ok(stdout) => {
                self.stdout = stdout;
                self.detail_errors.stdout = None;
            }
            Err(error) => {
                self.stdout.clear();
                self.detail_errors.stdout = Some(error);
            }
        }
        match snapshot.stderr {
            Ok(stderr) => {
                self.stderr = stderr;
                self.detail_errors.stderr = None;
            }
            Err(error) => {
                self.stderr.clear();
                self.detail_errors.stderr = Some(error);
            }
        }
        self.detail_loading = false;
    }
}

#[derive(Clone)]
pub(super) struct RunDetailSnapshot {
    pub(super) events: Result<Vec<ExperimentEventView>, String>,
    pub(super) metrics: Result<Vec<ExperimentMetricView>, String>,
    pub(super) artifacts: Result<Vec<ExperimentArtifactView>, String>,
    pub(super) stdout: Result<String, String>,
    pub(super) stderr: Result<String, String>,
}

struct PythonSaveOutcome {
    environment: ExperimentEnvironmentView,
    saved: Option<String>,
    failure: Option<String>,
}

fn fetch_run_detail(context: &ExperimentContext, run_id: &str) -> RunDetailSnapshot {
    let events = context.events(run_id, 0).map_err(|error| error.to_string());
    let stdout = context
        .log(run_id, "stdout")
        .map_err(|error| error.to_string());
    let stderr = context
        .log(run_id, "stderr")
        .map_err(|error| error.to_string());
    let metrics = context.metrics(run_id).map_err(|error| error.to_string());
    let artifacts = context.artifacts(run_id).map_err(|error| error.to_string());
    RunDetailSnapshot {
        events,
        metrics,
        artifacts,
        stdout,
        stderr,
    }
}

fn run_is_active(status: &str) -> bool {
    matches!(status, "queued" | "running")
}

fn run_status_label(status: &str) -> &str {
    match status {
        "queued" => "排队中",
        "running" => "运行中",
        "succeeded" => "成功",
        "failed" => "失败",
        "canceled" => "已取消",
        "interrupted" => "已中断",
        other => other,
    }
}

fn run_status_tone(status: &str) -> Tone {
    match status {
        "succeeded" => Tone::Success,
        "failed" => Tone::Error,
        "canceled" | "interrupted" => Tone::Warn,
        _ => Tone::Info,
    }
}

fn validation_status_label(status: &str) -> &str {
    match status {
        "passed" => "校验通过",
        "failed" => "校验失败",
        "not_run" => "未校验",
        other => other,
    }
}

fn environment_state_label(state: EnvironmentState) -> &'static str {
    match state {
        EnvironmentState::NotConfigured => "未配置",
        EnvironmentState::PathInvalid => "路径无效",
        EnvironmentState::NotRunnable => "无法执行",
        EnvironmentState::VersionUnsupported => "Python 版本不支持",
        EnvironmentState::DependenciesMissing => "缺少依赖",
        EnvironmentState::Ready => "就绪",
        EnvironmentState::CheckFailed => "检测失败",
        EnvironmentState::NotApplicable => "无需解释器",
    }
}

fn environment_state_tone(state: EnvironmentState) -> Tone {
    match state {
        EnvironmentState::Ready | EnvironmentState::NotApplicable => Tone::Success,
        EnvironmentState::NotConfigured | EnvironmentState::DependenciesMissing => Tone::Warn,
        _ => Tone::Error,
    }
}

fn parameter_type_label(spec: &ParameterSpec) -> &'static str {
    match spec {
        ParameterSpec::Integer(_) => "整数",
        ParameterSpec::Number(_) => "小数",
        ParameterSpec::Boolean(_) => "布尔",
        ParameterSpec::String(_) => "文本",
        ParameterSpec::Enum(_) => "枚举",
        ParameterSpec::File(_) => "文件",
    }
}

fn parameter_hint(parameter: &ExperimentParameterDraft) -> String {
    let mut parts = vec![parameter_type_label(&parameter.spec).to_string()];
    match &parameter.spec {
        ParameterSpec::Integer(spec) => {
            if let Some(minimum) = spec.minimum {
                parts.push(format!("≥ {minimum}"));
            }
            if let Some(maximum) = spec.maximum {
                parts.push(format!("≤ {maximum}"));
            }
            if let Some(minimum) = spec.exclusive_minimum {
                parts.push(format!("> {minimum}"));
            }
            if let Some(maximum) = spec.exclusive_maximum {
                parts.push(format!("< {maximum}"));
            }
            if let Some(unit) = &spec.unit {
                parts.push(unit.clone());
            }
        }
        ParameterSpec::Number(spec) => {
            if let Some(minimum) = spec.minimum {
                parts.push(format!("≥ {minimum}"));
            }
            if let Some(maximum) = spec.maximum {
                parts.push(format!("≤ {maximum}"));
            }
            if let Some(minimum) = spec.exclusive_minimum {
                parts.push(format!("> {minimum}"));
            }
            if let Some(maximum) = spec.exclusive_maximum {
                parts.push(format!("< {maximum}"));
            }
            if let Some(unit) = &spec.unit {
                parts.push(unit.clone());
            }
        }
        ParameterSpec::File(spec) => parts.push(format!("格式 {}", spec.format)),
        _ => {}
    }
    if parameter.required {
        parts.push("必填".to_string());
    }
    parts.join(" · ")
}

fn format_file_size(size: u64) -> String {
    if size < 1024 {
        format!("{size} B")
    } else if size < 1024 * 1024 {
        format!("{:.1} KiB", size as f64 / 1024.0)
    } else {
        format!("{:.1} MiB", size as f64 / (1024.0 * 1024.0))
    }
}

fn sanitize_single_line(text: &str) -> String {
    text.chars()
        .map(|character| match character {
            '\r' | '\n' | '\t' => ' ',
            other => other,
        })
        .collect()
}

fn clamp_char_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn tail_chars(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_string();
    }
    let skip = count - limit;
    format!(
        "…（前 {skip} 个字符已折叠）\n{}",
        text.chars().skip(skip).collect::<String>()
    )
}

fn parameter_value_out_of_range<T: PartialOrd + Copy>(
    value: T,
    minimum: Option<T>,
    maximum: Option<T>,
    exclusive_minimum: Option<T>,
    exclusive_maximum: Option<T>,
) -> bool {
    minimum.is_some_and(|bound| value < bound)
        || maximum.is_some_and(|bound| value > bound)
        || exclusive_minimum.is_some_and(|bound| value <= bound)
        || exclusive_maximum.is_some_and(|bound| value >= bound)
}

fn parse_experiment_parameters(ui: &mut ExperimentUiState) -> Result<Map<String, Value>, String> {
    let mut parameters = Map::new();
    let mut first_error = None;
    for draft in &mut ui.parameters {
        draft.error = None;
        let parsed: Result<Option<Value>, String> = match &draft.spec {
            ParameterSpec::Integer(spec) => {
                let text = draft.text.trim();
                if text.is_empty() {
                    if draft.required || draft.default.is_some() {
                        Err("请输入整数".to_string())
                    } else {
                        Ok(None)
                    }
                } else {
                    match text.parse::<i64>() {
                        Ok(value)
                            if !parameter_value_out_of_range(
                                value,
                                spec.minimum,
                                spec.maximum,
                                spec.exclusive_minimum,
                                spec.exclusive_maximum,
                            ) =>
                        {
                            Ok(Some(Value::from(value)))
                        }
                        Ok(_) => Err("整数超出允许范围".to_string()),
                        Err(_) => Err("请输入有效整数".to_string()),
                    }
                }
            }
            ParameterSpec::Number(spec) => {
                let text = draft.text.trim();
                if text.is_empty() {
                    if draft.required || draft.default.is_some() {
                        Err("请输入数字".to_string())
                    } else {
                        Ok(None)
                    }
                } else {
                    match text.parse::<f64>() {
                        Ok(value)
                            if value.is_finite()
                                && !parameter_value_out_of_range(
                                    value,
                                    spec.minimum,
                                    spec.maximum,
                                    spec.exclusive_minimum,
                                    spec.exclusive_maximum,
                                ) =>
                        {
                            let number = serde_json::Number::from_f64(value)
                                .ok_or_else(|| "数字必须是有限值".to_string())?;
                            Ok(Some(Value::Number(number)))
                        }
                        Ok(_) => Err("数字超出允许范围".to_string()),
                        Err(_) => Err("请输入有效数字".to_string()),
                    }
                }
            }
            ParameterSpec::Boolean(_) => Ok(Some(Value::Bool(draft.bool_value))),
            ParameterSpec::String(_) => Ok(Some(Value::String(draft.text.clone()))),
            ParameterSpec::Enum(spec) => match &draft.enum_value {
                Some(value) if spec.options.contains(value) => {
                    Ok(Some(Value::String(value.clone())))
                }
                Some(_) => Err("枚举值不在允许选项中".to_string()),
                None if draft.required => Err("请选择枚举值".to_string()),
                None => Ok(None),
            },
            ParameterSpec::File(_) => match &draft.file_value {
                Some(value) => Ok(Some(Value::String(value.clone()))),
                None if draft.required => Err("请选择文件".to_string()),
                None => Ok(None),
            },
        };
        match parsed {
            Ok(Some(value)) => {
                parameters.insert(draft.name.clone(), value);
            }
            Ok(None) => {}
            Err(error) => {
                if first_error.is_none() {
                    first_error = Some(format!("{}：{}", draft.name, error));
                }
                draft.error = Some(error);
            }
        }
    }
    match first_error {
        Some(error) => {
            ui.validation_error = Some(format!("参数校验失败：{error}"));
            Err(error)
        }
        None => {
            ui.validation_error = None;
            Ok(parameters)
        }
    }
}

impl HeronApp {
    pub(super) fn on_project_loaded_experiments(&mut self, cx: &mut Context<Self>) {
        self.initialize_experiment_python_setting();
        self.refresh_experiment_config(cx);
        self.refresh_experiment_runs(cx);
    }

    fn initialize_experiment_python_setting(&mut self) {
        if self.experiment_ui.python_loaded {
            return;
        }
        self.experiment_ui.python_loaded = true;
        let Some(context) = self
            .session
            .as_ref()
            .map(|session| session.experiment_context())
        else {
            return;
        };
        match context.stored_python_path() {
            Ok(path) => {
                let text = path
                    .map(|path| path.display().to_string())
                    .unwrap_or_default();
                self.experiment_ui.saved_python =
                    (!text.trim().is_empty()).then(|| text.trim().to_string());
                self.experiment_ui.python_input = text;
                self.experiment_ui.environment_dirty = false;
            }
            Err(error) => {
                self.experiment_ui.environment_error = Some(format!("无法读取解释器设置：{error}"));
            }
        }
    }

    fn mark_experiment_python_draft(&mut self) {
        self.experiment_ui.environment_dirty = self.experiment_ui.python_input.trim()
            != self.experiment_ui.saved_python.as_deref().unwrap_or("");
    }

    pub(super) fn switch_center_view(
        &mut self,
        view: CenterView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.guard_component_composition(cx) {
            self.focus_source(window, cx);
            return;
        }
        if self.center_view == view {
            match view {
                CenterView::Algorithms => self.ensure_algorithms_loaded(cx),
                CenterView::Snapshots => {}
                CenterView::Experiments => self.on_enter_experiments(cx),
                CenterView::Writing => self.refresh_writing_drafts(cx),
                CenterView::Settings => {}
                CenterView::Document => {}
            }
            cx.notify();
            return;
        }
        if self.center_view == CenterView::Document && self.guard_paper_box(cx) {
            return;
        }
        if self.standalone_source() && self.guard_parked_source_drafts(cx) {
            return;
        }
        if self.center_view == CenterView::Snapshots && view != CenterView::Snapshots {
            self.snapshot_ui.clear_input_focus();
        }
        match view {
            CenterView::Document => {
                if self.center_view == CenterView::Writing {
                    if self.guard_dirty_writing("切换到文档") {
                        cx.notify();
                        return;
                    }
                    self.leave_writing_view(CenterView::Document, cx);
                } else if self.finish_pending_document_reload(window, cx) {
                    return;
                }
                self.center_view = CenterView::Document;
                self.experiment_ui.clear_input_focus();
                self.algorithm_ui.clear_input_focus();
                if self.editing && self.editor.is_some() {
                    self.focus_source(window, cx);
                } else {
                    window.focus(&self.root_focus, cx);
                }
            }
            CenterView::Experiments => {
                if self.center_view == CenterView::Writing && self.guard_dirty_writing("切换到实验")
                {
                    cx.notify();
                    return;
                }
                if self.guard_dirty_inspector("切换到实验") {
                    cx.notify();
                    return;
                }
                if self.center_view == CenterView::Writing {
                    self.leave_writing_view(CenterView::Experiments, cx);
                }
                self.center_view = CenterView::Experiments;
                self.experiment_ui.clear_input_focus();
                self.algorithm_ui.clear_input_focus();
                window.focus(&self.root_focus, cx);
                self.on_enter_experiments(cx);
            }
            CenterView::Algorithms => {
                if self.center_view == CenterView::Writing && self.guard_dirty_writing("切换到算法")
                {
                    cx.notify();
                    return;
                }
                if self.guard_dirty_inspector("切换到算法") {
                    cx.notify();
                    return;
                }
                if self.center_view == CenterView::Writing {
                    self.leave_writing_view(CenterView::Algorithms, cx);
                }
                self.center_view = CenterView::Algorithms;
                self.experiment_ui.clear_input_focus();
                self.algorithm_ui.clear_input_focus();
                window.focus(&self.root_focus, cx);
                self.ensure_algorithms_loaded(cx);
            }
            CenterView::Snapshots => {
                if self.center_view == CenterView::Writing && self.guard_dirty_writing("切换到快照")
                {
                    cx.notify();
                    return;
                }
                if self.guard_dirty_inspector("切换到快照") {
                    cx.notify();
                    return;
                }
                let dirty_canvas = self
                    .canvas
                    .note_edit
                    .as_ref()
                    .is_some_and(|edit| edit.is_dirty());
                if dirty_canvas && self.guard_dirty_canvas_note("切换到快照") {
                    cx.notify();
                    return;
                }
                if self.center_view == CenterView::Writing {
                    self.leave_writing_view(CenterView::Snapshots, cx);
                }
                self.center_view = CenterView::Snapshots;
                self.experiment_ui.clear_input_focus();
                self.algorithm_ui.clear_input_focus();
                self.snapshot_ui.clear_input_focus();
                window.focus(&self.root_focus, cx);
            }
            CenterView::Writing => {
                if !self.begin_writing_view(window, cx) {
                    return;
                }
            }
            CenterView::Settings => {
                if self.center_view == CenterView::Writing && self.guard_dirty_writing("切换到设置")
                {
                    cx.notify();
                    return;
                }
                if self.guard_dirty_inspector("切换到设置") {
                    cx.notify();
                    return;
                }
                if self.center_view == CenterView::Writing {
                    self.leave_writing_view(CenterView::Settings, cx);
                }
                self.center_view = CenterView::Settings;
                self.experiment_ui.clear_input_focus();
                self.algorithm_ui.clear_input_focus();
                self.snapshot_ui.clear_input_focus();
                self.settings_data_dir_error = None;
                window.focus(&self.root_focus, cx);
            }
        }
        cx.notify();
    }

    fn on_enter_experiments(&mut self, cx: &mut Context<Self>) {
        if self.session.is_none() {
            return;
        }
        self.initialize_experiment_python_setting();
        self.refresh_experiment_config(cx);
        self.refresh_experiment_runs(cx);
        if !self.experiment_ui.has_active_experiment() && !self.experiment_ui.environment_loading {
            self.probe_experiment_environment(cx);
        }
    }

    pub(super) fn guard_active_experiment(&mut self, destination: &str) -> bool {
        let native_active = self
            .session
            .as_ref()
            .is_some_and(|session| session.experiment_context().ensure_can_close().is_err());
        if !self.experiment_ui.has_active_experiment() && !native_active {
            return false;
        }
        self.status = Status {
            tone: Tone::Warn,
            message: format!("实验正在启动或运行，已取消{destination}；请先取消实验并等待结束。"),
        };
        true
    }

    pub(super) fn refresh_experiment_config(&mut self, cx: &mut Context<Self>) {
        let Some(context) = self
            .session
            .as_ref()
            .map(|session| session.experiment_context())
        else {
            return;
        };
        let generation = self.experiment_generation;
        let request = self.experiment_ui.config_request.wrapping_add(1);
        self.experiment_ui.config_request = request;
        self.experiment_ui.config_loading = true;
        self.experiment_ui.config_error = None;
        let task = cx
            .background_executor()
            .spawn(async move { context.config().map_err(|error| error.to_string()) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.experiment_generation
                    || request != this.experiment_ui.config_request
                {
                    return;
                }
                this.experiment_ui.config_loading = false;
                match result {
                    Ok(config) => {
                        this.experiment_ui.config_error = None;
                        this.experiment_ui.config_loaded = true;
                        this.apply_experiment_config(config);
                    }
                    Err(error) => {
                        this.experiment_ui.config_error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn apply_experiment_config(&mut self, config: Option<ExperimentConfigView>) {
        let previous = std::mem::take(&mut self.experiment_ui.parameters);
        let Some(config) = config else {
            self.experiment_ui.config = None;
            if matches!(
                self.experiment_ui.active_field,
                Some(ExperimentField::Parameter(_))
            ) {
                self.experiment_ui.clear_input_focus();
            }
            self.experiment_ui.validation_error = None;
            return;
        };
        let mut next = Vec::with_capacity(config.parameters.len());
        for parameter in &config.parameters {
            let matching = previous.iter().find(|draft| {
                draft.name == parameter.name
                    && serde_json::to_value(&draft.spec).ok()
                        == serde_json::to_value(&parameter.spec).ok()
            });
            if let Some(draft) = matching {
                next.push(draft.clone());
            } else {
                next.push(ExperimentParameterDraft::from_view(parameter));
            }
        }
        let active_missing = match &self.experiment_ui.active_field {
            Some(ExperimentField::Parameter(name)) => {
                !next.iter().any(|parameter| &parameter.name == name)
            }
            _ => false,
        };
        self.experiment_ui.parameters = next;
        self.experiment_ui.config = Some(config);
        if active_missing {
            self.experiment_ui.clear_input_focus();
        }
    }

    fn probe_experiment_environment(&mut self, cx: &mut Context<Self>) {
        let Some(context) = self
            .session
            .as_ref()
            .map(|session| session.experiment_context())
        else {
            return;
        };
        let generation = self.experiment_generation;
        let request = self.experiment_ui.environment_request.wrapping_add(1);
        self.experiment_ui.environment_request = request;
        self.experiment_ui.environment_loading = true;
        self.experiment_ui.environment_error = None;
        self.experiment_ui.environment_dirty = false;
        let input = self.experiment_ui.python_input.trim().to_string();
        let python = (!input.is_empty()).then(|| PathBuf::from(&input));
        let task = cx.background_executor().spawn(async move {
            context
                .evaluate_environment(python.as_deref(), ENVIRONMENT_TIMEOUT)
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.experiment_generation
                    || request != this.experiment_ui.environment_request
                {
                    return;
                }
                this.experiment_ui.environment_loading = false;
                match result {
                    Ok(environment) => {
                        this.experiment_ui.environment = Some(environment);
                        this.experiment_ui.environment_error = None;
                        this.experiment_ui.environment_dirty = false;
                    }
                    Err(error) => {
                        this.experiment_ui.environment_error = Some(error);
                        this.experiment_ui.environment_dirty = true;
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn pick_experiment_python_action(&mut self, cx: &mut Context<Self>) {
        if self.experiment_ui.selecting_python || self.experiment_ui.environment_loading {
            return;
        }
        self.experiment_ui.selecting_python = true;
        self.experiment_ui.environment_error = None;
        let receiver = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择 Python 解释器".into()),
        });
        cx.spawn(async move |this, cx| {
            let response = receiver.await;
            let _ = this.update(cx, |app, cx| {
                app.experiment_ui.selecting_python = false;
                match response {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            app.experiment_ui.python_input = path.display().to_string();
                            app.mark_experiment_python_draft();
                            app.experiment_ui.environment_loading = false;
                            app.experiment_ui.environment_request =
                                app.experiment_ui.environment_request.wrapping_add(1);
                            app.status = Status {
                                tone: Tone::Info,
                                message: "已选择解释器，请点击“验证并保存”。".to_string(),
                            };
                        }
                    }
                    Ok(Ok(None)) | Err(_) => {
                        app.status = Status {
                            tone: Tone::Info,
                            message: "已取消选择解释器".to_string(),
                        };
                    }
                    Ok(Err(error)) => {
                        app.status = Status {
                            tone: Tone::Error,
                            message: format!("无法打开解释器选择器：{error}"),
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn save_experiment_python_action(&mut self, cx: &mut Context<Self>) {
        if self.experiment_ui.environment_loading || self.experiment_ui.starting {
            return;
        }
        let Some(context) = self
            .session
            .as_ref()
            .map(|session| session.experiment_context())
        else {
            return;
        };
        let trimmed = self.experiment_ui.python_input.trim().to_string();
        let generation = self.experiment_generation;
        let request = self.experiment_ui.environment_request.wrapping_add(1);
        self.experiment_ui.environment_request = request;
        self.experiment_ui.environment_loading = true;
        self.experiment_ui.environment_error = None;
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let result: Result<PythonSaveOutcome, String> = (|| {
                if trimmed.is_empty() {
                    context
                        .set_python_interpreter(None)
                        .map_err(|error| error.to_string())?;
                    let environment = context
                        .evaluate_environment(None, ENVIRONMENT_TIMEOUT)
                        .map_err(|error| error.to_string())?;
                    return Ok(PythonSaveOutcome {
                        environment,
                        saved: None,
                        failure: None,
                    });
                }
                let candidate = PathBuf::from(&trimmed);
                let environment = context
                    .evaluate_environment(Some(&candidate), ENVIRONMENT_TIMEOUT)
                    .map_err(|error| error.to_string())?;
                if matches!(
                    environment.state,
                    EnvironmentState::PathInvalid
                        | EnvironmentState::NotRunnable
                        | EnvironmentState::CheckFailed
                ) {
                    let failure = environment
                        .failure
                        .as_ref()
                        .map(|failure| failure.message.clone())
                        .unwrap_or_else(|| "环境检查失败".to_string());
                    return Ok(PythonSaveOutcome {
                        environment,
                        saved: None,
                        failure: Some(failure),
                    });
                }
                context
                    .set_python_interpreter(Some(&candidate))
                    .map_err(|error| error.to_string())?;
                Ok(PythonSaveOutcome {
                    environment,
                    saved: Some(trimmed),
                    failure: None,
                })
            })();
            result
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.experiment_generation
                    || request != this.experiment_ui.environment_request
                {
                    return;
                }
                this.experiment_ui.environment_loading = false;
                match result {
                    Ok(outcome) => {
                        this.experiment_ui.environment = Some(outcome.environment);
                        this.experiment_ui.environment_error = None;
                        if let Some(failure) = outcome.failure {
                            this.mark_experiment_python_draft();
                            this.status = Status {
                                tone: Tone::Error,
                                message: format!("解释器未保存：{failure}"),
                            };
                        } else if let Some(saved) = outcome.saved {
                            let ready = matches!(
                                this.experiment_ui
                                    .environment
                                    .as_ref()
                                    .map(|environment| environment.state),
                                Some(EnvironmentState::Ready | EnvironmentState::NotApplicable)
                            );
                            this.experiment_ui.saved_python = Some(saved.clone());
                            this.experiment_ui.python_input = saved.clone();
                            this.experiment_ui.environment_dirty = false;
                            this.status = Status {
                                tone: if ready { Tone::Success } else { Tone::Warn },
                                message: format!("已保存解释器：{saved}"),
                            };
                        } else {
                            this.experiment_ui.saved_python = None;
                            this.experiment_ui.python_input.clear();
                            this.experiment_ui.environment_dirty = false;
                            this.status = Status {
                                tone: Tone::Success,
                                message: "已清除解释器设置，恢复自动探测。".to_string(),
                            };
                        }
                    }
                    Err(error) => {
                        this.experiment_ui.environment_error = Some(error.clone());
                        this.mark_experiment_python_draft();
                        this.status = Status {
                            tone: Tone::Error,
                            message: format!("保存解释器失败：{error}"),
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn clear_experiment_python_action(&mut self, cx: &mut Context<Self>) {
        if self.experiment_ui.environment_loading {
            return;
        }
        self.experiment_ui.python_input.clear();
        self.save_experiment_python_action(cx);
    }

    fn select_experiment_file_action(
        &mut self,
        name: String,
        format: String,
        cx: &mut Context<Self>,
    ) {
        if self.experiment_ui.selecting_input.is_some() || self.experiment_ui.starting {
            return;
        }
        self.experiment_ui.selecting_input = Some(name.clone());
        if let Some(draft) = self
            .experiment_ui
            .parameters
            .iter_mut()
            .find(|draft| draft.name == name)
        {
            draft.error = None;
        }
        self.experiment_ui.validation_error = None;
        self.experiment_ui.start_error = None;
        let receiver = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(format!("选择 {format} 文件").into()),
        });
        cx.spawn(async move |this, cx| {
            let response = receiver.await;
            let _ = this.update(cx, |app, cx| {
                match response {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            app.stage_experiment_input(name.clone(), path, cx);
                        } else {
                            app.experiment_ui.selecting_input = None;
                        }
                    }
                    Ok(Ok(None)) | Err(_) => {
                        app.experiment_ui.selecting_input = None;
                        app.status = Status {
                            tone: Tone::Info,
                            message: "已取消选择文件".to_string(),
                        };
                    }
                    Ok(Err(error)) => {
                        app.experiment_ui.selecting_input = None;
                        let message = error.to_string();
                        if let Some(draft) = app
                            .experiment_ui
                            .parameters
                            .iter_mut()
                            .find(|draft| draft.name == name)
                        {
                            draft.error = Some(message.clone());
                        }
                        app.status = Status {
                            tone: Tone::Error,
                            message: format!("无法打开文件选择器：{message}"),
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn stage_experiment_input(&mut self, name: String, path: PathBuf, cx: &mut Context<Self>) {
        let Some(context) = self
            .session
            .as_ref()
            .map(|session| session.experiment_context())
        else {
            self.experiment_ui.selecting_input = None;
            return;
        };
        let generation = self.experiment_generation;
        let task_name = name.clone();
        let task = cx.background_executor().spawn(async move {
            context
                .stage_file_parameter(&task_name, &path)
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.experiment_generation {
                    return;
                }
                this.experiment_ui.selecting_input = None;
                match result {
                    Ok(selection) => {
                        let file_name = this.apply_experiment_input_selection(&name, selection);
                        this.status = Status {
                            tone: Tone::Info,
                            message: format!("已选择文件：{file_name}"),
                        };
                    }
                    Err(error) => {
                        if let Some(draft) = this
                            .experiment_ui
                            .parameters
                            .iter_mut()
                            .find(|draft| draft.name == name)
                        {
                            draft.error = Some(error.clone());
                        }
                        this.status = Status {
                            tone: Tone::Error,
                            message: format!("选择文件失败：{error}"),
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn apply_experiment_input_selection(
        &mut self,
        name: &str,
        selection: ExperimentInputSelection,
    ) -> String {
        let ExperimentInputSelection {
            value,
            file_name,
            size,
            ..
        } = selection;
        if let Some(draft) = self
            .experiment_ui
            .parameters
            .iter_mut()
            .find(|draft| draft.name == name)
        {
            draft.file_value = Some(value);
            draft.file_label = Some(format!("{file_name} · {}", format_file_size(size)));
            draft.error = None;
        }
        self.experiment_ui.validation_error = None;
        self.experiment_ui.start_error = None;
        file_name
    }

    pub(super) fn refresh_experiment_runs(&mut self, cx: &mut Context<Self>) {
        let Some(context) = self
            .session
            .as_ref()
            .map(|session| session.experiment_context())
        else {
            return;
        };
        let generation = self.experiment_generation;
        let request = self.experiment_ui.runs_request.wrapping_add(1);
        self.experiment_ui.runs_request = request;
        self.experiment_ui.runs_loading = true;
        self.experiment_ui.runs_error = None;
        let task = cx
            .background_executor()
            .spawn(async move { context.list_runs().map_err(|error| error.to_string()) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.experiment_generation
                    || request != this.experiment_ui.runs_request
                {
                    return;
                }
                this.experiment_ui.runs_loading = false;
                match result {
                    Ok(runs) => {
                        this.experiment_ui.runs_loaded = true;
                        this.experiment_ui.runs = runs;
                        this.experiment_ui.runs_error = None;
                        this.reconcile_experiment_runs(cx);
                    }
                    Err(error) => {
                        this.experiment_ui.runs_error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn reconcile_experiment_runs(&mut self, cx: &mut Context<Self>) {
        let active = self
            .experiment_ui
            .runs
            .iter()
            .find(|run| run_is_active(&run.status))
            .cloned();
        if let Some(active) = active {
            if self.experiment_ui.active_run_id.is_none() {
                self.experiment_ui.active_run_id = Some(active.id.clone());
            }
            if self.experiment_ui.selected_run_id.is_none() {
                self.experiment_ui.selected_run_id = Some(active.id.clone());
                self.experiment_ui.selected_run = Some(active.clone());
            }
            if self.experiment_ui.active_run_id.as_deref() == Some(active.id.as_str()) {
                self.ensure_active_experiment_poll(active.id, cx);
            }
        } else if let Some(active_id) = self.experiment_ui.active_run_id.clone() {
            let terminal = self
                .experiment_ui
                .runs
                .iter()
                .find(|run| run.id == active_id)
                .is_some_and(|run| !run_is_active(&run.status));
            if terminal {
                self.experiment_ui.active_run_id = None;
                self.experiment_ui.polling_run_id = None;
                self.experiment_ui.canceling = false;
            }
        }

        if self.experiment_ui.selected_run_id.is_none() {
            if let Some(first) = self.experiment_ui.runs.first().cloned() {
                self.experiment_ui.selected_run_id = Some(first.id.clone());
                self.experiment_ui.selected_run = Some(first.clone());
                self.experiment_ui.clear_detail_payload();
                self.experiment_ui.selected_run = Some(first.clone());
                self.experiment_ui.detail_for_run_id = None;
                self.load_experiment_run_detail(first.id, cx);
            }
        } else if let Some(selected_id) = self.experiment_ui.selected_run_id.clone() {
            if self.experiment_ui.detail_for_run_id.as_deref() != Some(selected_id.as_str())
                && !self.experiment_ui.detail_loading
                && !self.experiment_ui.has_detail_errors()
            {
                self.load_experiment_run_detail(selected_id, cx);
            }
        }
    }

    fn select_experiment_run(&mut self, run_id: String, cx: &mut Context<Self>) {
        if self.experiment_ui.selected_run_id.as_deref() == Some(run_id.as_str())
            && (self.experiment_ui.detail_loading
                || (self.experiment_ui.detail_for_run_id.as_deref() == Some(run_id.as_str())
                    && !self.experiment_ui.has_detail_errors()))
        {
            return;
        }
        let cached = self
            .experiment_ui
            .runs
            .iter()
            .find(|run| run.id == run_id)
            .cloned();
        let same_run = self.experiment_ui.selected_run_id.as_deref() == Some(run_id.as_str());
        self.experiment_ui.selected_run_id = Some(run_id.clone());
        if !same_run {
            self.experiment_ui.clear_detail_payload();
        }
        if cached.is_some() {
            self.experiment_ui.selected_run = cached;
        }
        self.load_experiment_run_detail(run_id, cx);
        cx.notify();
    }

    fn load_experiment_run_detail(&mut self, run_id: String, cx: &mut Context<Self>) {
        let Some(context) = self
            .session
            .as_ref()
            .map(|session| session.experiment_context())
        else {
            return;
        };
        let generation = self.experiment_generation;
        let request = self.experiment_ui.detail_request.wrapping_add(1);
        self.experiment_ui.detail_request = request;
        self.experiment_ui.detail_loading = true;
        self.experiment_ui.detail_error = None;
        self.experiment_ui.detail_errors = ExperimentDetailErrors::default();
        let run_id_for_result = run_id.clone();
        let task = cx
            .background_executor()
            .spawn(async move { fetch_run_detail(&context, &run_id) });
        let requested_id = self.experiment_ui.selected_run_id.clone();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.experiment_generation
                    || request != this.experiment_ui.detail_request
                    || this.experiment_ui.selected_run_id != requested_id
                {
                    return;
                }
                this.experiment_ui.detail_loading = false;
                this.experiment_ui
                    .apply_detail_snapshot(&run_id_for_result, result);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn ensure_active_experiment_poll(&mut self, run_id: String, cx: &mut Context<Self>) {
        if self.experiment_ui.polling_run_id.as_deref() == Some(run_id.as_str()) {
            return;
        }
        let Some(context) = self
            .session
            .as_ref()
            .map(|session| session.experiment_context())
        else {
            return;
        };
        let generation = self.experiment_generation;
        self.experiment_ui.polling_run_id = Some(run_id.clone());
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(DETAIL_POLL_INTERVAL).await;
            let task_context = context.clone();
            let task_run_id = run_id.clone();
            let fetched = cx
                .background_executor()
                .spawn(async move {
                    let run = task_context
                        .get_run(&task_run_id)
                        .map_err(|error| error.to_string())?;
                    let terminal = !run_is_active(&run.status);
                    let detail = fetch_run_detail(&task_context, &task_run_id);
                    Ok::<_, String>((run, terminal, detail))
                })
                .await;
            let mut keep_polling = false;
            let _ = this.update(cx, |this, cx| {
                if generation != this.experiment_generation {
                    return;
                }
                if this.experiment_ui.active_run_id.as_deref() != Some(run_id.as_str()) {
                    if this.experiment_ui.polling_run_id.as_deref() == Some(run_id.as_str()) {
                        this.experiment_ui.polling_run_id = None;
                    }
                    return;
                }
                match fetched {
                    Ok((run, terminal, detail)) => {
                        upsert_experiment_run(&mut this.experiment_ui.runs, run.clone());
                        if this.experiment_ui.selected_run_id.as_deref() == Some(run.id.as_str()) {
                            this.experiment_ui.selected_run = Some(run.clone());
                            this.experiment_ui.apply_detail_snapshot(&run.id, detail);
                        }
                        if terminal {
                            this.experiment_ui.active_run_id = None;
                            this.experiment_ui.polling_run_id = None;
                            this.experiment_ui.canceling = false;
                            let status = run.status.clone();
                            this.status = Status {
                                tone: run_status_tone(&status),
                                message: format!("实验{} · {}", run_status_label(&status), run.id),
                            };
                            this.refresh_experiment_runs(cx);
                        } else {
                            keep_polling = true;
                            if this.experiment_ui.selected_run_id.as_deref()
                                == Some(run.id.as_str())
                            {
                                this.experiment_ui.detail_loading = false;
                            }
                        }
                        cx.notify();
                    }
                    Err(error) => {
                        keep_polling = true;
                        if this.experiment_ui.selected_run_id.as_deref() == Some(run_id.as_str()) {
                            this.experiment_ui.detail_loading = false;
                            this.experiment_ui.detail_error = Some(error);
                        }
                        cx.notify();
                    }
                }
            });
            if !keep_polling {
                break;
            }
        })
        .detach();
    }

    fn start_experiment_action(&mut self, cx: &mut Context<Self>) {
        if self.experiment_ui.starting {
            return;
        }
        self.experiment_ui.start_error = None;
        if self.experiment_ui.active_run_id.is_some() {
            self.experiment_ui.start_error =
                Some("已有实验正在运行，请等待结束或先取消。".to_string());
            cx.notify();
            return;
        }
        if self.experiment_ui.config.is_none() {
            self.experiment_ui.start_error = Some("尚未读取到实验配置，无法启动运行。".to_string());
            cx.notify();
            return;
        }
        let parameters = match parse_experiment_parameters(&mut self.experiment_ui) {
            Ok(parameters) => parameters,
            Err(_) => {
                cx.notify();
                return;
            }
        };
        if !self.experiment_ui.environment_is_ready() {
            self.experiment_ui.start_error =
                Some("运行环境未就绪，请先检测环境并确认状态为“就绪”。".to_string());
            cx.notify();
            return;
        }
        let Some(context) = self
            .session
            .as_ref()
            .map(|session| session.experiment_context())
        else {
            self.experiment_ui.start_error = Some("项目尚未打开。".to_string());
            cx.notify();
            return;
        };
        let generation = self.experiment_generation;
        let input = self.experiment_ui.python_input.trim().to_string();
        let python = (!input.is_empty()).then(|| PathBuf::from(input));
        self.experiment_ui.starting = true;
        self.experiment_ui.canceling = false;
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            context
                .start_experiment(parameters, python.as_deref())
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.experiment_generation {
                    return;
                }
                this.experiment_ui.starting = false;
                match result {
                    Ok(run) => {
                        this.experiment_ui.start_error = None;
                        this.experiment_ui.validation_error = None;
                        this.experiment_ui.active_run_id = Some(run.id.clone());
                        this.experiment_ui.selected_run_id = Some(run.id.clone());
                        this.experiment_ui.detail_for_run_id = None;
                        this.experiment_ui.clear_detail_payload();
                        this.experiment_ui.selected_run = Some(run.clone());
                        upsert_experiment_run(&mut this.experiment_ui.runs, run.clone());
                        this.status = Status {
                            tone: Tone::Info,
                            message: format!("实验已启动 · {}", run.id),
                        };
                        this.load_experiment_run_detail(run.id.clone(), cx);
                        this.ensure_active_experiment_poll(run.id, cx);
                    }
                    Err(error) => {
                        this.experiment_ui.start_error = Some(error.clone());
                        this.status = Status {
                            tone: Tone::Error,
                            message: format!("实验启动失败：{error}"),
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn cancel_experiment_action(&mut self, cx: &mut Context<Self>) {
        let Some(run_id) = self.experiment_ui.active_run_id.clone() else {
            self.status = Status {
                tone: Tone::Info,
                message: "当前没有正在运行的实验。".to_string(),
            };
            cx.notify();
            return;
        };
        if self.experiment_ui.canceling {
            return;
        }
        let Some(context) = self
            .session
            .as_ref()
            .map(|session| session.experiment_context())
        else {
            return;
        };
        let generation = self.experiment_generation;
        self.experiment_ui.canceling = true;
        self.experiment_ui.start_error = None;
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { context.cancel(&run_id).map_err(|error| error.to_string()) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.experiment_generation {
                    return;
                }
                this.experiment_ui.canceling = false;
                match result {
                    Ok(()) => {
                        this.status = Status {
                            tone: Tone::Warn,
                            message: "已请求取消活动实验，等待进程结束…".to_string(),
                        };
                        if let Some(active_id) = this.experiment_ui.active_run_id.clone() {
                            this.ensure_active_experiment_poll(active_id, cx);
                        }
                    }
                    Err(error) => {
                        this.experiment_ui.start_error = Some(format!("取消失败：{error}"));
                        this.status = Status {
                            tone: Tone::Error,
                            message: format!("取消失败：{error}"),
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_experiment_boolean(&mut self, name: String, cx: &mut Context<Self>) {
        if let Some(draft) = self
            .experiment_ui
            .parameters
            .iter_mut()
            .find(|draft| draft.name == name)
        {
            draft.bool_value = !draft.bool_value;
            draft.error = None;
        }
        self.experiment_ui.validation_error = None;
        self.experiment_ui.start_error = None;
        cx.notify();
    }

    fn set_experiment_enum(&mut self, name: String, value: String, cx: &mut Context<Self>) {
        if let Some(draft) = self
            .experiment_ui
            .parameters
            .iter_mut()
            .find(|draft| draft.name == name)
        {
            draft.enum_value = Some(value);
            draft.error = None;
        }
        self.experiment_ui.validation_error = None;
        self.experiment_ui.start_error = None;
        cx.notify();
    }

    fn read_experiment_artifact(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(run_id) = self.experiment_ui.selected_run_id.clone() else {
            return;
        };
        let Some(context) = self
            .session
            .as_ref()
            .map(|session| session.experiment_context())
        else {
            return;
        };
        let generation = self.experiment_generation;
        let request = self.experiment_ui.artifact_request.wrapping_add(1);
        self.experiment_ui.artifact_request = request;
        self.experiment_ui.selected_artifact = Some(name.clone());
        self.experiment_ui.artifact_error = None;
        self.experiment_ui.artifact_loading = true;
        cx.notify();
        let task_run_id = run_id.clone();
        let task = cx.background_executor().spawn(async move {
            context
                .read_artifact(&task_run_id, &name)
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.experiment_generation
                    || request != this.experiment_ui.artifact_request
                    || this.experiment_ui.selected_run_id != Some(run_id)
                {
                    return;
                }
                this.experiment_ui.artifact_loading = false;
                match result {
                    Ok(data) => {
                        this.experiment_ui.artifact_preview = Some(data);
                        this.experiment_ui.artifact_error = None;
                    }
                    Err(error) => {
                        this.experiment_ui.artifact_error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn upsert_experiment_run(runs: &mut Vec<ExperimentRunView>, run: ExperimentRunView) {
    if let Some(existing) = runs.iter_mut().find(|existing| existing.id == run.id) {
        *existing = run;
    } else {
        runs.insert(0, run);
    }
}

impl HeronApp {
    pub(super) fn render_experiments(&self, cx: &mut Context<Self>) -> AnyElement {
        let config = self.experiment_ui.config.as_ref();
        let config_caption = match config {
            Some(config) => format!(
                "{} · {} · {}",
                config.experiment_name,
                config.experiment_id,
                runner_kind_label(&config.runner_kind)
            ),
            None if self.experiment_ui.config_loading => "正在读取实验配置…".to_string(),
            None if self.experiment_ui.config_loaded => "项目未配置实验".to_string(),
            None => "等待读取实验配置".to_string(),
        };
        let has_active = self.experiment_ui.active_run_id.is_some();
        let env_ready = self.experiment_ui.environment_is_ready();
        let run_enabled =
            config.is_some() && env_ready && !self.experiment_ui.starting && !has_active;
        let run_label = if self.experiment_ui.starting {
            "启动中…"
        } else {
            "运行"
        };
        let cancel_label = if self.experiment_ui.canceling {
            "取消中…"
        } else {
            "取消运行"
        };

        let mut banners: Vec<AnyElement> = Vec::new();
        if let Some(active_id) = self.experiment_ui.active_run_id.as_ref() {
            let viewing_history = self
                .experiment_ui
                .selected_run_id
                .as_deref()
                .is_some_and(|selected| selected != active_id.as_str());
            let detail = if viewing_history {
                format!(
                    "活动运行 {active_id} 正在执行；当前查看的是另一条历史运行，取消按钮仍作用于活动运行。"
                )
            } else {
                format!("活动运行 {active_id} 正在执行，正在轮询状态、事件和日志。")
            };
            banners.push(
                div()
                    .debug_selector(|| "experiment-active-notice".to_string())
                    .flex_none()
                    .px_4()
                    .py_1()
                    .bg(rgb(ACCENT_SOFT))
                    .border_b_1()
                    .border_color(rgb(0xCAD8FA))
                    .text_size(px(11.))
                    .text_color(rgb(ACCENT))
                    .child(detail)
                    .into_any_element(),
            );
        } else if self.experiment_ui.starting {
            banners.push(
                div()
                    .debug_selector(|| "experiment-active-notice".to_string())
                    .flex_none()
                    .px_4()
                    .py_1()
                    .bg(rgb(ACCENT_SOFT))
                    .border_b_1()
                    .border_color(rgb(0xCAD8FA))
                    .text_size(px(11.))
                    .text_color(rgb(ACCENT))
                    .child("实验正在启动（校验配置与环境），请稍候…")
                    .into_any_element(),
            );
        }
        if let Some(error) = &self.experiment_ui.validation_error {
            banners.push(
                div()
                    .debug_selector(|| "experiment-validation-error".to_string())
                    .flex_none()
                    .px_4()
                    .py_1()
                    .bg(rgb(0xFFF7F7))
                    .border_b_1()
                    .border_color(rgb(0xF0D0D0))
                    .text_size(px(11.))
                    .text_color(rgb(ERROR))
                    .child(error.clone())
                    .into_any_element(),
            );
        }
        if let Some(error) = &self.experiment_ui.start_error {
            banners.push(
                div()
                    .debug_selector(|| "experiment-start-error".to_string())
                    .flex_none()
                    .px_4()
                    .py_1()
                    .bg(rgb(0xFFF7F7))
                    .border_b_1()
                    .border_color(rgb(0xF0D0D0))
                    .text_size(px(11.))
                    .text_color(rgb(ERROR))
                    .child(error.clone())
                    .into_any_element(),
            );
        }

        let header = div()
            .debug_selector(|| "experiment-header".to_string())
            .flex_none()
            .h(px(42.))
            .px_4()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_3()
            .bg(rgb(PANEL))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w(px(0.))
                    .gap(px(1.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(TEXT))
                            .child("实验运行"),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(rgb(MUTED))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .truncate()
                            .child(config_caption),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .flex_none()
                    .child(experiment_button(
                        "检测环境",
                        "experiment-env-probe",
                        ExperimentButtonKind::Secondary,
                        !self.experiment_ui.environment_loading,
                        |this, cx| this.probe_experiment_environment(cx),
                        cx,
                    ))
                    .child(experiment_button(
                        run_label,
                        "experiment-run",
                        ExperimentButtonKind::Primary,
                        run_enabled,
                        |this, cx| this.start_experiment_action(cx),
                        cx,
                    ))
                    .child(experiment_button(
                        cancel_label,
                        "experiment-cancel",
                        ExperimentButtonKind::Danger,
                        has_active && !self.experiment_ui.canceling,
                        |this, cx| this.cancel_experiment_action(cx),
                        cx,
                    )),
            );

        div()
            .id("experiments-panel")
            .debug_selector(|| "experiments-panel".to_string())
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .child(header)
            .children(banners)
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .child(
                        div()
                            .w(px(310.))
                            .h_full()
                            .flex_none()
                            .bg(rgb(SIDEBAR))
                            .border_r_1()
                            .border_color(rgb(BORDER))
                            .child(
                                div()
                                    .id("experiment-left-scroll")
                                    .flex_1()
                                    .min_h(px(0.))
                                    .w_full()
                                    .overflow_y_scroll()
                                    .p_3()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(self.render_experiment_config(cx))
                                    .child(self.render_experiment_environment(cx))
                                    .child(self.render_experiment_parameters(cx)),
                            ),
                    )
                    .child(self.render_experiment_history_and_detail(cx)),
            )
            .into_any_element()
    }

    fn render_experiment_config(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut content = div().flex().flex_col().gap_1().w_full();
        content = content.child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(MUTED))
                        .child("实验配置"),
                )
                .child(div().text_size(px(10.)).text_color(rgb(FAINT)).child(
                    if self.experiment_ui.config_loading {
                        "读取中…"
                    } else {
                        ""
                    },
                )),
        );
        if let Some(error) = &self.experiment_ui.config_error {
            content = content.child(
                div()
                    .debug_selector(|| "experiment-config-error".to_string())
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .text_size(px(11.))
                    .text_color(rgb(ERROR))
                    .child(error.clone())
                    .child(experiment_button(
                        "重试读取配置",
                        "experiment-config-retry",
                        ExperimentButtonKind::Secondary,
                        true,
                        |this, cx| this.refresh_experiment_config(cx),
                        cx,
                    )),
            );
        }
        if let Some(config) = &self.experiment_ui.config {
            content = content
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(TEXT))
                        .child(config.experiment_name.clone()),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(rgb(MUTED))
                        .child(format!(
                            "{} · {}",
                            config.experiment_id,
                            runner_kind_label(&config.runner_kind)
                        )),
                )
                .child(
                    div()
                        .w_full()
                        .text_size(px(10.5))
                        .text_color(rgb(MUTED))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .truncate()
                        .child(format!("入口 {}", config.entry)),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(rgb(MUTED))
                        .child(format!(
                            "超时 {} 秒 · {} 个参数 · {} 个产物",
                            config.timeout_seconds,
                            config.parameters.len(),
                            config.outputs.len()
                        )),
                );
            if !config.outputs.is_empty() {
                content = content.child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap_1()
                        .children(config.outputs.iter().take(8).map(|output| {
                            div()
                                .px(px(6.))
                                .py(px(1.))
                                .rounded_md()
                                .bg(rgb(PANEL))
                                .border_1()
                                .border_color(rgb(BORDER))
                                .text_size(px(9.5))
                                .text_color(rgb(MUTED))
                                .child(format!("{} · {}", output.name, output.format))
                                .into_any_element()
                        })),
                );
            }
        } else if self.experiment_ui.config_loaded && self.experiment_ui.config_error.is_none() {
            content = content.child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(MUTED))
                    .child("项目没有 experiments/experiment.yaml 运行配置。"),
            );
        }
        experiment_section(content)
    }

    fn render_experiment_environment(&self, cx: &mut Context<Self>) -> AnyElement {
        let (state_label, state_tone) = if self.experiment_ui.environment_loading {
            ("检测中…".to_string(), Tone::Info)
        } else if self.experiment_ui.environment_error.is_some() {
            ("检测失败".to_string(), Tone::Error)
        } else if let Some(environment) = &self.experiment_ui.environment {
            (
                environment_state_label(environment.state).to_string(),
                environment_state_tone(environment.state),
            )
        } else {
            ("未检测".to_string(), Tone::Info)
        };
        let (_, state_color) = if self.experiment_ui.environment_error.is_some() {
            (String::new(), ERROR)
        } else {
            (String::new(), state_tone.color())
        };
        let mut content = div()
            .flex()
            .flex_col()
            .gap_1()
            .w_full()
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(MUTED))
                            .child("运行环境"),
                    )
                    .child(
                        div()
                            .debug_selector(|| "experiment-env-state".to_string())
                            .px(px(6.))
                            .py(px(1.))
                            .rounded_md()
                            .bg(rgb(PANEL))
                            .border_1()
                            .border_color(rgb(BORDER))
                            .text_size(px(10.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(state_color))
                            .child(state_label.clone()),
                    ),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(rgb(MUTED))
                    .child("Python 解释器路径（留空使用自动探测）"),
            )
            .child(self.render_experiment_input(
                ExperimentField::PythonPath,
                "experiment-python-input".to_string(),
                "留空自动探测，或输入绝对路径".to_string(),
                cx,
            ));
        let env_busy = self.experiment_ui.environment_loading;
        let mut env_actions = div()
            .w_full()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap_1()
            .child(experiment_button(
                if self.experiment_ui.selecting_python {
                    "选择中…"
                } else {
                    "选择解释器…"
                },
                "experiment-env-pick",
                ExperimentButtonKind::Secondary,
                !env_busy && !self.experiment_ui.selecting_python,
                |this, cx| this.pick_experiment_python_action(cx),
                cx,
            ))
            .child(experiment_button(
                "验证并保存",
                "experiment-env-save",
                ExperimentButtonKind::Secondary,
                !env_busy
                    && !self.experiment_ui.starting
                    && !self.experiment_ui.python_input.trim().is_empty(),
                |this, cx| this.save_experiment_python_action(cx),
                cx,
            ));
        if self.experiment_ui.saved_python.is_some() {
            env_actions = env_actions.child(experiment_button(
                "清除配置",
                "experiment-env-clear",
                ExperimentButtonKind::Secondary,
                !env_busy && !self.experiment_ui.starting,
                |this, cx| this.clear_experiment_python_action(cx),
                cx,
            ));
        }
        content = content.child(env_actions);
        if let Some(saved) = &self.experiment_ui.saved_python {
            content = content.child(
                div()
                    .debug_selector(|| "experiment-env-stored".to_string())
                    .w_full()
                    .text_size(px(10.))
                    .text_color(rgb(MUTED))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .truncate()
                    .child(format!("已保存设置：{saved}")),
            );
        }
        if let Some(environment) = &self.experiment_ui.environment {
            let interpreter = environment
                .interpreter
                .as_ref()
                .map(|interpreter| {
                    let version = interpreter
                        .version
                        .as_ref()
                        .map(|version| format!(" · Python {version}"))
                        .unwrap_or_default();
                    format!("{}{}", interpreter.path, version)
                })
                .unwrap_or_else(|| "未选择解释器".to_string());
            content = content.child(
                div()
                    .debug_selector(|| "experiment-interpreter".to_string())
                    .w_full()
                    .text_size(px(10.))
                    .text_color(rgb(MUTED))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .truncate()
                    .child(format!("解释器：{interpreter}")),
            );
            if environment.state == EnvironmentState::NotApplicable {
                content = content.child(
                    div()
                        .text_size(px(10.))
                        .text_color(rgb(MUTED))
                        .child("该实验使用可执行 Runner，无需 Python 环境。"),
                );
            }
            if !environment.missing_dependencies.is_empty() {
                content = content.child(div().text_size(px(10.5)).text_color(rgb(WARN)).child(
                    format!("缺少依赖：{}", environment.missing_dependencies.join("、")),
                ));
            }
            if let Some(failure) = &environment.failure {
                content = content.child(
                    div()
                        .debug_selector(|| "experiment-env-failure".to_string())
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .text_size(px(10.5))
                        .text_color(rgb(ERROR))
                        .child(failure.message.clone())
                        .children(failure.hint.clone().map(|hint| {
                            div()
                                .text_color(rgb(MUTED))
                                .child(format!("建议：{hint}"))
                                .into_any_element()
                        })),
                );
            }
        }
        if self.experiment_ui.environment_dirty {
            content = content.child(
                div()
                    .debug_selector(|| "experiment-env-stale".to_string())
                    .text_size(px(10.5))
                    .text_color(rgb(WARN))
                    .child("解释器路径已修改，点击“验证并保存”后生效。"),
            );
        }
        if let Some(error) = &self.experiment_ui.environment_error {
            content = content.child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .text_size(px(10.5))
                    .text_color(rgb(ERROR))
                    .child(error.clone())
                    .child(experiment_button(
                        "重新检测",
                        "experiment-env-retry",
                        ExperimentButtonKind::Secondary,
                        true,
                        |this, cx| this.probe_experiment_environment(cx),
                        cx,
                    )),
            );
        }
        experiment_section(content)
    }

    fn render_experiment_parameters(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut content = div().flex().flex_col().gap_2().w_full().child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(MUTED))
                        .child("参数"),
                )
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(rgb(FAINT))
                        .child(format!("{} 项", self.experiment_ui.parameters.len())),
                ),
        );
        if self.experiment_ui.parameters.is_empty() {
            content = content.child(div().text_size(px(10.5)).text_color(rgb(FAINT)).child(
                if self.experiment_ui.config.is_some() {
                    "该实验没有可配置参数。"
                } else {
                    "读取实验配置后显示参数。"
                },
            ));
            return experiment_section(content);
        }
        for (index, parameter) in self.experiment_ui.parameters.iter().enumerate() {
            let name = parameter.name.clone();
            let control_selector = format!("experiment-param-{name}");
            let error_selector = format!("experiment-param-{name}-error");
            let mut row = div()
                .id(("experiment-param-row", index))
                .w_full()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(TEXT))
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(9.5))
                                .text_color(rgb(FAINT))
                                .child(parameter_hint(parameter)),
                        ),
                );
            match &parameter.spec {
                ParameterSpec::Integer(_) | ParameterSpec::Number(_) | ParameterSpec::String(_) => {
                    let placeholder = match &parameter.spec {
                        ParameterSpec::Integer(_) => "输入整数",
                        ParameterSpec::Number(_) => "输入数字",
                        _ => "输入文本",
                    };
                    row = row.child(self.render_experiment_input(
                        ExperimentField::Parameter(name.clone()),
                        control_selector,
                        placeholder.to_string(),
                        cx,
                    ));
                }
                ParameterSpec::Boolean(_) => {
                    let bool_name = name.clone();
                    let value_label = if parameter.bool_value {
                        "是（true）"
                    } else {
                        "否（false）"
                    };
                    row = row.child(
                        div()
                            .id(control_selector.clone())
                            .debug_selector(move || control_selector.clone())
                            .h(px(28.))
                            .px_2()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(BORDER))
                            .bg(rgb(PANEL))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(0xEEF2F7)))
                            .text_size(px(11.5))
                            .text_color(rgb(TEXT))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_experiment_boolean(bool_name.clone(), cx);
                            }))
                            .child(value_label)
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(rgb(ACCENT))
                                    .child("点击切换"),
                            ),
                    );
                }
                ParameterSpec::Enum(spec) => {
                    let options = spec.options.clone();
                    let selected = parameter.enum_value.clone();
                    let option_selector_prefix = control_selector.clone();
                    row = row.child(
                        div()
                            .id(control_selector.clone())
                            .debug_selector(move || control_selector.clone())
                            .w_full()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap_1()
                            .children(options.into_iter().enumerate().map(
                                |(option_index, option)| {
                                    let active = selected.as_deref() == Some(option.as_str());
                                    let option_name = name.clone();
                                    let option_value = option.clone();
                                    let selector =
                                        format!("{option_selector_prefix}-option-{option_index}");
                                    div()
                                        .id(format!(
                                            "experiment-enum-option-{index}-{option_index}"
                                        ))
                                        .debug_selector(move || selector.clone())
                                        .px_2()
                                        .py(px(4.))
                                        .rounded_md()
                                        .border_1()
                                        .border_color(rgb(if active { ACCENT } else { BORDER }))
                                        .bg(rgb(if active { ACCENT_SOFT } else { PANEL }))
                                        .cursor_pointer()
                                        .hover(|style| style.bg(rgb(0xEEF2F7)))
                                        .text_size(px(11.))
                                        .text_color(rgb(if active { ACCENT } else { TEXT }))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.set_experiment_enum(
                                                option_name.clone(),
                                                option_value.clone(),
                                                cx,
                                            );
                                        }))
                                        .child(option)
                                        .into_any_element()
                                },
                            )),
                    );
                }
                ParameterSpec::File(spec) => {
                    let selecting =
                        self.experiment_ui.selecting_input.as_deref() == Some(name.as_str());
                    let label = parameter
                        .file_label
                        .clone()
                        .unwrap_or_else(|| "未选择文件".to_string());
                    let has_file = parameter.file_value.is_some();
                    let select_name = name.clone();
                    let select_format = spec.format.clone();
                    let select_selector = format!("experiment-param-{name}-select");
                    let value_selector = control_selector.clone();
                    row = row.child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id(control_selector.clone())
                                    .debug_selector(move || value_selector.clone())
                                    .flex_1()
                                    .min_w(px(0.))
                                    .h(px(28.))
                                    .px_2()
                                    .flex()
                                    .items_center()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(rgb(BORDER))
                                    .bg(rgb(PANEL))
                                    .text_size(px(10.5))
                                    .text_color(rgb(if has_file { TEXT } else { MUTED }))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .truncate()
                                    .child(label),
                            )
                            .child(
                                div()
                                    .id(select_selector.clone())
                                    .debug_selector(move || select_selector.clone())
                                    .flex_none()
                                    .px_2()
                                    .py(px(5.))
                                    .rounded_md()
                                    .border_1()
                                    .border_color(rgb(BORDER))
                                    .bg(rgb(PANEL))
                                    .cursor_pointer()
                                    .hover(|style| style.opacity(0.88))
                                    .text_size(px(11.))
                                    .text_color(rgb(if selecting { FAINT } else { 0x374151 }))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if !selecting {
                                            this.select_experiment_file_action(
                                                select_name.clone(),
                                                select_format.clone(),
                                                cx,
                                            );
                                        }
                                    }))
                                    .child(if selecting {
                                        "选择中…"
                                    } else {
                                        "选择文件"
                                    }),
                            ),
                    );
                }
            }
            if let Some(error) = &parameter.error {
                row = row.child(
                    div()
                        .debug_selector(move || error_selector.clone())
                        .text_size(px(10.))
                        .text_color(rgb(ERROR))
                        .child(error.clone()),
                );
            }
            content = content.child(row);
        }
        experiment_section(content)
    }

    fn render_experiment_input(
        &self,
        field: ExperimentField,
        selector: String,
        placeholder: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.experiment_ui.active_field.as_ref() == Some(&field);
        let value = self
            .experiment_field_text(&field)
            .unwrap_or_default()
            .to_string();
        let click_field = field.clone();
        let listener = cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.focus_experiment_field(click_field.clone(), window, cx);
        });
        let id_selector = selector.clone();
        let debug_selector = selector;
        let mut input = div()
            .id(id_selector)
            .debug_selector(move || debug_selector.clone())
            .h(px(28.))
            .w_full()
            .px_2()
            .flex()
            .items_center()
            .rounded_md()
            .border_1()
            .border_color(rgb(if active { ACCENT } else { BORDER }))
            .bg(rgb(if active { 0xFAFBFD } else { PANEL }))
            .text_size(px(11.5))
            .text_color(rgb(TEXT))
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(MouseButton::Left, listener);
        if active {
            input = input
                .track_focus(&self.experiment_focus)
                .on_key_down(cx.listener(Self::on_experiment_key_down))
                .child(ExperimentInputElement {
                    app: cx.entity(),
                    field,
                });
        } else if value.is_empty() {
            input = input.child(
                div()
                    .text_size(px(10.5))
                    .text_color(rgb(FAINT))
                    .child(placeholder),
            );
        } else {
            input = input.child(
                div()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(rgb(TEXT))
                    .child(single_line_display(&value)),
            );
        }
        input.into_any_element()
    }

    fn render_experiment_history_and_detail(&self, cx: &mut Context<Self>) -> AnyElement {
        let run_count = self.experiment_ui.runs.len();
        let mut history_rows: Vec<AnyElement> = Vec::new();
        if let Some(error) = &self.experiment_ui.runs_error {
            history_rows.push(
                div()
                    .debug_selector(|| "experiment-runs-error".to_string())
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .text_size(px(10.5))
                    .text_color(rgb(ERROR))
                    .child(error.clone())
                    .child(experiment_button(
                        "重试",
                        "experiment-runs-retry",
                        ExperimentButtonKind::Secondary,
                        true,
                        |this, cx| this.refresh_experiment_runs(cx),
                        cx,
                    ))
                    .into_any_element(),
            );
        }
        if history_rows.is_empty() && self.experiment_ui.runs.is_empty() {
            history_rows.push(
                div()
                    .p_3()
                    .text_size(px(11.))
                    .text_color(rgb(FAINT))
                    .child(if self.experiment_ui.runs_loading {
                        "正在读取运行历史…"
                    } else {
                        "暂无运行记录"
                    })
                    .into_any_element(),
            );
        }
        for (index, run) in self.experiment_ui.runs.iter().enumerate() {
            let selected = self.experiment_ui.selected_run_id.as_deref() == Some(run.id.as_str());
            let active = run_is_active(&run.status);
            let run_id = run.id.clone();
            let selector = format!("experiment-run-{index}");
            let params = compact_json(&run.parameters, 54);
            let status_color = run_status_tone(&run.status).color();
            history_rows.push(
                div()
                    .id(("experiment-run-row", index))
                    .debug_selector(move || selector.clone())
                    .px_3()
                    .py(px(5.))
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .border_b_1()
                    .border_color(rgb(0xEEF2F7))
                    .bg(rgb(if selected { ACCENT_SOFT } else { PANEL }))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(0xF1F5FB)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_experiment_run(run_id.clone(), cx);
                    }))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .w(px(6.))
                                            .h(px(6.))
                                            .rounded_full()
                                            .bg(rgb(status_color)),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(rgb(status_color))
                                            .child(run_status_label(&run.status).to_string()),
                                    )
                                    .child(if active {
                                        div()
                                            .text_size(px(9.5))
                                            .text_color(rgb(ACCENT))
                                            .child("活动")
                                            .into_any_element()
                                    } else {
                                        div().into_any_element()
                                    }),
                            )
                            .child(
                                div()
                                    .font_family(code_font())
                                    .text_size(px(10.))
                                    .text_color(rgb(MUTED))
                                    .child(short_run_id(&run.id)),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .truncate()
                            .text_size(px(10.))
                            .text_color(rgb(MUTED))
                            .child(params),
                    )
                    .into_any_element(),
            );
        }

        let history = div()
            .flex_none()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .flex_none()
                    .h(px(30.))
                    .px_3()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(MUTED))
                            .child(format!("运行历史 · {run_count}")),
                    )
                    .child(
                        div()
                            .id("experiment-runs-refresh")
                            .debug_selector(|| "experiment-runs-refresh".to_string())
                            .px_2()
                            .py(px(2.))
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(0xEEF2F7)))
                            .text_size(px(10.5))
                            .text_color(rgb(ACCENT))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.refresh_experiment_runs(cx);
                            }))
                            .child(if self.experiment_ui.runs_loading {
                                "刷新中…"
                            } else {
                                "刷新"
                            }),
                    ),
            )
            .child(
                div()
                    .id("experiment-history-scroll")
                    .debug_selector(|| "experiment-history".to_string())
                    .h(px(104.))
                    .w_full()
                    .overflow_y_scroll()
                    .children(history_rows),
            );

        let selected_id = self.experiment_ui.selected_run_id.clone();
        let selected_status = self
            .experiment_ui
            .selected_run
            .as_ref()
            .map(|run| run.status.clone())
            .or_else(|| {
                self.experiment_ui
                    .runs
                    .iter()
                    .find(|run| Some(run.id.as_str()) == selected_id.as_deref())
                    .map(|run| run.status.clone())
            });
        let detail_header = div()
            .flex_none()
            .h(px(30.))
            .px_3()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(rgb(0xEEF2F7))
            .child(
                div()
                    .text_size(px(11.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(MUTED))
                    .child("运行详情"),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .text_size(px(10.))
                    .text_color(rgb(MUTED))
                    .children(selected_status.as_deref().map(|status| {
                        div()
                            .text_color(rgb(run_status_tone(status).color()))
                            .child(run_status_label(status).to_string())
                            .into_any_element()
                    }))
                    .children(self.experiment_ui.detail_loading.then(|| {
                        div()
                            .debug_selector(|| "experiment-detail-loading".to_string())
                            .text_color(rgb(ACCENT))
                            .child("加载中…")
                            .into_any_element()
                    }))
                    .children(selected_id.map(|id| {
                        div()
                            .font_family(code_font())
                            .child(short_run_id(&id))
                            .into_any_element()
                    })),
            );

        let mut detail_children: Vec<AnyElement> = Vec::new();
        if let Some(error) = &self.experiment_ui.detail_error {
            detail_children.push(
                div()
                    .debug_selector(|| "experiment-detail-error".to_string())
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(0xF0D0D0))
                    .bg(rgb(0xFFF7F7))
                    .text_size(px(10.5))
                    .text_color(rgb(ERROR))
                    .child(format!("详情加载失败：{error}"))
                    .into_any_element(),
            );
        }
        let Some(selected_run) = self.experiment_ui.selected_run.as_ref() else {
            if self.experiment_ui.detail_loading || self.experiment_ui.has_detail_errors() {
                detail_children.push(
                    div()
                        .debug_selector(|| "experiment-detail-state".to_string())
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .p_2()
                        .children(self.experiment_ui.detail_loading.then(|| {
                            div()
                                .debug_selector(|| "experiment-detail-progress".to_string())
                                .text_size(px(10.5))
                                .text_color(rgb(MUTED))
                                .child("正在读取运行详情…")
                                .into_any_element()
                        }))
                        .children(
                            (self.experiment_ui.has_detail_errors()
                                && !self.experiment_ui.detail_loading)
                                .then(|| self.experiment_ui.selected_run_id.clone())
                                .flatten()
                                .map(|run_id| {
                                    experiment_button(
                                        "重新读取详情",
                                        "experiment-detail-retry",
                                        ExperimentButtonKind::Secondary,
                                        !self.experiment_ui.detail_loading,
                                        move |this, cx| {
                                            this.load_experiment_run_detail(run_id.clone(), cx)
                                        },
                                        cx,
                                    )
                                }),
                        )
                        .into_any_element(),
                );
            } else {
                detail_children.push(
                    div()
                        .p_3()
                        .text_size(px(11.))
                        .text_color(rgb(FAINT))
                        .child("选择一条运行记录查看状态、指标、事件和日志。")
                        .into_any_element(),
                );
            }
            return div()
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .flex()
                .flex_col()
                .bg(rgb(PANEL))
                .child(history)
                .child(detail_header)
                .child(
                    div()
                        .id("experiment-detail-scroll")
                        .flex_1()
                        .min_h(px(0.))
                        .overflow_y_scroll()
                        .children(detail_children),
                )
                .into_any_element();
        };

        let status_color = run_status_tone(&selected_run.status).color();
        let mut overview = div()
            .debug_selector(|| "experiment-detail".to_string())
            .w_full()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(rgb(BORDER))
            .bg(rgb(0xFAFBFD))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .debug_selector(|| "experiment-detail-status".to_string())
                            .text_size(px(12.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(status_color))
                            .child(run_status_label(&selected_run.status).to_string()),
                    )
                    .child(
                        div()
                            .font_family(code_font())
                            .text_size(px(10.))
                            .text_color(rgb(MUTED))
                            .child(selected_run.id.clone()),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .text_size(px(10.5))
                    .text_color(rgb(MUTED))
                    .child(format!(
                        "参数校验：{}",
                        validation_status_label(&selected_run.validation_status)
                    ))
                    .child(format!(
                        "退出码：{}",
                        selected_run
                            .exit_code
                            .map(|code| code.to_string())
                            .unwrap_or_else(|| "—".to_string())
                    ))
                    .child(format!(
                        "插件：{} {}",
                        selected_run.plugin_id, selected_run.plugin_version
                    )),
            )
            .child(
                div()
                    .w_full()
                    .font_family(code_font())
                    .text_size(px(10.))
                    .text_color(rgb(TEXT))
                    .whitespace_normal()
                    .child(compact_json(&selected_run.parameters, 400)),
            );
        if selected_run.dirty {
            overview = overview.child(
                div()
                    .text_size(px(10.))
                    .text_color(rgb(WARN))
                    .child("运行时工作树包含未提交修改。"),
            );
        }
        if let Some(error) = &selected_run.error {
            overview = overview.child(
                div()
                    .debug_selector(|| "experiment-run-error".to_string())
                    .w_full()
                    .text_size(px(10.5))
                    .text_color(rgb(ERROR))
                    .whitespace_normal()
                    .child(error.clone()),
            );
        }
        if let Some(failure) = &selected_run.failure {
            overview = overview.child(
                div()
                    .debug_selector(|| "experiment-run-failure".to_string())
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .p_1()
                    .rounded_md()
                    .bg(rgb(0xFFF7F7))
                    .text_size(px(10.5))
                    .text_color(rgb(ERROR))
                    .child(format!("{} · {}", failure.code, failure.message))
                    .children(failure.hint.clone().map(|hint| {
                        div()
                            .text_color(rgb(MUTED))
                            .child(format!("建议：{hint}"))
                            .into_any_element()
                    }))
                    .children((!failure.missing_dependencies.is_empty()).then(|| {
                        div()
                            .text_color(rgb(WARN))
                            .child(format!(
                                "缺少依赖：{}",
                                failure.missing_dependencies.join("、")
                            ))
                            .into_any_element()
                    })),
            );
        }
        detail_children.push(overview.into_any_element());

        if self.experiment_ui.detail_loading || self.experiment_ui.has_detail_errors() {
            detail_children.push(
                div()
                    .debug_selector(|| "experiment-detail-state".to_string())
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .children(self.experiment_ui.detail_loading.then(|| {
                        div()
                            .debug_selector(|| "experiment-detail-progress".to_string())
                            .text_size(px(10.5))
                            .text_color(rgb(MUTED))
                            .child("正在读取运行详情…")
                            .into_any_element()
                    }))
                    .children(
                        (self.experiment_ui.has_detail_errors()
                            && !self.experiment_ui.detail_loading)
                            .then(|| self.experiment_ui.selected_run_id.clone())
                            .flatten()
                            .map(|run_id| {
                                experiment_button(
                                    "重新读取详情",
                                    "experiment-detail-retry",
                                    ExperimentButtonKind::Secondary,
                                    true,
                                    move |this, cx| {
                                        this.load_experiment_run_detail(run_id.clone(), cx)
                                    },
                                    cx,
                                )
                            }),
                    )
                    .into_any_element(),
            );
        }

        let is_active = matches!(selected_run.status.as_str(), "queued" | "running");
        let mut metric_children: Vec<AnyElement> = Vec::new();
        if self.experiment_ui.detail_loading {
            metric_children.push(
                div()
                    .debug_selector(|| "experiment-metrics-loading".to_string())
                    .text_size(px(10.5))
                    .text_color(rgb(MUTED))
                    .child("正在读取指标…")
                    .into_any_element(),
            );
        } else if let Some(error) = &self.experiment_ui.detail_errors.metrics {
            metric_children.push(
                div()
                    .debug_selector(|| "experiment-metrics-error".to_string())
                    .text_size(px(10.5))
                    .text_color(rgb(ERROR))
                    .child(format!("指标读取失败：{error}"))
                    .into_any_element(),
            );
        } else if self.experiment_ui.metrics.is_empty() {
            metric_children.push(
                div()
                    .debug_selector(|| "experiment-metrics-empty".to_string())
                    .text_size(px(10.5))
                    .text_color(rgb(FAINT))
                    .child(if is_active {
                        "运行结束后生成指标。"
                    } else {
                        "本次运行没有登记指标。"
                    })
                    .into_any_element(),
            );
        } else {
            let rows = self
                .experiment_ui
                .metrics
                .iter()
                .map(|metric| {
                    let selector = format!("experiment-metric-{}", metric.name);
                    div()
                        .id(format!("experiment-metric-row-{}", metric.name))
                        .debug_selector(move || selector.clone())
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .py(px(2.))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(rgb(MUTED))
                                .child(metric.name.clone()),
                        )
                        .child(
                            div()
                                .font_family(code_font())
                                .text_size(px(11.))
                                .text_color(rgb(TEXT))
                                .child(metric.value.clone()),
                        )
                        .into_any_element()
                })
                .collect::<Vec<_>>();
            metric_children.extend(rows);
        }
        detail_children.push(
            detail_section("指标")
                .debug_selector(|| "experiment-metrics".to_string())
                .child(div().flex().flex_col().children(metric_children))
                .into_any_element(),
        );

        let mut artifact_children: Vec<AnyElement> = Vec::new();
        let artifacts_loading =
            self.experiment_ui.detail_loading && self.experiment_ui.artifacts.is_empty();
        if artifacts_loading {
            artifact_children.push(
                div()
                    .debug_selector(|| "experiment-artifacts-loading".to_string())
                    .text_size(px(10.5))
                    .text_color(rgb(MUTED))
                    .child("正在读取产物…")
                    .into_any_element(),
            );
        } else if let Some(error) = &self.experiment_ui.detail_errors.artifacts {
            artifact_children.push(
                div()
                    .debug_selector(|| "experiment-artifacts-error".to_string())
                    .text_size(px(10.5))
                    .text_color(rgb(ERROR))
                    .child(format!("产物读取失败：{error}"))
                    .into_any_element(),
            );
        } else if self.experiment_ui.artifacts.is_empty() {
            artifact_children.push(
                div()
                    .debug_selector(|| "experiment-artifacts-empty".to_string())
                    .text_size(px(10.5))
                    .text_color(rgb(FAINT))
                    .child(if is_active {
                        "运行中，尚未产生产物。"
                    } else {
                        "本次运行没有登记产物。"
                    })
                    .into_any_element(),
            );
        }
        let show_artifacts =
            !artifacts_loading && self.experiment_ui.detail_errors.artifacts.is_none();
        for artifact in self
            .experiment_ui
            .artifacts
            .iter()
            .filter(|_| show_artifacts)
        {
            let name = artifact.name.clone();
            let selected =
                self.experiment_ui.selected_artifact.as_deref() == Some(artifact.name.as_str());
            let selector = format!("experiment-artifact-{}", artifact.name);
            let debug = selector.clone();
            artifact_children.push(
                div()
                    .id(format!("experiment-artifact-row-{}", artifact.name))
                    .debug_selector(move || debug.clone())
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_2()
                    .py(px(4.))
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(if selected { ACCENT } else { BORDER }))
                    .bg(rgb(if selected { ACCENT_SOFT } else { PANEL }))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(0xEEF2F7)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.read_experiment_artifact(name.clone(), cx);
                    }))
                    .child(
                        div()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(rgb(if selected { ACCENT } else { TEXT }))
                                    .child(artifact.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(9.5))
                                    .text_color(rgb(MUTED))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .truncate()
                                    .child(format!("{} · {} 字节", artifact.path, artifact.size)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(rgb(ACCENT))
                            .child("查看"),
                    )
                    .into_any_element(),
            );
        }
        if self.experiment_ui.artifact_loading {
            artifact_children.push(
                div()
                    .debug_selector(|| "experiment-artifact-loading".to_string())
                    .text_size(px(10.5))
                    .text_color(rgb(ACCENT))
                    .child("正在读取产物…")
                    .into_any_element(),
            );
        }
        if let Some(error) = &self.experiment_ui.artifact_error {
            artifact_children.push(
                div()
                    .debug_selector(|| "experiment-artifact-error".to_string())
                    .text_size(px(10.5))
                    .text_color(rgb(ERROR))
                    .child(error.clone())
                    .into_any_element(),
            );
        }
        if let Some(preview) = &self.experiment_ui.artifact_preview {
            let content = match std::str::from_utf8(&preview.bytes) {
                Ok(text) => {
                    let mut limited = text
                        .chars()
                        .take(ARTIFACT_PREVIEW_CHARS)
                        .collect::<String>();
                    if text.chars().count() > ARTIFACT_PREVIEW_CHARS {
                        limited.push_str("\n…（已截断预览）");
                    }
                    limited
                }
                Err(_) => format!(
                    "二进制产物 · {} 字节 · sha256 {}",
                    preview.size,
                    &preview.sha256[..preview.sha256.len().min(16)]
                ),
            };
            artifact_children.push(
                div()
                    .debug_selector(|| "experiment-artifact-preview".to_string())
                    .w_full()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(BORDER))
                    .bg(rgb(PANEL))
                    .font_family(code_font())
                    .text_size(px(10.))
                    .text_color(rgb(TEXT))
                    .whitespace_normal()
                    .child(content)
                    .into_any_element(),
            );
        }
        detail_children.push(
            detail_section("产物")
                .debug_selector(|| "experiment-artifacts".to_string())
                .child(div().flex().flex_col().gap_1().children(artifact_children))
                .into_any_element(),
        );

        let mut event_rows: Vec<AnyElement> = Vec::new();
        let event_start = self
            .experiment_ui
            .events
            .len()
            .saturating_sub(VISIBLE_EVENT_LIMIT);
        let events_loading =
            self.experiment_ui.detail_loading && self.experiment_ui.events.is_empty();
        if events_loading {
            event_rows.push(
                div()
                    .debug_selector(|| "experiment-events-loading".to_string())
                    .text_size(px(10.5))
                    .text_color(rgb(MUTED))
                    .child("正在读取事件…")
                    .into_any_element(),
            );
        } else if let Some(error) = &self.experiment_ui.detail_errors.events {
            event_rows.push(
                div()
                    .debug_selector(|| "experiment-events-error".to_string())
                    .text_size(px(10.5))
                    .text_color(rgb(ERROR))
                    .child(format!("事件读取失败：{error}"))
                    .into_any_element(),
            );
        } else if self.experiment_ui.events.is_empty() {
            event_rows.push(
                div()
                    .debug_selector(|| "experiment-events-empty".to_string())
                    .text_size(px(10.5))
                    .text_color(rgb(FAINT))
                    .child("没有进度或消息事件。")
                    .into_any_element(),
            );
        }
        for event in &self.experiment_ui.events[event_start..] {
            let selector = format!("experiment-event-{}", event.seq);
            let kind = match event.event_type {
                EventType::Progress => "进度",
                EventType::Message => "消息",
                EventType::Warning => "警告",
                EventType::Error => "错误",
            };
            let detail = event
                .message
                .as_deref()
                .filter(|message| !message.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    event
                        .progress
                        .map(|progress| format!("{:.0}%", progress * 100.))
                })
                .unwrap_or_else(|| "—".to_string());
            let color = match event.event_type {
                EventType::Error => ERROR,
                EventType::Warning => WARN,
                _ => MUTED,
            };
            event_rows.push(
                div()
                    .id(("experiment-event-row", event.seq))
                    .debug_selector(move || selector.clone())
                    .w_full()
                    .text_size(px(10.))
                    .text_color(rgb(color))
                    .whitespace_normal()
                    .child(format!("#{} {kind} · {detail}", event.seq))
                    .into_any_element(),
            );
        }
        let events_header = if self.experiment_ui.detail_loading
            || self.experiment_ui.detail_errors.events.is_some()
        {
            "事件".to_string()
        } else if self.experiment_ui.events.len() > VISIBLE_EVENT_LIMIT {
            format!(
                "事件 · {}（显示最近 {} 条）",
                self.experiment_ui.events.len(),
                VISIBLE_EVENT_LIMIT
            )
        } else {
            format!("事件 · {}", self.experiment_ui.events.len())
        };
        detail_children.push(
            detail_section(events_header)
                .debug_selector(|| "experiment-events".to_string())
                .child(div().flex().flex_col().gap_1().children(event_rows))
                .into_any_element(),
        );

        let stdout_error = self.experiment_ui.detail_errors.stdout.as_deref();
        let stderr_error = self.experiment_ui.detail_errors.stderr.as_deref();
        let logs_loading = self.experiment_ui.detail_loading
            && self.experiment_ui.stdout.is_empty()
            && self.experiment_ui.stderr.is_empty();
        let logs_empty = !self.experiment_ui.detail_loading
            && stdout_error.is_none()
            && stderr_error.is_none()
            && self.experiment_ui.stdout.is_empty()
            && self.experiment_ui.stderr.is_empty();
        let mut log_children: Vec<AnyElement> = Vec::new();
        if logs_loading {
            log_children.push(
                div()
                    .debug_selector(|| "experiment-logs-loading".to_string())
                    .text_size(px(10.5))
                    .text_color(rgb(MUTED))
                    .child("正在读取日志…")
                    .into_any_element(),
            );
        }
        if stdout_error.is_some() || !self.experiment_ui.stdout.is_empty() {
            log_children.push(log_section(
                "标准输出 stdout",
                "experiment-log-stdout",
                &self.experiment_ui.stdout,
                stdout_error,
            ));
        }
        if stderr_error.is_some() || !self.experiment_ui.stderr.is_empty() {
            log_children.push(log_section(
                "标准错误 stderr",
                "experiment-log-stderr",
                &self.experiment_ui.stderr,
                stderr_error,
            ));
        }
        if logs_empty {
            log_children.push(
                div()
                    .debug_selector(|| "experiment-logs-empty".to_string())
                    .text_size(px(10.5))
                    .text_color(rgb(FAINT))
                    .child("没有读取到日志。")
                    .into_any_element(),
            );
        }
        detail_children.push(
            detail_section("stdout / stderr")
                .debug_selector(|| "experiment-logs".to_string())
                .child(div().flex().flex_col().gap_1().children(log_children))
                .into_any_element(),
        );

        div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(PANEL))
            .child(history)
            .child(detail_header)
            .child(
                div()
                    .id("experiment-detail-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .overflow_y_scroll()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(detail_children),
            )
            .into_any_element()
    }

    fn focus_experiment_field(
        &mut self,
        field: ExperimentField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let same_field = self.experiment_ui.active_field.as_ref() == Some(&field);
        let length = self
            .experiment_field_text(&field)
            .map(str::len)
            .unwrap_or(0);
        self.experiment_ui.active_field = Some(field);
        if !same_field {
            self.experiment_ui.cursor = length;
            self.experiment_ui.anchor = None;
            self.experiment_ui.marked_range = None;
            self.experiment_ui.last_layout = None;
            self.experiment_ui.last_bounds = None;
        }
        window.focus(&self.experiment_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.experiment_focus);
        window.notify_text_selection_changed(&self.experiment_focus);
        cx.notify();
    }

    fn experiment_field_text(&self, field: &ExperimentField) -> Option<&str> {
        match field {
            ExperimentField::PythonPath => Some(&self.experiment_ui.python_input),
            ExperimentField::Parameter(name) => self
                .experiment_ui
                .parameters
                .iter()
                .find(|draft| &draft.name == name)
                .map(|draft| draft.text.as_str()),
        }
    }

    fn experiment_selection_bytes_for(&self, text: &str) -> Option<Range<usize>> {
        let cursor = clamp_char_boundary(text, self.experiment_ui.cursor);
        let anchor = self
            .experiment_ui
            .anchor
            .map(|anchor| clamp_char_boundary(text, anchor))?;
        (anchor != cursor).then(|| anchor.min(cursor)..anchor.max(cursor))
    }

    fn text_experiment_fields(&self) -> Vec<ExperimentField> {
        let mut fields = vec![ExperimentField::PythonPath];
        fields.extend(
            self.experiment_ui
                .parameters
                .iter()
                .filter(|parameter| {
                    matches!(
                        parameter.spec,
                        ParameterSpec::Integer(_)
                            | ParameterSpec::Number(_)
                            | ParameterSpec::String(_)
                    )
                })
                .map(|parameter| ExperimentField::Parameter(parameter.name.clone())),
        );
        fields
    }

    fn cycle_experiment_field(
        &mut self,
        direction: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fields = self.text_experiment_fields();
        if fields.is_empty() {
            return;
        }
        let current = self
            .experiment_ui
            .active_field
            .as_ref()
            .and_then(|active| fields.iter().position(|field| field == active))
            .unwrap_or(0) as isize;
        let next = (current + direction).rem_euclid(fields.len() as isize) as usize;
        self.focus_experiment_field(fields[next].clone(), window, cx);
    }

    pub(super) fn experiment_text_for_range(
        &self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
    ) -> Option<String> {
        let field = self.experiment_ui.active_field.as_ref()?;
        let text = self.experiment_field_text(field)?;
        let start = offset_from_utf16(text, range_utf16.start).min(text.len());
        let end = offset_from_utf16(text, range_utf16.end)
            .max(start)
            .min(text.len());
        let start = clamp_char_boundary(text, start);
        let end = clamp_char_boundary(text, end).max(start);
        actual_range.replace(offset_to_utf16(text, start)..offset_to_utf16(text, end));
        text.get(start..end).map(str::to_string)
    }

    pub(super) fn experiment_selection_for_input(&self) -> Option<UTF16Selection> {
        let field = self.experiment_ui.active_field.as_ref()?;
        let text = self.experiment_field_text(field)?;
        let cursor = clamp_char_boundary(text, self.experiment_ui.cursor);
        let anchor = self
            .experiment_ui
            .anchor
            .map(|anchor| clamp_char_boundary(text, anchor))
            .unwrap_or(cursor);
        let (start, end, reversed) = if anchor <= cursor {
            (anchor, cursor, false)
        } else {
            (cursor, anchor, true)
        };
        Some(UTF16Selection {
            range: offset_to_utf16(text, start)..offset_to_utf16(text, end),
            reversed,
        })
    }

    pub(super) fn experiment_marked_text_range(&self) -> Option<Range<usize>> {
        let field = self.experiment_ui.active_field.as_ref()?;
        let text = self.experiment_field_text(field)?;
        self.experiment_ui.marked_range.as_ref().map(|range| {
            let start = clamp_char_boundary(text, range.start);
            let end = clamp_char_boundary(text, range.end).max(start);
            offset_to_utf16(text, start)..offset_to_utf16(text, end)
        })
    }

    pub(super) fn experiment_unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.experiment_ui.marked_range.take().is_some() {
            window.notify_text_input_changed(&self.experiment_focus);
            cx.notify();
        }
    }

    fn replace_experiment_range(
        &mut self,
        start: usize,
        end: usize,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.experiment_ui.active_field.clone() else {
            return;
        };
        let current = self
            .experiment_field_text(&field)
            .unwrap_or_default()
            .to_string();
        let start = clamp_char_boundary(&current, start.min(current.len()));
        let end = clamp_char_boundary(&current, end.min(current.len())).max(start);
        let replacement = sanitize_single_line(replacement);
        match &field {
            ExperimentField::PythonPath => {
                let mut text = self.experiment_ui.python_input.clone();
                text.replace_range(start..end, &replacement);
                self.experiment_ui.python_input = text;
                self.mark_experiment_python_draft();
                self.experiment_ui.environment_loading = false;
                self.experiment_ui.environment_error = None;
                self.experiment_ui.environment_request =
                    self.experiment_ui.environment_request.wrapping_add(1);
            }
            ExperimentField::Parameter(name) => {
                if let Some(draft) = self
                    .experiment_ui
                    .parameters
                    .iter_mut()
                    .find(|draft| &draft.name == name)
                {
                    draft.text.replace_range(start..end, &replacement);
                    draft.error = None;
                }
                self.experiment_ui.validation_error = None;
                self.experiment_ui.start_error = None;
            }
        }
        self.experiment_ui.cursor = start + replacement.len();
        self.experiment_ui.anchor = None;
        self.experiment_ui.marked_range = None;
        window.notify_text_input_changed(&self.experiment_focus);
        window.notify_text_selection_changed(&self.experiment_focus);
        cx.notify();
    }

    pub(super) fn experiment_replace_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.experiment_ui.active_field.clone() else {
            return;
        };
        let Some(text) = self.experiment_field_text(&field).map(str::to_string) else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_char_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_char_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.experiment_ui.marked_range.take() {
            (
                clamp_char_boundary(&text, marked.start),
                clamp_char_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.experiment_selection_bytes_for(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_char_boundary(&text, self.experiment_ui.cursor);
            (cursor, cursor)
        };
        self.replace_experiment_range(start, end.max(start), new_text, window, cx);
    }

    pub(super) fn experiment_replace_and_mark_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.experiment_ui.active_field.clone() else {
            return;
        };
        let Some(text) = self.experiment_field_text(&field).map(str::to_string) else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_char_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_char_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.experiment_ui.marked_range.take() {
            (
                clamp_char_boundary(&text, marked.start),
                clamp_char_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.experiment_selection_bytes_for(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_char_boundary(&text, self.experiment_ui.cursor);
            (cursor, cursor)
        };
        let sanitized = sanitize_single_line(new_text);
        self.replace_experiment_range(start, end.max(start), &sanitized, window, cx);
        if !sanitized.is_empty() {
            let insertion_start = start;
            self.experiment_ui.marked_range =
                Some(insertion_start..insertion_start + sanitized.len());
            if let Some(selected) = new_selected_range_utf16 {
                let relative_start = offset_from_utf16(&sanitized, selected.start);
                let relative_end = offset_from_utf16(&sanitized, selected.end).max(relative_start);
                self.experiment_ui.anchor = Some(insertion_start + relative_start);
                self.experiment_ui.cursor = insertion_start + relative_end;
            }
            window.notify_text_input_changed(&self.experiment_focus);
            window.notify_text_selection_changed(&self.experiment_focus);
            cx.notify();
        }
    }

    pub(super) fn experiment_bounds_for_range(
        &self,
        range_utf16: Range<usize>,
        bounds: Bounds<gpui::Pixels>,
    ) -> Option<Bounds<gpui::Pixels>> {
        let field = self.experiment_ui.active_field.as_ref()?;
        let text = self.experiment_field_text(field)?;
        let line = self.experiment_ui.last_layout.as_ref()?;
        let display = single_line_display(text);
        if line.text.as_ref() != display.as_str() {
            return None;
        }
        let start = clamp_char_boundary(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_char_boundary(text, offset_from_utf16(text, range_utf16.end));
        Some(Bounds::from_corners(
            point(bounds.left() + line.x_for_index(start), bounds.top()),
            point(bounds.left() + line.x_for_index(end), bounds.bottom()),
        ))
    }

    pub(super) fn experiment_character_index_for_point(
        &self,
        point: gpui::Point<gpui::Pixels>,
    ) -> Option<usize> {
        let field = self.experiment_ui.active_field.as_ref()?;
        let text = self.experiment_field_text(field)?;
        let line = self.experiment_ui.last_layout.as_ref()?;
        let bounds = self.experiment_ui.last_bounds?;
        let point = bounds.localize(&point)?;
        let display = single_line_display(text);
        if line.text.as_ref() != display.as_str() {
            return None;
        }
        let utf8_index = clamp_char_boundary(text, line.closest_index_for_x(point.x));
        Some(offset_to_utf16(text, utf8_index))
    }

    pub(super) fn experiment_text_length_utf16(&self) -> usize {
        self.experiment_ui
            .active_field
            .as_ref()
            .and_then(|field| self.experiment_field_text(field))
            .map_or(0, |text| text.encode_utf16().count())
    }

    pub(super) fn experiment_set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.experiment_ui.active_field.clone() else {
            return;
        };
        let Some(text) = self.experiment_field_text(&field).map(str::to_string) else {
            return;
        };
        let start = clamp_char_boundary(&text, offset_from_utf16(&text, range_utf16.start));
        let end = clamp_char_boundary(&text, offset_from_utf16(&text, range_utf16.end));
        self.experiment_ui.cursor = end;
        self.experiment_ui.anchor = (start != end).then_some(start);
        window.notify_text_selection_changed(&self.experiment_focus);
        cx.notify();
    }

    pub(super) fn experiment_accepts_text_input(&self) -> bool {
        self.experiment_ui.active_field.is_some()
    }

    fn move_experiment_cursor(
        &mut self,
        target: usize,
        extend_selection: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.experiment_ui.active_field.clone() else {
            return;
        };
        let Some(text) = self.experiment_field_text(&field).map(str::to_string) else {
            return;
        };
        let new_cursor = clamp_char_boundary(&text, target);
        if extend_selection {
            if self.experiment_ui.anchor.is_none() {
                self.experiment_ui.anchor =
                    Some(clamp_char_boundary(&text, self.experiment_ui.cursor));
            }
        } else {
            self.experiment_ui.anchor = None;
        }
        self.experiment_ui.cursor = new_cursor;
        self.experiment_ui.marked_range = None;
        window.notify_text_selection_changed(&self.experiment_focus);
        cx.notify();
    }

    pub(super) fn on_experiment_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.experiment_ui.active_field.is_none() || self.experiment_ui.marked_range.is_some() {
            return;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        let secondary = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if secondary && key == "a" {
            let Some(text) = self
                .experiment_ui
                .active_field
                .as_ref()
                .and_then(|field| self.experiment_field_text(field))
                .map(str::to_string)
            else {
                return;
            };
            self.experiment_ui.anchor = Some(0);
            self.experiment_ui.cursor = text.len();
            self.experiment_ui.marked_range = None;
            window.notify_text_selection_changed(&self.experiment_focus);
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if secondary && matches!(key.as_str(), "c" | "x" | "v") {
            let Some(text) = self
                .experiment_ui
                .active_field
                .as_ref()
                .and_then(|field| self.experiment_field_text(field))
                .map(str::to_string)
            else {
                return;
            };
            let selection = self.experiment_selection_bytes_for(&text);
            match key.as_str() {
                "c" => {
                    if let Some(range) = selection {
                        if let Some(selected) = text.get(range) {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                selected.to_string(),
                            ));
                        }
                    }
                }
                "x" => {
                    if let Some(range) = selection {
                        self.replace_experiment_range(range.start, range.end, "", window, cx);
                    }
                }
                "v" => {
                    if let Some(pasted) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        let (start, end) = selection.map_or_else(
                            || {
                                let cursor = clamp_char_boundary(&text, self.experiment_ui.cursor);
                                (cursor, cursor)
                            },
                            |range| (range.start, range.end),
                        );
                        self.replace_experiment_range(start, end, &pasted, window, cx);
                    }
                }
                _ => {}
            }
            cx.stop_propagation();
            return;
        }
        let Some(text) = self
            .experiment_ui
            .active_field
            .as_ref()
            .and_then(|field| self.experiment_field_text(field))
            .map(str::to_string)
        else {
            return;
        };
        let cursor = clamp_char_boundary(&text, self.experiment_ui.cursor);
        let selection = self.experiment_selection_bytes_for(&text);
        let extend = modifiers.shift;
        match key.as_str() {
            "escape" | "enter" => {
                self.experiment_ui.clear_input_focus();
                window.focus(&self.root_focus, cx);
                cx.notify();
            }
            "tab" => self.cycle_experiment_field(if modifiers.shift { -1 } else { 1 }, window, cx),
            "up" => self.cycle_experiment_field(-1, window, cx),
            "down" => self.cycle_experiment_field(1, window, cx),
            "left" => {
                let target = selection.map_or_else(
                    || previous_char_boundary(&text, cursor),
                    |range| range.start,
                );
                self.move_experiment_cursor(target, extend, window, cx);
            }
            "right" => {
                let target =
                    selection.map_or_else(|| next_char_boundary(&text, cursor), |range| range.end);
                self.move_experiment_cursor(target, extend, window, cx);
            }
            "home" => self.move_experiment_cursor(0, extend, window, cx),
            "end" => self.move_experiment_cursor(text.len(), extend, window, cx),
            "backspace" => {
                if let Some(range) = selection {
                    self.replace_experiment_range(range.start, range.end, "", window, cx);
                } else if cursor > 0 {
                    let previous = previous_char_boundary(&text, cursor);
                    self.replace_experiment_range(previous, cursor, "", window, cx);
                }
            }
            "delete" => {
                if let Some(range) = selection {
                    self.replace_experiment_range(range.start, range.end, "", window, cx);
                } else if cursor < text.len() {
                    let next = next_char_boundary(&text, cursor);
                    self.replace_experiment_range(cursor, next, "", window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

#[derive(Clone, Copy)]
enum ExperimentButtonKind {
    Primary,
    Secondary,
    Danger,
}

fn experiment_button(
    label: impl Into<SharedString>,
    selector: impl Into<String>,
    kind: ExperimentButtonKind,
    enabled: bool,
    action: impl Fn(&mut HeronApp, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let label = label.into();
    let selector = selector.into();
    let id_selector = selector.clone();
    let debug_selector = selector;
    let (border, background, color) = match kind {
        ExperimentButtonKind::Primary => (
            if enabled { ACCENT } else { 0xCBD5E1 },
            if enabled { ACCENT } else { 0xCBD5E1 },
            PANEL,
        ),
        ExperimentButtonKind::Secondary => (BORDER, PANEL, if enabled { 0x374151 } else { FAINT }),
        ExperimentButtonKind::Danger => (
            if enabled { 0xF0D0D0 } else { BORDER },
            if enabled { 0xFFF7F7 } else { SIDEBAR },
            if enabled { ERROR } else { FAINT },
        ),
    };
    div()
        .id(id_selector)
        .debug_selector(move || debug_selector.clone())
        .px_2()
        .py(px(4.))
        .rounded_md()
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(background))
        .cursor_pointer()
        .hover(|style| style.opacity(0.88))
        .text_size(px(11.))
        .font_weight(if matches!(kind, ExperimentButtonKind::Primary) {
            gpui::FontWeight::SEMIBOLD
        } else {
            gpui::FontWeight::NORMAL
        })
        .text_color(rgb(color))
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            action(this, cx);
        }))
        .child(label)
        .into_any_element()
}

fn experiment_section(content: impl IntoElement) -> AnyElement {
    div()
        .w_full()
        .p_2()
        .rounded_md()
        .border_1()
        .border_color(rgb(BORDER))
        .bg(rgb(PANEL))
        .child(content)
        .into_any_element()
}

fn detail_section(title: impl Into<SharedString>) -> gpui::Div {
    div().w_full().flex().flex_col().gap_1().child(
        div()
            .text_size(px(10.5))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(rgb(MUTED))
            .child(title.into()),
    )
}

fn log_section(
    label: &'static str,
    selector: &'static str,
    text: &str,
    error: Option<&str>,
) -> AnyElement {
    let content = if let Some(error) = error {
        let stream_label = if selector.contains("stdout") {
            "stdout"
        } else {
            "stderr"
        };
        let error_selector = format!("{selector}-error");
        div()
            .debug_selector(move || error_selector.clone())
            .text_size(px(10.5))
            .text_color(rgb(ERROR))
            .whitespace_normal()
            .child(format!("{stream_label} 读取失败：{error}"))
            .into_any_element()
    } else {
        let tail = if text.trim().is_empty() {
            "（无输出）".to_string()
        } else {
            tail_chars(text, LOG_TAIL_CHARS)
        };
        div()
            .id(format!("{selector}-scroll"))
            .w_full()
            .max_h(px(120.))
            .overflow_y_scroll()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(rgb(BORDER))
            .bg(rgb(0xFAFBFD))
            .font_family(code_font())
            .text_size(px(10.))
            .text_color(rgb(if text.trim().is_empty() { FAINT } else { TEXT }))
            .whitespace_normal()
            .child(tail)
            .into_any_element()
    };
    detail_section(label)
        .debug_selector(move || selector.to_string())
        .child(content)
        .into_any_element()
}

fn runner_kind_label(kind: &str) -> &str {
    match kind {
        "python" => "Python",
        "executable" => "可执行程序",
        other => other,
    }
}

fn short_run_id(id: &str) -> String {
    let tail: String = id
        .chars()
        .rev()
        .take(8)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if id.chars().count() > 8 {
        format!("…{tail}")
    } else {
        id.to_string()
    }
}

fn compact_json(value: &Value, limit: usize) -> String {
    let text = serde_json::to_string(value).unwrap_or_else(|_| value.to_string());
    if text.chars().count() <= limit {
        text
    } else {
        let mut truncated = text.chars().take(limit).collect::<String>();
        truncated.push('…');
        truncated
    }
}

fn single_line_display(text: &str) -> String {
    sanitize_single_line(text)
}

fn experiment_field_placeholder(field: &ExperimentField) -> String {
    match field {
        ExperimentField::PythonPath => "留空自动探测，或输入绝对路径".to_string(),
        ExperimentField::Parameter(_) => "输入值".to_string(),
    }
}

struct ExperimentInputElement {
    app: Entity<HeronApp>,
    field: ExperimentField,
}

struct ExperimentInputPrepaint {
    line: ShapedLine,
    selection: Option<PaintQuad>,
    cursor: PaintQuad,
    scroll_x: gpui::Pixels,
}

impl Element for ExperimentInputElement {
    type RequestLayoutState = ();
    type PrepaintState = ExperimentInputPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().max(px(22.)).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Self::PrepaintState {
        let app = self.app.read(cx);
        let style = window.text_style();
        let text = app
            .experiment_field_text(&self.field)
            .unwrap_or_default()
            .to_string();
        let placeholder = experiment_field_placeholder(&self.field);
        let display_text: SharedString = if text.is_empty() {
            placeholder.into()
        } else {
            single_line_display(&text).into()
        };
        let display_color = if text.is_empty() {
            rgb(FAINT).into()
        } else {
            style.color
        };
        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: display_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let font_pixels = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_pixels, &[run], None);
        let cursor_index = if text.is_empty() {
            0
        } else {
            clamp_char_boundary(&text, app.experiment_ui.cursor)
        };
        let cursor_x = line.x_for_index(cursor_index);
        let max_visible_x = (bounds.size.width - px(12.)).max(px(0.));
        let scroll_x = if cursor_x > max_visible_x {
            cursor_x - max_visible_x
        } else {
            px(0.)
        };
        let visible_cursor_x = (cursor_x - scroll_x).max(px(0.));
        let cursor = fill(
            Bounds::new(
                point(bounds.left() + visible_cursor_x, bounds.top() + px(2.)),
                size(px(1.5), bounds.size.height - px(4.)),
            ),
            rgb(ACCENT),
        );
        let selection = if text.is_empty() {
            None
        } else {
            app.experiment_selection_bytes_for(&text)
                .filter(|range| range.end > range.start)
                .and_then(|range| {
                    let start_x = (line.x_for_index(range.start) - scroll_x).max(px(0.));
                    let end_x = (line.x_for_index(range.end) - scroll_x).max(start_x);
                    (end_x > start_x).then(|| {
                        fill(
                            Bounds::from_corners(
                                point(bounds.left() + start_x, bounds.top() + px(2.)),
                                point(bounds.left() + end_x, bounds.bottom() - px(2.)),
                            ),
                            gpui::rgba(0x2563EB33),
                        )
                    })
                })
        };
        ExperimentInputPrepaint {
            line,
            selection,
            cursor,
            scroll_x,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let focus_handle = self.app.read(cx).experiment_focus.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.app.clone()),
            cx,
        );
        if let Some(selection) = &prepaint.selection {
            window.paint_quad(selection.clone());
        }
        prepaint
            .line
            .paint(
                point(bounds.left() - prepaint.scroll_x, bounds.top()),
                bounds.size.height,
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            )
            .ok();
        let focused = focus_handle.is_focused(window);
        if focused {
            window.paint_quad(prepaint.cursor.clone());
        }
        let line = prepaint.line.clone();
        self.app.update(cx, |app, _| {
            app.experiment_ui.last_layout = Some(line);
            app.experiment_ui.last_bounds = Some(bounds);
            if !focused && app.experiment_ui.marked_range.is_some() {
                app.experiment_ui.marked_range = None;
            }
        });
    }
}
