//! Data-defined coding-agent runtimes.
//!
//! The adapter shape follows OpenDesign's `RuntimeAgentDef` contract
//! (Apache-2.0, docs/agent-adapters.md): one plain data object per CLI and a
//! generic engine that detects, launches, streams, and models it. Heron keeps
//! its Rust transports, but no runtime-specific branch is needed to select a
//! parser or model source.

use std::path::PathBuf;

use crate::session::{Runtime, SessionRequest};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamFormat {
    Acp,
    Codex,
    Claude,
    PiRpc,
    CodexAppServer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelSource {
    Acp,
    CodexCatalog,
    PiList,
    None,
}

/// How the runtime can report a capability.
///
/// `DiscoveryFailed` is a runtime observation, not a static declaration: the
/// catalog command uses it when discovery was attempted and failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityState {
    Static,
    Discovered,
    SessionEvents,
    RuntimeManaged,
    NotIntegrated,
    Unsupported,
    DiscoveryFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningSource {
    ModelCatalog,
    AcpSession,
    Static,
    None,
}

impl CapabilityState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Discovered => "discovered",
            Self::SessionEvents => "session_events",
            Self::RuntimeManaged => "runtime_managed",
            Self::NotIntegrated => "not_integrated",
            Self::Unsupported => "unsupported",
            Self::DiscoveryFailed => "discovery_failed",
        }
    }
}

