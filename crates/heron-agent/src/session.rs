use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use crate::{AcpChange, AcpOutcome, AcpRequest, EventCallback, PermissionBroker};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runtime {
    Acp,
    Codex,
    CodexAppServer,
    Claude,
    OpenCode,
    Kimi,
    Pi,
}

impl Runtime {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "acp" => Some(Self::Acp),
            "codex" => Some(Self::Codex),
            "codex-app-server" => Some(Self::CodexAppServer),
            "claude" => Some(Self::Claude),
            "opencode" => Some(Self::OpenCode),
            "kimi" => Some(Self::Kimi),
            "pi" => Some(Self::Pi),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Acp => "acp",
            Self::Codex => "codex",
            Self::CodexAppServer => "codex-app-server",
            Self::Claude => "claude",
            Self::OpenCode => "opencode",
            Self::Kimi => "kimi",
            Self::Pi => "pi",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionPolicy {
    Ask,
    Auto,
    ReadOnly,
}

impl PermissionPolicy {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "ask" => Some(Self::Ask),
            "auto" => Some(Self::Auto),
            "readonly" => Some(Self::ReadOnly),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Auto => "auto",
            Self::ReadOnly => "readonly",
        }
    }

    pub fn sandbox(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::Ask | Self::Auto => "workspace-write",
        }
    }
}

#[derive(Debug, Clone)]
pub struct SessionRequest {
    pub runtime: Runtime,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub prompt: String,
    pub timeout_secs: u64,
    pub model: Option<String>,
    pub permission: PermissionPolicy,
}

#[derive(Debug, Clone)]
pub struct SessionOutcome {
    pub text: String,
    pub stop_reason: Option<String>,
    pub notices: Vec<String>,
    pub changes: Vec<AcpChange>,
}

impl From<AcpOutcome> for SessionOutcome {
    fn from(outcome: AcpOutcome) -> Self {
        Self {
            text: outcome.text,
            stop_reason: outcome.stop_reason,
            notices: outcome.notices,
            changes: outcome.changes,
        }
    }
}

pub async fn run_session(
    request: SessionRequest,
    on_event: EventCallback,
    cancel: Arc<AtomicBool>,
    permissions: PermissionBroker,
) -> Result<SessionOutcome, String> {
    match request.runtime {
        Runtime::Acp | Runtime::OpenCode | Runtime::Kimi => {
            let program = crate::launch::resolve_acp_program(&request.program)?;
            let mut args = request.args;
            if request.runtime != Runtime::Acp
                && !args.iter().any(|arg| arg.eq_ignore_ascii_case("acp"))
            {
                args.insert(0, "acp".to_string());
            }
            let outcome = crate::run_prompt(
                AcpRequest {
                    program,
                    args,
                    cwd: request.cwd,
                    prompt: request.prompt,
                    timeout_secs: request.timeout_secs,
                    model: request.model,
                    permission: request.permission,
                },
                on_event,
                cancel,
                permissions,
            )
            .await?;
            Ok(outcome.into())
        }
        Runtime::Codex | Runtime::Claude | Runtime::Pi => {
            crate::native::run(request, on_event, cancel).await
        }
        Runtime::CodexAppServer => crate::codex_app::run(request, on_event, cancel).await,
    }
}
