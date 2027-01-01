//! `app.rs` 拆出的历史、导入导出与删除。

use super::*;

impl HeronApp {
    pub(crate) fn undo_action(&mut self, cx: &mut Context<Self>) {
        if self.tex.editing_insert() {
            self.sticky_error("请先完成当前推导", cx);
            return;
        }
        if self.guard_paper_queue(cx) {
            return;
        }
        if self.guard_dirty_canvas_note("撤销") {
            cx.notify();
            return;
        }
        if self.guard_dirty_inspector("撤销") {
            cx.notify();
            return;
        }
        self.discard_inspector_edit();
        let result = self
            .session
            .as_mut()
            .map(|session| session.undo_with_history());
        match result {
            Some(Ok(history)) => {
                let revision = history.state.registry_revision;
                self.sync_history_positions(&history);
                self.sync_session_warnings();
                self.skipped_records = self
                    .session
                    .as_ref()
                    .map(|session| session.skipped_records())
                    .unwrap_or_default();
                self.status = Status {
                    tone: Tone::Success,
                    message: format!("已撤销 · revision {revision}"),
                };
                // 撤销断线：同方向从端口把线拉出来（design/s3 §四.3）。
                self.replay_dropped_wire(true, cx);
                self.restore_selection_after_history(&history, cx);
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Warn,
                    message: error.to_string(),
                };
            }
            None => {}
        }
        cx.notify();
    }

    pub(crate) fn redo_action(&mut self, cx: &mut Context<Self>) {
        if self.tex.editing_insert() {
            self.sticky_error("请先完成当前推导", cx);
            return;
        }
        if self.guard_paper_queue(cx) {
            return;
        }
        if self.guard_dirty_canvas_note("重做") {
            cx.notify();
            return;
        }
        if self.guard_dirty_inspector("重做") {
            cx.notify();
            return;
        }
        self.discard_inspector_edit();
        let result = self
            .session
            .as_mut()
            .map(|session| session.redo_with_history());
        match result {
            Some(Ok(history)) => {
                let revision = history.state.registry_revision;
                self.sync_history_positions(&history);
                self.status = Status {
                    tone: Tone::Success,
                    message: format!("已重做 · revision {revision}"),
                };
                self.replay_dropped_wire(false, cx);
                self.restore_selection_after_history(&history, cx);
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Warn,
                    message: error.to_string(),
                };
            }
            None => {}
        }
        cx.notify();
    }

    /// 断线动画的撤销/重做方向：撤销把刚断开的那条线从端口拉出来，重做再缩回去。
    /// 线不在（被别的操作改过）就什么都不做，动画永远跟着真实数据走。
    pub(crate) fn replay_dropped_wire(&mut self, undo: bool, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            return;
        }
        let Some((id, was_present)) = self.dropped_wire() else {
            return;
        };
        // 以 registry 为准：page_links 还带页面/框可见性过滤，撤回来的线可能暂时不满足。
        let present = self.session.as_ref().is_some_and(|session| {
            let file = &session.registry().file;
            file.links.iter().any(|link| link.id == id)
                || file.frame_links.iter().any(|link| link.id == id)
        });
        // 只有「这条线在不在」真的翻转了才播，别的撤销不借用它做动画。
        if present == was_present {
            return;
        }
        self.mark_dropped_wire_visible(present);
        match (undo, present) {
            (true, true) => self.begin_dropped_wire_retract_out(&id, cx),
            (false, false) => self.begin_wire_retract(&id, cx),
            _ => {}
        }
    }

    pub(crate) fn guard_yaml_import(&mut self, cx: &mut Context<Self>) -> bool {
        self.guard_paper_queue(cx)
            || self.guard_dirty_canvas_note("导入关联")
            || self.guard_dirty_inspector("导入关联")
    }

    pub(crate) fn import_action(&mut self, cx: &mut Context<Self>) {
        if self.guard_yaml_import(cx) {
            cx.notify();
            return;
        }
        self.discard_inspector_edit();
        let result = self.session.as_mut().map(|session| session.import_yaml());
        match result {
            Some(Ok(result)) => {
                self.sync_canvas_positions();
                // `session.import_yaml` 已经把导入警告和读侧修数警告合到一起，
                // 这里只取 `result.warnings` 会把 color=9 那类读侧警告丢掉。
                self.sync_session_warnings();
                self.skipped_records = result.skipped_records;
                self.status = Status {
                    tone: if result.skipped_records > 0 {
                        Tone::Warn
                    } else {
                        Tone::Success
                    },
                    message: format!(
                        "已从 theory/links.yaml 导入 · revision {}{}",
                        result.state.registry_revision,
                        if result.skipped_records > 0 {
                            format!(" · 跳过 {} 条", result.skipped_records)
                        } else {
                            String::new()
                        }
                    ),
                };
                self.sanitize_selection(cx);
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
            }
            None => {}
        }
        cx.notify();
    }

    pub(crate) fn export_action(&mut self, cx: &mut Context<Self>) {
        if self.guard_paper_queue(cx) {
            return;
        }
        let result = self.session.as_mut().map(|session| session.export_yaml());
        match result {
            Some(Ok(result)) => {
                self.status = Status {
                    tone: Tone::Success,
                    message: format!("已导出 theory/links.yaml · {} 字节", result.bytes_written),
                };
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
            }
            None => {}
        }
        cx.notify();
    }

    /// 把 session 侧的警告重新拉进视图。任何重建/重载 registry 的路径都要过这一步，
    /// 否则状态栏徽标会停留在上一次的列表上（导入、重新载入以前就会丢）。
    pub(crate) fn sync_session_warnings(&mut self) {
        self.warnings = self
            .session
            .as_ref()
            .map(|session| session.warnings().to_vec())
            .unwrap_or_default();
    }

    pub(crate) fn reload_action(&mut self, cx: &mut Context<Self>) {
        if self.guard_paper_queue(cx) || self.guard_preference_write(cx) {
            return;
        }
        if self.guard_dirty_writing("重新载入") {
            cx.notify();
            return;
        }
        if self.guard_dirty_inspector("重新载入") {
            cx.notify();
            return;
        }
        if self.guard_dirty_canvas_note("重新载入") {
            cx.notify();
            return;
        }
        self.discard_inspector_edit();
        let result = self.session.as_mut().map(|session| session.reload());
        match result {
            Some(Ok(())) => {
                self.sync_canvas_positions();
                self.sync_session_warnings();
                self.status = Status {
                    tone: Tone::Info,
                    message: "已从 SQLite 重新载入".to_string(),
                };
                self.sanitize_selection(cx);
                self.refresh_tree(cx);
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
            }
            None => {}
        }
        cx.notify();
    }

    pub(crate) fn delete_region_action(&mut self, cx: &mut Context<Self>) {
        if self.guard_paper_queue(cx) {
            return;
        }
        if self.guard_dirty_canvas_note("删除区域") {
            cx.notify();
            return;
        }
        if self.guard_dirty_inspector("删除区域") {
            cx.notify();
            return;
        }
        self.discard_inspector_edit();
        let Some(region_id) = self.selected_region.clone() else {
            return;
        };
        let result = self
            .session
            .as_mut()
            .map(|session| session.remove_region(&region_id));
        match result {
            Some(Ok(state)) => {
                self.selected_region = None;
                self.selected_link = None;
                self.selected_frame_link = None;
                self.status = Status {
                    tone: Tone::Success,
                    message: format!("已删除区域（可撤销）· revision {}", state.registry_revision),
                };
                self.sanitize_selection(cx);
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
            }
            None => {}
        }
        cx.notify();
    }

    pub(crate) fn disconnect_link_action(&mut self, id: String, cx: &mut Context<Self>) {
        if self.guard_paper_queue(cx) {
            return;
        }
        if self.guard_dirty_canvas_note("断开关联") {
            cx.notify();
            return;
        }
        if self.guard_dirty_inspector("断开关联") {
            cx.notify();
            return;
        }
        self.discard_inspector_edit();
        let result = self
            .session
            .as_mut()
            .map(|session| session.remove_link(&id));
        match result {
            Some(Ok(state)) => {
                if self.selected_link.as_deref() == Some(id.as_str()) {
                    self.selected_link = None;
                }
                self.status = Status {
                    tone: Tone::Success,
                    message: format!("已断开关联（可撤销）· revision {}", state.registry_revision),
                };
                self.sanitize_selection(cx);
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
            }
            None => {}
        }
        cx.notify();
    }

    pub(crate) fn region_context_focus(&mut self, id: &str, cx: &mut Context<Self>) -> FocusHandle {
        if let Some((current, focus)) = &self.sidebar.selected_region_focus {
            if current == id {
                return focus.clone();
            }
        }
        let focus = cx.focus_handle().tab_stop(true);
        self.sidebar.selected_region_focus = Some((id.to_owned(), focus.clone()));
        focus
    }

    pub(crate) fn region_context_items(&self, id: &str) -> Vec<sidebar::ContextMenuItem> {
        let Some(region) = self.session.as_ref().and_then(|session| {
            session
                .registry()
                .file
                .regions
                .iter()
                .find(|region| region.id == id)
        }) else {
            return Vec::new();
        };
        let label = if region.label.trim().is_empty() {
            region.id.clone()
        } else {
            region.label.clone()
        };
        let edit_id = id.to_owned();
        let select_id = id.to_owned();
        let duplicate_id = id.to_owned();
        let delete_id = id.to_owned();
        let copy_id = id.to_owned();
        let copy_label = label.clone();
        vec![
            sidebar::ContextMenuItem::action("编辑区域信息", move |app, window, cx| {
                let exists = app.session.as_ref().is_some_and(|session| {
                    session
                        .registry()
                        .file
                        .regions
                        .iter()
                        .any(|region| region.id == edit_id)
                });
                if !exists {
                    return;
                }
                if app.selected_region.as_deref() != Some(edit_id.as_str())
                    && !app.select_region_in_memory(&edit_id, cx)
                {
                    return;
                }
                if app
                    .reading_pair
                    .as_ref()
                    .is_some_and(|pair| !pair.inspector_visible())
                {
                    app.toggle_pair_inspector(window, cx);
                }
                if !app
                    .reading_pair
                    .as_ref()
                    .is_some_and(|pair| pair.inspector_visible())
                {
                    return;
                }
                app.start_region_edit(edit_id.clone(), window, cx);
            }),
            sidebar::ContextMenuItem::action("选择区域", move |app, _, cx| {
                let exists = app.session.as_ref().is_some_and(|session| {
                    session
                        .registry()
                        .file
                        .regions
                        .iter()
                        .any(|region| region.id == select_id)
                });
                if !exists {
                    return;
                }
                if app.select_region_in_memory(&select_id, cx) {
                    cx.notify();
                }
            }),
            sidebar::ContextMenuItem::action("新增区域副本", move |app, _, cx| {
                let exists = app.session.as_ref().is_some_and(|session| {
                    session
                        .registry()
                        .file
                        .regions
                        .iter()
                        .any(|region| region.id == duplicate_id)
                });
                if exists {
                    app.duplicate_region_action(duplicate_id.clone(), cx);
                }
            }),
            sidebar::ContextMenuItem::action("复制区域名称", move |app, _, cx| {
                let exists = app.session.as_ref().is_some_and(|session| {
                    session
                        .registry()
                        .file
                        .regions
                        .iter()
                        .any(|region| region.id == copy_id)
                });
                if !exists {
                    return;
                }
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_label.clone()));
                app.status = Status {
                    tone: Tone::Success,
                    message: format!("已复制区域名称 · {copy_label}"),
                };
                cx.notify();
            }),
            sidebar::ContextMenuItem::dangerous("删除区域", move |app, window, cx| {
                let exists = app.session.as_ref().is_some_and(|session| {
                    session
                        .registry()
                        .file
                        .regions
                        .iter()
                        .any(|region| region.id == delete_id)
                });
                if !exists {
                    return;
                }
                if app.selected_region.as_deref() == Some(delete_id.as_str()) {
                    app.delete_region_action(cx);
                    window.focus(&app.root_focus, cx);
                }
            }),
        ]
    }
}