impl ReasoningSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ModelCatalog => "model_catalog",
            Self::AcpSession => "acp_session",
            Self::Static => "static",
            Self::None => "none",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CapabilitySupport {
    pub state: CapabilityState,
    pub detail: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ModelCapability {
    pub source: ModelSource,
    /// True when the runtime can enumerate its catalog without a prompt.
    pub auto_discover: bool,
    pub state: CapabilityState,
    pub detail: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ReasoningCapability {
    pub source: ReasoningSource,
    pub state: CapabilityState,
    /// True when the selectable values change with the selected model.
    pub model_dependent: bool,
    /// Transport key used by the adapter (Codex config key, ACP option id is
    /// discovered at session time and left empty here).
    pub option_id: Option<&'static str>,
    /// Declared values for static capabilities; discovered runtimes fill these
    /// from their catalog.
    pub values: &'static [&'static str],
    pub default: Option<&'static str>,
    pub detail: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RuntimeCapabilities {
    pub model: ModelCapability,
    pub reasoning: ReasoningCapability,
    pub tools: CapabilitySupport,
    pub plugins: CapabilitySupport,
    pub mcp: CapabilitySupport,
}

const fn support(state: CapabilityState, detail: &'static str) -> CapabilitySupport {
    CapabilitySupport { state, detail }
}

const fn model_capability(
    source: ModelSource,
    auto_discover: bool,
    state: CapabilityState,
    detail: &'static str,
) -> ModelCapability {
    ModelCapability {
        source,
        auto_discover,
        state,
        detail,
    }
}

const fn reasoning_capability(
    source: ReasoningSource,
    state: CapabilityState,
    model_dependent: bool,
    option_id: Option<&'static str>,
    values: &'static [&'static str],
    default: Option<&'static str>,
    detail: &'static str,
) -> ReasoningCapability {
    ReasoningCapability {
        source,
        state,
        model_dependent,
        option_id,
        values,
        default,
        detail,
    }
}

const SESSION_TOOLS: CapabilitySupport = support(
    CapabilityState::SessionEvents,
    "仅可从会话事件观察工具相关事件；类型识别有限，绝不是完整工具清单。",
);
const ACP_PLUGINS: CapabilitySupport = support(
    CapabilityState::NotIntegrated,
    "Heron 未接入 ACP 插件或扩展的完整清单；是否支持由运行时决定。",
);
const ACP_MCP: CapabilitySupport = support(
    CapabilityState::NotIntegrated,
    "Heron 未接入 ACP Agent 的 MCP 服务清单；是否支持由运行时决定。",
);
const NATIVE_PLUGINS: CapabilitySupport = support(
    CapabilityState::RuntimeManaged,
    "如运行时支持插件，由其自行管理；Heron 未接入清单或控制接口。",
);
const NATIVE_MCP: CapabilitySupport = support(
    CapabilityState::RuntimeManaged,
    "如运行时支持 MCP 服务，由其自行管理；Heron 未读取服务清单。",
);
const PI_MCP: CapabilitySupport = support(
    CapabilityState::NotIntegrated,
    "Heron 未接入 Pi 的 MCP 服务清单；不能据此判断运行时是否支持。",
);

const ACP_MODEL: ModelCapability = model_capability(
    ModelSource::Acp,
    true,
    CapabilityState::Discovered,
    "打开 ACP 会话时从 SessionConfigOption 读取模型列表。",
);
const CODEX_MODEL: ModelCapability = model_capability(
    ModelSource::CodexCatalog,
    true,
    CapabilityState::Discovered,
    "运行 `codex debug models` 读取模型目录与思考强度。",
);
const PI_MODEL: ModelCapability = model_capability(
    ModelSource::PiList,
    true,
    CapabilityState::Discovered,
    "运行 `pi --list-models` 读取模型列表。",
);
const NO_MODEL: ModelCapability = model_capability(
    ModelSource::None,
    false,
    CapabilityState::Unsupported,
    "该 CLI 不提供机器可读的模型目录；只能在高级设置里手动填写模型 ID。",
);

const ACP_REASONING: ReasoningCapability = reasoning_capability(
    ReasoningSource::AcpSession,
    CapabilityState::Discovered,
    true,
    None,
    &[],
    None,
    "从 ACP 会话的 thought_level 等配置项读取；切换模型后重新读取，避免发送过期值。",
);
const CODEX_REASONING: ReasoningCapability = reasoning_capability(
    ReasoningSource::ModelCatalog,
    CapabilityState::Discovered,
    true,
    Some("model_reasoning_effort"),
    &[],
    None,
    "按所选模型的 supported_reasoning_levels 提供取值；以 Codex 配置项传给 CLI。",
);
const CLAUDE_REASONING: ReasoningCapability = reasoning_capability(
    ReasoningSource::None,
    CapabilityState::Unsupported,
    false,
    None,
    &[],
    None,
    "Claude CLI 未提供可切换的思考强度参数。",
);
const PI_REASONING: ReasoningCapability = reasoning_capability(
    ReasoningSource::Static,
    CapabilityState::Static,
    false,
    Some("--thinking"),
    &["off", "minimal", "low", "medium", "high", "xhigh", "max"],
    None,
    "Pi CLI 的 --thinking 提供固定取值；切换模型不会改变可选值。",
);

const ACP_CAPABILITIES: RuntimeCapabilities = RuntimeCapabilities {
    model: ACP_MODEL,
    reasoning: ACP_REASONING,
    tools: SESSION_TOOLS,
    plugins: ACP_PLUGINS,
    mcp: ACP_MCP,
};
const CODEX_CAPABILITIES: RuntimeCapabilities = RuntimeCapabilities {
    model: CODEX_MODEL,
    reasoning: CODEX_REASONING,
    tools: SESSION_TOOLS,
    plugins: NATIVE_PLUGINS,
    mcp: NATIVE_MCP,
};
const CLAUDE_CAPABILITIES: RuntimeCapabilities = RuntimeCapabilities {
    model: NO_MODEL,
    reasoning: CLAUDE_REASONING,
    tools: SESSION_TOOLS,
    plugins: NATIVE_PLUGINS,
    mcp: NATIVE_MCP,
};
const PI_CAPABILITIES: RuntimeCapabilities = RuntimeCapabilities {
    model: PI_MODEL,
    reasoning: PI_REASONING,
    tools: SESSION_TOOLS,
    plugins: NATIVE_PLUGINS,
    mcp: PI_MCP,
};

#[derive(Debug, Clone)]
pub struct LaunchPlan {
    pub program: PathBuf,
    pub args: Vec<String>,
}

pub struct RuntimeDef {
    pub id: &'static str,
    pub name: &'static str,
    pub command: &'static str,
    pub stream: StreamFormat,
    pub models: ModelSource,
    /// Data-driven description of what the runtime can report or control.
    pub capabilities: RuntimeCapabilities,
    /// Arguments every launch needs before the operator's own arguments.
    /// Applied to ACP runtimes; user arguments never repeat them.
    pub flags: &'static [&'static str],
    pub build: fn(&SessionRequest) -> Result<LaunchPlan, String>,
}

