//! Protect unsaved work before handing the actual close to GPUI.
use gpui::{Context, Window};

use super::{HeronApp, Status, Tone};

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
        if self.guard_tex(cx) || self.guard_window_buffers(cx) || self.guard_preference_write(cx) {
            return false;
        }
        if self.guard_dirty_writing("退出")
            || self.guard_dirty_inspector("退出")
            || self.guard_dirty_canvas_note("退出")
        {
            cx.notify();
            return false;
        }
        if self.snapshot_ui.restoring || self.snapshot_ui.capturing || self.snapshot_ui.forking {
            self.status = Status {
                tone: Tone::Info,
                message: "快照操作尚未完成，请稍后再退出。".into(),
            };
            cx.notify();
            return false;
        }
        if let Some(session) = self.session.as_mut() {
            if let Err(error) = session.close() {
                self.status = Status {
                    tone: Tone::Error,
                    message: format!("无法关闭项目：{error}。请检查保存状态后重试。"),
                };
                cx.notify();
                return false;
            }
        }
        self.shutdown_mcp();
        true
    }
}
