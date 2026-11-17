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
    Pi,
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

fn acp_plan(request: &SessionRequest, ensure_acp: bool) -> Result<LaunchPlan, String> {
    let mut args = request.args.clone();
    if ensure_acp && !args.iter().any(|arg| arg.eq_ignore_ascii_case("acp")) {
        args.insert(0, "acp".to_string());
    }
    Ok(LaunchPlan {
        program: request.program.clone(),
        args,
    })
}

fn plain_acp_plan(request: &SessionRequest) -> Result<LaunchPlan, String> {
    acp_plan(request, false)
}

fn opencode_plan(request: &SessionRequest) -> Result<LaunchPlan, String> {
    acp_plan(request, true)
}

fn kimi_plan(request: &SessionRequest) -> Result<LaunchPlan, String> {
    acp_plan(request, true)
}

pub static RUNTIME_DEFS: &[RuntimeDef] = &[
    RuntimeDef {
        id: "acp",
        name: "Local adapter",
        command: "",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        build: plain_acp_plan,
    },
    RuntimeDef {
        id: "codex",
        name: "Codex",
        command: "codex",
        stream: StreamFormat::Codex,
        models: ModelSource::CodexCatalog,
        build: crate::native::codex_plan,
    },
    RuntimeDef {
        id: "codex-app-server",
        name: "Codex app-server",
        command: "codex",
        stream: StreamFormat::CodexAppServer,
        models: ModelSource::CodexCatalog,
        build: crate::codex_app::app_server_plan,
    },
    RuntimeDef {
        id: "claude",
        name: "Claude Code",
        command: "claude",
        stream: StreamFormat::Claude,
        models: ModelSource::None,
        build: crate::native::claude_plan,
    },
    RuntimeDef {
        id: "opencode",
        name: "OpenCode",
        command: "opencode",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        build: opencode_plan,
    },
    RuntimeDef {
        id: "kimi",
        name: "Kimi Code",
        command: "kimi",
        stream: StreamFormat::Acp,
        models: ModelSource::Acp,
        build: kimi_plan,
    },
    RuntimeDef {
        id: "pi",
        name: "Pi",
        command: "pi",
        stream: StreamFormat::Pi,
        models: ModelSource::PiList,
        build: crate::native::pi_plan,
    },
];

pub fn runtime_def(id: &str) -> Option<&'static RuntimeDef> {
    RUNTIME_DEFS.iter().find(|definition| definition.id == id)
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
        let request = SessionRequest {
            runtime: Runtime::OpenCode,
            program: PathBuf::from("opencode"),
            args: Vec::new(),
            cwd: PathBuf::from(r"C:\project"),
            prompt: "hello".to_string(),
            timeout_secs: 30,
            model: None,
            permission: crate::PermissionPolicy::Ask,
        };
        assert_eq!((opencode.build)(&request).unwrap().args, vec!["acp"]);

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
}