impl std::fmt::Debug for RuntimeDef {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RuntimeDef")
            .field("id", &self.id)
            .field("stream", &self.stream)
            .field("models", &self.models)
            .finish()
    }
}

/// ACP runtimes launch the program with the operator's arguments as written.
fn plain_plan(request: &SessionRequest) -> Result<LaunchPlan, String> {
    Ok(LaunchPlan {
        program: request.program.clone(),
        args: request.args.clone(),
    })
}

pub static RUNTIME_DEFS: &[RuntimeDef] = &[
    RuntimeDef {
        id: "acp",
        name: "Custom ACP",
        command: "",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        capabilities: ACP_CAPABILITIES,
        flags: &[],
        build: plain_plan,
    },
    RuntimeDef {
        id: "codex",
        name: "Codex",
        command: "codex",
        stream: StreamFormat::Codex,
        models: ModelSource::CodexCatalog,
        capabilities: CODEX_CAPABILITIES,
        flags: &[],
        build: crate::native::codex_plan,
    },
    RuntimeDef {
        id: "codex-app-server",
        name: "Codex app-server",
        command: "codex",
        stream: StreamFormat::CodexAppServer,
        models: ModelSource::CodexCatalog,
        capabilities: CODEX_CAPABILITIES,
        flags: &[],
        build: crate::codex_app::app_server_plan,
    },
    RuntimeDef {
        id: "claude",
        name: "Claude Code",
        command: "claude",
        stream: StreamFormat::Claude,
        models: ModelSource::None,
        capabilities: CLAUDE_CAPABILITIES,
        flags: &[],
        build: crate::native::claude_plan,
    },
    RuntimeDef {
        id: "opencode",
        name: "OpenCode",
        command: "opencode",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        capabilities: ACP_CAPABILITIES,
        flags: &["acp"],
        build: plain_plan,
    },
    RuntimeDef {
        id: "kimi",
        name: "Kimi Code",
        command: "kimi",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        capabilities: ACP_CAPABILITIES,
        flags: &["acp"],
        build: plain_plan,
    },
    RuntimeDef {
        id: "gemini",
        name: "Gemini CLI",
        command: "gemini",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        capabilities: ACP_CAPABILITIES,
        flags: &["--acp"],
        build: plain_plan,
    },
    RuntimeDef {
        id: "qwen",
        name: "Qwen Code",
        command: "qwen",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        capabilities: ACP_CAPABILITIES,
        flags: &["--acp"],
        build: plain_plan,
    },
    RuntimeDef {
        id: "copilot",
        name: "GitHub Copilot CLI",
        command: "copilot",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        capabilities: ACP_CAPABILITIES,
        flags: &["--acp"],
        build: plain_plan,
    },
    RuntimeDef {
        id: "goose",
        name: "Goose",
        command: "goose",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        capabilities: ACP_CAPABILITIES,
        flags: &["acp"],
        build: plain_plan,
    },
    RuntimeDef {
        id: "droid",
        name: "Factory Droid",
        command: "droid",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        capabilities: ACP_CAPABILITIES,
        flags: &["exec", "--output-format", "acp"],
        build: plain_plan,
    },
    RuntimeDef {
        id: "cline",
        name: "Cline",
        command: "cline",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        capabilities: ACP_CAPABILITIES,
        flags: &["--acp"],
        build: plain_plan,
    },
    RuntimeDef {
        id: "cursor",
        name: "Cursor CLI",
        command: "cursor-agent",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        capabilities: ACP_CAPABILITIES,
        flags: &["acp"],
        build: plain_plan,
    },
    RuntimeDef {
        id: "pi",
        name: "Pi",
        command: "pi",
        stream: StreamFormat::PiRpc,
        models: ModelSource::PiList,
        capabilities: PI_CAPABILITIES,
        flags: &[],
        build: crate::pi_rpc::plan,
    },
];

pub fn runtime_def(id: &str) -> Option<&'static RuntimeDef> {
    RUNTIME_DEFS.iter().find(|definition| definition.id == id)
}

