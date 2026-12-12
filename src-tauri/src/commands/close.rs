use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::Manager;

use crate::commands::error::{CommandError, CommandResult};
use crate::state::{AppState, ClosePhase, CloseReadiness};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct CloseStateView {
    pub pending: bool,
    pub phase: Option<String>,
    pub message: Option<String>,
    pub error: Option<String>,
}

pub(crate) fn prompt_message(readiness: CloseReadiness) -> &'static str {
    match readiness {
        CloseReadiness::WorkRunning => {
            "实验、Agent 或模型发现仍在运行。取消并确认清理完成后，Heron 会退出。"
        }
        CloseReadiness::AdmissionInFlight => {
            "仍有操作正在进行。取消并确认清理完成后，Heron 会退出。"
        }
        CloseReadiness::Quiescent => "确认清理完成后，Heron 会退出。",
    }
}

fn idle() -> CloseStateView {
    CloseStateView {
        pending: false,
        phase: None,
        message: None,
        error: None,
    }
}

fn state_view(state: &AppState) -> CloseStateView {
    let error = state.last_close_error();
    match state.close_phase() {
        ClosePhase::Closing => CloseStateView {
            pending: true,
            phase: Some("confirm".to_string()),
            message: Some(prompt_message(state.close_readiness()).to_string()),
            error,
        },
        ClosePhase::Cleaning => CloseStateView {
            pending: true,
            phase: Some("canceling".to_string()),
            message: None,
            error,
        },
        ClosePhase::Idle | ClosePhase::Ready => CloseStateView { error, ..idle() },
    }
}

#[tauri::command]
#[specta::specta]
pub fn get_close_state(state: tauri::State<'_, AppState>) -> CloseStateView {
    state_view(&state)
}

#[tauri::command]
#[specta::specta]
pub fn cancel_close(state: tauri::State<'_, AppState>) {
    state.cancel_close();
}

#[tauri::command]
#[specta::specta]
pub async fn confirm_close(app: tauri::AppHandle) -> CommandResult<CloseStateView> {
    let state = app.state::<AppState>();
    // A confirmed prompt is Closing; a retry after a failed attempt is Idle.
    // Both enter Cleaning atomically, and only the winner runs the cleanup.
    if !state.begin_cleanup() && !state.begin_close_and_cleanup() {
        return Ok(state_view(&state));
    }

    let handle = app.clone();
    let prepared =
        tauri::async_runtime::spawn_blocking(move || handle.state::<AppState>().prepare_exit(true))
            .await;

    match prepared {
        Ok(Ok(())) => {
            app.exit(0);
            Ok(state_view(&app.state::<AppState>()))
        }
        Ok(Err(error)) => {
            app.state::<AppState>().abort_close();
            app.state::<AppState>().record_close_error(error.clone());
            Err(CommandError::from(error))
        }
        Err(error) => {
            app.state::<AppState>().abort_close();
            let message = format!("关闭任务失败：{error}");
            app.state::<AppState>().record_close_error(message.clone());
            Err(CommandError::from(message))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CloseFault {
    RetainUnsettled,
    DelaySettle,
}

pub(crate) fn fault_from_parts(
    enabled: bool,
    isolated: bool,
    value: Option<&str>,
) -> Option<CloseFault> {
    if !enabled || !isolated {
        return None;
    }
    match value {
        Some("retain-unsettled") => Some(CloseFault::RetainUnsettled),
        Some("delay-settle-2000") => Some(CloseFault::DelaySettle),
        _ => None,
    }
}

pub(crate) fn maybe_inject_close_fault(state: &AppState) {
    let isolated = std::env::var("HERON_E2E_ISOLATED").as_deref() == Ok("1");
    let fault = std::env::var("HERON_E2E_CLOSE_FAULT").ok();
    let Some(fault) = fault_from_parts(cfg!(feature = "e2e-faults"), isolated, fault.as_deref())
    else {
        return;
    };
    apply_close_fault(state, fault);
}

pub(crate) fn apply_close_fault(state: &AppState, fault: CloseFault) {
    const MARKER_RUN_ID: &str = "e2e-close-fault";
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let key = format!("e2e-close-fault-{stamp}");
    let flag = Arc::new(AtomicBool::new(false));
    if let Ok(mut registry) = state.cancel.lock() {
        registry.insert(key.clone(), flag);
    }
    if fault == CloseFault::DelaySettle {
        let registry = state.cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(2000));
            if let Ok(mut registry) = registry.lock() {
                registry.remove(&key);
            }
        });
        return;
    }
    // Keep a pending marker after the real project run cleans itself up so the
    // timeout scenario also exercises the retained-lock branch. Debug-only.
    if let Some(root) = state.project_root() {
        let data_dir = state.data_dir.clone();
        std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(60);
            while std::time::Instant::now() < deadline {
                if crate::state::mark_project_run(&data_dir, &root, MARKER_RUN_ID).is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> (tempfile::TempDir, AppState) {
        let temp = tempfile::tempdir().unwrap();
        let state =
            AppState::new(temp.path().join("data"), temp.path().join("plugins"), None).unwrap();
        (temp, state)
    }

    #[test]
    fn close_faults_require_the_feature_and_isolated_run() {
        assert_eq!(
            fault_from_parts(false, true, Some("retain-unsettled")),
            None
        );
        assert_eq!(
            fault_from_parts(true, false, Some("retain-unsettled")),
            None
        );
        assert_eq!(
            fault_from_parts(true, true, Some("retain-unsettled")),
            Some(CloseFault::RetainUnsettled)
        );
        assert_eq!(
            fault_from_parts(true, true, Some("delay-settle-2000")),
            Some(CloseFault::DelaySettle)
        );
        assert_eq!(fault_from_parts(true, true, Some("unknown")), None);
    }

    #[test]
    fn retained_fault_keeps_close_unsettled_until_removed() {
        let (_temp, state) = state();
        apply_close_fault(&state, CloseFault::RetainUnsettled);
        assert!(state.runs_unsettled());
        state.cancel.lock().unwrap().clear();
        assert!(!state.runs_unsettled());
    }
}
