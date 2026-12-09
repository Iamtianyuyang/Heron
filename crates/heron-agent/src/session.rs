use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use heron_process::Containment;

use crate::runtime_defs::StreamFormat;
use crate::{AcpChange, AcpOutcome, AcpRequest, EventCallback, PermissionBroker};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runtime {
    Acp,
    Codex,
    CodexAppServer,
    Claude,
    OpenCode,
    Kimi,
    Gemini,
    Qwen,
    Copilot,
    Goose,
    Droid,
    Cline,
    Cursor,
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
            "gemini" => Some(Self::Gemini),
            "qwen" => Some(Self::Qwen),
            "copilot" => Some(Self::Copilot),
            "goose" => Some(Self::Goose),
            "droid" => Some(Self::Droid),
            "cline" => Some(Self::Cline),
            "cursor" => Some(Self::Cursor),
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
            Self::Gemini => "gemini",
            Self::Qwen => "qwen",
            Self::Copilot => "copilot",
            Self::Goose => "goose",
            Self::Droid => "droid",
            Self::Cline => "cline",
            Self::Cursor => "cursor",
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

/// One ACP session configuration selection. `option_id` is the protocol id
/// (`thought_level`, `mode`, or an extension id), never a display name.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SessionConfigSelection {
    pub option_id: String,
    pub value: String,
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
    pub reasoning: Option<String>,
    pub config: Vec<SessionConfigSelection>,
    pub permission: PermissionPolicy,
}

#[derive(Debug, Clone)]
pub struct SessionOutcome {
    pub text: String,
    pub stop_reason: Option<String>,
    pub notices: Vec<String>,
    pub changes: Vec<AcpChange>,
    /// False when the Agent process tree could not be confirmed gone. The
    /// caller must keep the session registered so window close cannot treat
    /// the session as settled.
    pub cleanup_confirmed: bool,
}

/// A session that ended without a usable outcome.
#[derive(Debug, Clone)]
pub struct SessionFailure {
    pub message: String,
    /// False when the Agent process tree could not be confirmed gone. The
    /// caller must keep the session registered so window close cannot treat
    /// the session as settled.
    pub cleanup_confirmed: bool,
}

impl SessionFailure {
    pub fn confirmed(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            cleanup_confirmed: true,
        }
    }

    pub fn unconfirmed(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            cleanup_confirmed: false,
        }
    }

    /// A blocking session task ended without returning its own failure, for
    /// example because it panicked. The task owned the child process, so its
    /// process-tree cleanup cannot be confirmed; the caller must keep the
    /// session registered so close cannot treat it as settled.
    pub(crate) fn task_join_failure(label: &str, error: tokio::task::JoinError) -> Self {
        Self::unconfirmed(format!("{label} 会话任务异常结束: {error}"))
    }
}

impl std::fmt::Display for SessionFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl From<AcpOutcome> for SessionOutcome {
    fn from(outcome: AcpOutcome) -> Self {
        Self {
            text: outcome.text,
            stop_reason: outcome.stop_reason,
            notices: outcome.notices,
            changes: outcome.changes,
            cleanup_confirmed: outcome.cleanup_confirmed,
        }
    }
}

/// Run one Agent session.
///
/// `retained` receives the process boundary when an ACP session's cleanup
/// could not be confirmed; the caller must keep it registered so a later
/// close can re-check the tree. The blocking backends (native, Pi, Codex
/// app-server) own their containment inside the blocking task and cannot
/// hand it over, so they leave it untouched and their unconfirmed failures
/// stay registered without a re-checkable handle.
pub async fn run_session(
    request: SessionRequest,
    on_event: EventCallback,
    cancel: Arc<AtomicBool>,
    permissions: PermissionBroker,
    retained: &mut Option<Containment>,
) -> Result<SessionOutcome, SessionFailure> {
    let definition = request.runtime.def();
    match definition.stream {
        StreamFormat::Acp => {
            let plan = crate::runtime_defs::launch_plan(definition, &request)
                .map_err(SessionFailure::confirmed)?;
            let program = crate::launch::resolve_acp_program(&plan.program)
                .map_err(SessionFailure::confirmed)?;
            let outcome = crate::run_prompt(
                AcpRequest {
                    program,
                    args: plan.args,
                    cwd: request.cwd,
                    prompt: request.prompt,
                    timeout_secs: request.timeout_secs,
                    model: request.model,
                    reasoning: request.reasoning,
                    config: request.config,
                    permission: request.permission,
                },
                on_event,
                cancel,
                permissions,
                retained,
            )
            .await?;
            Ok(outcome.into())
        }
        StreamFormat::Codex | StreamFormat::Claude => {
            crate::native::run(request, on_event, cancel).await
        }
        StreamFormat::PiRpc => crate::pi_rpc::run(request, on_event, cancel).await,
        StreamFormat::CodexAppServer => crate::codex_app::run(request, on_event, cancel).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn blocking_task_join_failure_is_unconfirmed() {
        let error = tokio::task::spawn_blocking(|| panic!("injected panic"))
            .await
            .unwrap_err();
        let failure = SessionFailure::task_join_failure("Codex", error);
        assert!(!failure.cleanup_confirmed);
        assert!(failure.message.contains("Codex"), "{}", failure.message);
    }
}
