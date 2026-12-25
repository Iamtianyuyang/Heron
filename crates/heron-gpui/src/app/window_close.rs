//! Window close flow: guard unsaved buffers, stop a running experiment, wait
//! for the cleanup to finish, and only then release the project lock.

use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, relative, rgb, AnyElement, Context, Window};

use super::widgets::{dialog_button, ButtonKind};
use super::{HeronApp, Status, Tone, ACCENT, BORDER, ERROR, MUTED, PANEL, TEXT};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CloseAction {
    Allow,
    WaitForCleanup,
    BlockedCleanup,
}

pub(super) fn classify_close(
    experiments_blocked: bool,
    experiments_active: bool,
) -> CloseAction {
    if !experiments_blocked {
        return CloseAction::Allow;
    }
    if experiments_active {
        CloseAction::WaitForCleanup
    } else {
        CloseAction::BlockedCleanup
    }
}

impl HeronApp {
    pub(crate) fn on_window_should_close(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.research_copy_open() {
            self.dismiss_research_copy(window, cx);
            return false;
        }
        if self.guard_window_buffers(cx)
            || self.window_close_error.is_some()
            || self.guard_preference_write(cx)
        {
            return false;
        }
        if self.window_close_confirming {
            self.cancel_window_close_confirmation(window, cx);
            return false;
        }
        if self.window_close_waiting {
            return false;
        }
        let Some(session) = self.session.as_ref() else {
            self.shutdown_mcp();
            return true;
        };
        let experiments = session.experiment_context();
        let experiments_error = experiments
            .ensure_can_close()
            .err()
            .map(|error| error.to_string());
        let experiments_active = experiments.has_active_run();
        match classify_close(experiments_error.is_some(), experiments_active) {
            CloseAction::Allow => {
                self.shutdown_mcp();
                true
            }
            CloseAction::BlockedCleanup => {
                let message = experiments_error
                    .unwrap_or_else(|| "仍有清理尚未确认，不能关闭项目".to_string());
                self.status = Status {
                    tone: Tone::Warn,
                    message: format!("无法关闭：{message}"),
                };
                cx.notify();
                false
            }
            CloseAction::WaitForCleanup => {
                self.open_window_close_confirmation(window, cx);
                false
            }
        }
    }