/// The final launch plan: the runtime's builder plus the flags its ACP mode
/// needs. A flag the operator already passed is not repeated.
pub fn launch_plan(
    definition: &RuntimeDef,
    request: &SessionRequest,
) -> Result<LaunchPlan, String> {
    let plan = (definition.build)(request)?;
    if definition.stream != StreamFormat::Acp {
        return Ok(plan);
    }
    let mut args: Vec<String> = definition
        .flags
        .iter()
        .filter(|flag| !plan.args.iter().any(|arg| arg == *flag))
        .map(|flag| (*flag).to_string())
        .collect();
    args.extend(plan.args);
    Ok(LaunchPlan {
        program: plan.program,
        args,
    })
}

impl Runtime {
    pub fn def(self) -> &'static RuntimeDef {
        runtime_def(self.as_str()).expect("every Runtime id has a definition")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn request(runtime: Runtime, args: &[&str]) -> SessionRequest {
        SessionRequest {
            runtime,
            program: PathBuf::from("agent"),
            args: args.iter().map(|arg| arg.to_string()).collect(),
            cwd: PathBuf::from("/project"),
            prompt: "hello".to_string(),
            timeout_secs: 30,
            model: None,
            reasoning: None,
            config: Vec::new(),
            permission: crate::PermissionPolicy::Ask,
        }
    }

    #[test]
    fn registry_ids_are_unique_and_cover_every_runtime() {
        let mut ids = HashSet::new();
        for definition in RUNTIME_DEFS {
            assert!(
                ids.insert(definition.id),
                "duplicate runtime id: {}",
                definition.id
            );
        }
        for runtime in [
            Runtime::Acp,
            Runtime::Codex,
            Runtime::CodexAppServer,
            Runtime::Claude,
            Runtime::OpenCode,
            Runtime::Kimi,
            Runtime::Gemini,
            Runtime::Qwen,
            Runtime::Copilot,
            Runtime::Goose,
            Runtime::Droid,
            Runtime::Cline,
            Runtime::Cursor,
            Runtime::Pi,
        ] {
            assert!(
                runtime_def(runtime.as_str()).is_some(),
                "missing {}",
                runtime.as_str()
            );
        }
    }

    #[test]
    fn definitions_select_the_expected_stream_and_model_source() {
        let opencode = runtime_def("opencode").unwrap();
        assert_eq!(opencode.stream, StreamFormat::Acp);
        assert_eq!(opencode.models, ModelSource::Acp);
        assert_eq!(
            launch_plan(opencode, &request(Runtime::OpenCode, &[]))
                .unwrap()
                .args,
            vec!["acp"]
        );

        let codex = runtime_def("codex").unwrap();
        assert_eq!(codex.stream, StreamFormat::Codex);
        assert_eq!(codex.models, ModelSource::CodexCatalog);
        assert_eq!(runtime_def("pi").unwrap().models, ModelSource::PiList);
        assert_eq!(runtime_def("claude").unwrap().models, ModelSource::None);
        assert_eq!(
            runtime_def("codex-app-server").unwrap().stream,
            StreamFormat::CodexAppServer
        );
    }

    #[test]
    fn tool_plugin_and_mcp_states_cover_every_runtime() {
        let expected = [
            ("acp", "session_events", "not_integrated", "not_integrated"),
            (
                "codex",
                "session_events",
                "runtime_managed",
                "runtime_managed",
            ),
            (
                "codex-app-server",
                "session_events",
                "runtime_managed",
                "runtime_managed",
            ),
            (
                "claude",
                "session_events",
                "runtime_managed",
                "runtime_managed",
            ),
            (
                "opencode",
                "session_events",
                "not_integrated",
                "not_integrated",
            ),
            ("kimi", "session_events", "not_integrated", "not_integrated"),
            (
                "gemini",
                "session_events",
                "not_integrated",
                "not_integrated",
            ),
            ("qwen", "session_events", "not_integrated", "not_integrated"),
            (
                "copilot",
                "session_events",
                "not_integrated",
                "not_integrated",
            ),
            (
                "goose",
                "session_events",
                "not_integrated",
                "not_integrated",
            ),
            (
                "droid",
                "session_events",
                "not_integrated",
                "not_integrated",
            ),
            (
                "cline",
                "session_events",
                "not_integrated",
                "not_integrated",
            ),
            (
                "cursor",
                "session_events",
                "not_integrated",
                "not_integrated",
            ),
            ("pi", "session_events", "runtime_managed", "not_integrated"),
        ];
        let expected_ids: std::collections::HashSet<_> = expected.iter().map(|row| row.0).collect();
        let registered_ids: std::collections::HashSet<_> =
            RUNTIME_DEFS.iter().map(|def| def.id).collect();
        assert_eq!(expected_ids.len(), expected.len(), "duplicate test runtime");
        assert_eq!(expected_ids, registered_ids);
        for (id, tools, plugins, mcp) in expected {
            let capabilities = &runtime_def(id).unwrap().capabilities;
            assert_eq!(capabilities.tools.state.as_str(), tools, "{id} tools");
            assert_eq!(capabilities.plugins.state.as_str(), plugins, "{id} plugins");
            assert_eq!(capabilities.mcp.state.as_str(), mcp, "{id} MCP");
            assert!(
                capabilities.tools.detail.contains("类型识别有限"),
                "{id} tool wording"
            );
        }
    }

