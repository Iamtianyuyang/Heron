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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelSource {
    Acp,
    CodexCatalog,
    PiList,
    None,
}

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
        flags: &[],
        build: plain_plan,
    },
    RuntimeDef {
        id: "codex",
        name: "Codex",
        command: "codex",
        stream: StreamFormat::Codex,
        models: ModelSource::CodexCatalog,
        flags: &[],
        build: crate::native::codex_plan,
    },
    RuntimeDef {
        id: "codex-app-server",
        name: "Codex app-server",
        command: "codex",
        stream: StreamFormat::CodexAppServer,
        models: ModelSource::CodexCatalog,
        flags: &[],
        build: crate::codex_app::app_server_plan,
    },
    RuntimeDef {
        id: "claude",
        name: "Claude Code",
        command: "claude",
        stream: StreamFormat::Claude,
        models: ModelSource::None,
        flags: &[],
        build: crate::native::claude_plan,
    },
    RuntimeDef {
        id: "opencode",
        name: "OpenCode",
        command: "opencode",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        flags: &["acp"],
        build: plain_plan,
    },
    RuntimeDef {
        id: "kimi",
        name: "Kimi Code",
        command: "kimi",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        flags: &["acp"],
        build: plain_plan,
    },
    RuntimeDef {
        id: "gemini",
        name: "Gemini CLI",
        command: "gemini",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        flags: &["--acp"],
        build: plain_plan,
    },
    RuntimeDef {
        id: "qwen",
        name: "Qwen Code",
        command: "qwen",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        flags: &["--acp"],
        build: plain_plan,
    },
    RuntimeDef {
        id: "copilot",
        name: "GitHub Copilot CLI",
        command: "copilot",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        flags: &["--acp"],
        build: plain_plan,
    },
    RuntimeDef {
        id: "goose",
        name: "Goose",
        command: "goose",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        flags: &["acp"],
        build: plain_plan,
    },
    RuntimeDef {
        id: "droid",
        name: "Factory Droid",
        command: "droid",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        flags: &["exec", "--output-format", "acp"],
        build: plain_plan,
    },
    RuntimeDef {
        id: "cline",
        name: "Cline",
        command: "cline",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        flags: &["--acp"],
        build: plain_plan,
    },
    RuntimeDef {
        id: "cursor",
        name: "Cursor CLI",
        command: "cursor-agent",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        flags: &["acp"],
        build: plain_plan,
    },
    RuntimeDef {
        id: "pi",
        name: "Pi",
        command: "pi",
        stream: StreamFormat::PiRpc,
        models: ModelSource::PiList,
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