    fn open_window_close_confirmation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.window_close_previous_focus =
            window.focused(cx).or_else(|| Some(self.root_focus.clone()));
        self.window_close_confirming = true;
        self.window_close_error = None;
        self.status = Status {
            tone: Tone::Info,
            message: "确认取消任务并退出，或继续运行".to_string(),
        };
        window.focus(&self.window_close_cancel_focus, cx);
        cx.notify();
    }

    fn cancel_window_close_confirmation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.window_close_confirming = false;
        self.window_close_attempt = self.window_close_attempt.wrapping_add(1);
        self.status = Status {
            tone: Tone::Info,
            message: "已取消退出，任务继续运行".to_string(),
        };
        self.restore_window_close_focus(window, cx);
        cx.notify();
    }

    fn restore_window_close_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self
            .window_close_previous_focus
            .take()
            .unwrap_or_else(|| self.root_focus.clone());
        window.focus(&focus, cx);
    }

    fn start_window_close_cleanup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.start_window_close_cleanup_with_timeout(
            window,
            cx,
            heron_exec::CANCEL_CLEANUP_WORST_CASE,
        );
    }

    pub(super) fn start_window_close_cleanup_with_timeout(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        timeout: Duration,
    ) {
        if self.window_close_waiting {
            return;
        }
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let experiments = session.experiment_context();
        let generation = session.generation();
        self.window_close_confirming = false;
        self.shutdown_mcp();
        self.window_close_attempt = self.window_close_attempt.wrapping_add(1);
        let attempt = self.window_close_attempt;
        self.window_close_waiting = true;
        self.window_close_error = None;
        if experiments.has_active_run() {
            experiments.cancel_all();
        }
        self.status = Status {
            tone: Tone::Info,
            message: "正在停止运行中的任务并等待清理…".to_string(),
        };
        window.focus(&self.window_close_dialog_focus, cx);
        cx.notify();
        let deadline = Instant::now() + timeout;
        let wait_experiments = experiments.clone();
        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let experiments_task = wait_experiments.clone();
            let state = cx
                .background_executor()
                .spawn(async move {
                    let experiments_error = experiments_task
                        .ensure_can_close()
                        .err()
                        .map(|error| error.to_string());
                    let experiments_active = experiments_task.has_active_run();
                    (experiments_error, experiments_active)
                })
                .await;
            let timed_out = Instant::now() >= deadline;
            let mut outcome = 0u8;
            let _ = this.update_in(cx, |app, window, cx| {
                let same_attempt = app.window_close_attempt == attempt
                    && app
                        .session
                        .as_ref()
                        .is_some_and(|session| session.generation() == generation);
                if !same_attempt {
                    outcome = 2;
                    return;
                }
                match classify_close(state.0.is_some(), state.1) {
                    CloseAction::Allow => {
                        app.window_close_waiting = false;
                        if app.guard_window_buffers(cx) {
                            outcome = 2;
                            app.restore_window_close_focus(window, cx);
                            return;
                        }
                        let close_result = app.session.as_mut().map(|session| session.close());
                        match close_result {
                            Some(Ok(())) => {
                                outcome = 1;
                                app.window_close_error = None;
                                window.remove_window();
                            }
                            Some(Err(error)) => {
                                outcome = 2;
                                let message = format!(
                                    "关闭项目失败：{error}。项目锁仍保留，Heron 将继续运行。"
                                );
                                app.window_close_error = Some(message);
                                window.focus(&app.window_close_dismiss_focus, cx);
                                app.status = Status {
                                    tone: Tone::Error,
                                    message: "清理未完成，项目仍被锁定".to_string(),
                                };
                                cx.notify();
                            }
                            None => outcome = 2,
                        }
                    }
                    CloseAction::BlockedCleanup | CloseAction::WaitForCleanup => {
                        if timed_out {
                            outcome = 2;
                            app.window_close_waiting = false;
                            let detail =
                                state.0.unwrap_or_else(|| "清理尚未确认".to_string());
                            app.window_close_error = Some(format!(
                                "等待清理超过 {} 秒。{detail}。项目锁仍保留，Heron 将继续运行；请重试清理或返回应用。",
                                timeout.as_secs(),
                            ));
                            window.focus(&app.window_close_dismiss_focus, cx);
                            app.status = Status {
                                tone: Tone::Warn,
                                message: "清理未完成，项目仍被锁定".to_string(),
                            };
                            cx.notify();
                        }
                    }
                }
            });
            if outcome != 0 {
                break;
            }
        })
        .detach();
    }

    fn dismiss_window_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.window_close_waiting {
            return;
        }
        self.window_close_attempt = self.window_close_attempt.wrapping_add(1);
        self.window_close_error = None;
        self.status = Status {
            tone: Tone::Info,
            message: "已返回应用；项目仍保持打开".to_string(),
        };
        self.restore_window_close_focus(window, cx);
        cx.notify();
    }

    pub(super) fn on_window_close_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.to_ascii_lowercase();
        if !matches!(key.as_str(), "tab" | "escape" | "enter" | "space") {
            return;
        }
        cx.stop_propagation();
        if self.window_close_waiting {
            if key == "tab" && !self.window_close_dialog_focus.is_focused(window) {
                window.focus(&self.window_close_dialog_focus, cx);
            }
            return;
        }
        let confirming = self.window_close_confirming;
        let failed = self.window_close_error.is_some();
        if !confirming && !failed {
            return;
        }
        if key == "escape" {
            if confirming {
                self.cancel_window_close_confirmation(window, cx);
            } else {
                self.dismiss_window_close(window, cx);
            }
            return;
        }
        let (first, second) = if confirming {
            (
                self.window_close_confirm_focus.clone(),
                self.window_close_cancel_focus.clone(),
            )
        } else {
            (
                self.window_close_retry_focus.clone(),
                self.window_close_dismiss_focus.clone(),
            )
        };
        if key == "tab" {
            let target = if event.keystroke.modifiers.shift {
                if first.is_focused(window) {
                    &second
                } else {
                    &first
                }
            } else if second.is_focused(window) {
                &first
            } else {
                &second
            };
            window.focus(target, cx);
            return;
        }
        if first.is_focused(window) {
            self.start_window_close_cleanup(window, cx);
        } else if second.is_focused(window) {
            if confirming {
                self.cancel_window_close_confirmation(window, cx);
            } else {
                self.dismiss_window_close(window, cx);
            }
        }
    }

    pub(super) fn render_window_close_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.window_close_confirming
            && !self.window_close_waiting
            && self.window_close_error.is_none()
        {
            return None;
        }
        let failed = self.window_close_error.is_some();
        let confirming = self.window_close_confirming;
        let mut dialog = div()
            .id("window-close-dialog")
            .debug_selector(|| "window-close-dialog".to_string())
            .track_focus(&self.window_close_dialog_focus)
            .w(px(440.))
            .max_w(relative(0.9))
            .rounded_lg()
            .border_1()
            .border_color(rgb(if failed { 0xE4B4B4 } else { BORDER }))
            .bg(rgb(PANEL))
            .p_6()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .text_size(px(17.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(TEXT))
                    .child(if failed {
                        "无法退出 Heron"
                    } else if confirming {
                        "退出 Heron？"
                    } else {
                        "正在退出 Heron…"
                    }),
            );
        if confirming {
            dialog = dialog
                .child(
                    div()
                        .debug_selector(|| "window-close-confirmation".to_string())
                        .text_size(px(11.5))
                        .line_height(px(19.))
                        .text_color(rgb(MUTED))
                        .child("取消正在运行的工作并确认清理完成后，Heron 会退出。"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap_2()
                        .child(dialog_button(
                            "取消并退出",
                            "window-close-confirm",
                            ButtonKind::Danger,
                            &self.window_close_confirm_focus,
                            |this, window, cx| this.start_window_close_cleanup(window, cx),
                            cx,
                        ))
                        .child(dialog_button(
                            "继续运行",
                            "window-close-cancel",
                            ButtonKind::Primary,
                            &self.window_close_cancel_focus,
                            |this, window, cx| this.cancel_window_close_confirmation(window, cx),
                            cx,
                        )),
                );
        } else if let Some(error) = &self.window_close_error {
            dialog = dialog
                .child(
                    div()
                        .debug_selector(|| "window-close-error-title".to_string())
                        .text_size(px(12.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(ERROR))
                        .child("清理未完成，项目仍被锁定"),
                )
                .child(
                    div()
                        .debug_selector(|| "window-close-error".to_string())
                        .text_size(px(11.5))
                        .line_height(px(19.))
                        .text_color(rgb(MUTED))
                        .child(error.clone()),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap_2()
                        .child(dialog_button(
                            "重试清理",
                            "window-close-retry",
                            ButtonKind::Danger,
                            &self.window_close_retry_focus,
                            |this, window, cx| this.start_window_close_cleanup(window, cx),
                            cx,
                        ))
                        .child(dialog_button(
                            "返回应用",
                            "window-close-dismiss",
                            ButtonKind::Primary,
                            &self.window_close_dismiss_focus,
                            |this, window, cx| this.dismiss_window_close(window, cx),
                            cx,
                        )),
                );
        } else {
            dialog = dialog
                .child(
                    div()
                        .text_size(px(11.5))
                        .line_height(px(19.))
                        .text_color(rgb(MUTED))
                        .child("正在停止当前工作并确认进程清理，完成后会自动退出。"),
                )
                .child(
                    div()
                        .id("window-close-progress")
                        .debug_selector(|| "window-close-progress".to_string())
                        .text_size(px(11.5))
                        .text_color(rgb(ACCENT))
                        .child("正在取消并退出…"),
                );
        }
        Some(
            div()
                .id("window-close-overlay")
                .debug_selector(|| "window-close-overlay".to_string())
                .absolute()
                .top(px(0.))
                .right(px(0.))
                .bottom(px(0.))
                .left(px(0.))
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(0x14203859))
                .child(dialog)
                .into_any_element(),
        )
    }
}