    #[test]
    fn capabilities_describe_model_and_reasoning_support() {
        let acp = runtime_def("opencode").unwrap();
        assert_eq!(acp.capabilities.model.state, CapabilityState::Discovered);
        assert!(acp.capabilities.model.auto_discover);
        assert_eq!(
            acp.capabilities.reasoning.source,
            ReasoningSource::AcpSession
        );
        assert!(acp.capabilities.reasoning.model_dependent);
        assert!(acp.capabilities.reasoning.option_id.is_none());

        let codex = runtime_def("codex").unwrap();
        assert_eq!(
            codex.capabilities.reasoning.source,
            ReasoningSource::ModelCatalog
        );
        assert_eq!(
            codex.capabilities.reasoning.option_id,
            Some("model_reasoning_effort")
        );
        assert!(codex.capabilities.reasoning.model_dependent);

        let claude = runtime_def("claude").unwrap();
        assert_eq!(
            claude.capabilities.model.state,
            CapabilityState::Unsupported
        );
        assert!(!claude.capabilities.model.auto_discover);
        assert_eq!(
            claude.capabilities.reasoning.state,
            CapabilityState::Unsupported
        );
        assert!(!claude.capabilities.reasoning.model_dependent);

        let pi = runtime_def("pi").unwrap();
        assert_eq!(pi.capabilities.reasoning.source, ReasoningSource::Static);
        assert_eq!(pi.capabilities.reasoning.state, CapabilityState::Static);
        assert_eq!(pi.capabilities.reasoning.option_id, Some("--thinking"));
        assert!(pi.capabilities.reasoning.values.contains(&"high"));
        assert!(!pi.capabilities.reasoning.model_dependent);
        assert_eq!(
            runtime_def("codex").unwrap().capabilities.plugins.state,
            CapabilityState::RuntimeManaged
        );
        assert_eq!(
            runtime_def("acp").unwrap().capabilities.tools.state,
            CapabilityState::SessionEvents
        );
    }

    #[test]
    fn acp_flags_precede_operator_arguments_without_duplication() {
        let gemini = runtime_def("gemini").unwrap();
        assert_eq!(
            launch_plan(gemini, &request(Runtime::Gemini, &["--model", "fast"]))
                .unwrap()
                .args,
            vec!["--acp", "--model", "fast"]
        );
        assert_eq!(
            launch_plan(gemini, &request(Runtime::Gemini, &["--acp"]))
                .unwrap()
                .args,
            vec!["--acp"]
        );

        let droid = runtime_def("droid").unwrap();
        assert_eq!(
            launch_plan(droid, &request(Runtime::Droid, &[]))
                .unwrap()
                .args,
            vec!["exec", "--output-format", "acp"]
        );

        let cline = runtime_def("cline").unwrap();
        assert_eq!(
            launch_plan(cline, &request(Runtime::Cline, &[]))
                .unwrap()
                .args,
            vec!["--acp"]
        );
        let cursor = runtime_def("cursor").unwrap();
        assert_eq!(
            launch_plan(cursor, &request(Runtime::Cursor, &[]))
                .unwrap()
                .args,
            vec!["acp"]
        );

        // The generic adapter adds nothing: the operator supplies its ACP flag.
        assert_eq!(
            launch_plan(
                runtime_def("acp").unwrap(),
                &request(Runtime::Acp, &["--acp"])
            )
            .unwrap()
            .args,
            vec!["--acp"]
        );
    }
}
