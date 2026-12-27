use super::*;

#[cfg(test)]
mod tests;

fn recovery_button(
    label: &'static str,
    selector: &'static str,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> design::controls::TextButton {
    design::controls::text_button(
        div()
            .id(selector)
            .debug_selector(move || selector.to_owned())
            .role(gpui::Role::Button)
            .aria_label(label)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .h(px(7. * tokens::GRID))
            .px(px(2. * tokens::GRID))
            .rounded(px(tokens::CONTROL_RADIUS))
            .text_size(px(tokens::CAPTION))
            .cursor_pointer()
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            }),
        label,
        cx.listener(move |app, _, window, cx| action(app, window, cx)),
    )
}

impl HeronApp {
    pub(in crate::app) fn guard_file_composition(&mut self, cx: &mut Context<Self>) -> bool {
        if self.center_view == CenterView::Writing || self.editor_marked_range.is_none() {
            return self.guard_component_composition(cx);
        }
        self.status = Status {
            tone: Tone::Warn,
            message: "请先完成输入法选字，或按 Esc 取消选字".into(),
        };
        cx.notify();
        true
    }

    pub(in crate::app) fn guard_project_buffers(&mut self, cx: &mut Context<Self>) -> bool {
        if self.guard_file_composition(cx) || self.guard_source_draft(cx) {
            return true;
        }
        if self.center_view == CenterView::Writing
            || !self.editor.as_ref().is_some_and(EditorDocument::dirty)
        {
            return self.guard_source_backups(cx);
        }
        self.status = Status {
            tone: Tone::Warn,
            message: "源码有未保存修改，请先保存（Ctrl+S）".into(),
        };
        cx.notify();
        true
    }

    pub(in crate::app) fn external_change_path(&self) -> Option<&str> {
        if !self.editing || self.center_view != CenterView::Document {
            return None;
        }
        let path = self.editor.as_ref()?.path()?;
        let relative = match &self.reading_pair {
            Some(pair) => &pair.path,
            None if self.standalone_source() => &self.document.as_ref()?.path,
            _ => return None,
        };
        let changed = self
            .editor_error
            .as_deref()?
            .strip_prefix("文件已被外部修改，未覆盖：")?;
        (changed == path.to_str()?
            && path.strip_prefix(self.session.as_ref()?.root()).ok()? == Path::new(relative))
        .then_some(relative)
    }

    fn can_revert_source(&self) -> bool {
        self.editing
            && self.uses_desk_bar()
            && self.editor.as_ref().is_some_and(EditorDocument::dirty)
    }

    pub(in crate::app) fn render_file_revert(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        (self.editor_error.is_none() && self.can_revert_source()).then(|| {
            recovery_button("还原", "btn-revert-file", Self::reload_editor_action, cx)
                .bg(rgba(tokens::WARN_SOFT))
                .text_color(rgb(tokens::WARN))
                .hover(|style| style.bg(rgba(tokens::WARN_HOVER)))
                .into_any_element()
        })
    }

    fn pending_file_reload(&self) -> Option<&Arc<FileReload>> {
        let request = self.editor_reload.as_ref()?;
        let editor = self.editor.as_ref()?;
        (editor.dirty()
            && (self.editor_error.is_some() || self.can_revert_source())
            && self.session.as_ref()?.generation() == request.generation
            && editor.path()? == request.path
            && editor.revision() == request.revision)
            .then_some(request)
    }

    pub(in crate::app) fn confirming_file_reload(&self) -> bool {
        self.pending_file_reload().is_some()
    }

    pub(in crate::app) fn reload_editor_action(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.guard_file_composition(cx) {
            self.focus_source(window, cx);
            return;
        }
        if self.editor_error.is_none() && !self.can_revert_source() {
            return;
        }
        if let Some(editor) = self.editor.as_ref().filter(|editor| editor.dirty()) {
            let (Some(session), Some(path)) = (&self.session, editor.path()) else {
                return;
            };
            self.editor_reload = Some(Arc::new(FileReload {
                generation: session.generation(),
                path: path.to_path_buf(),
                revision: editor.revision(),
            }));
            cx.notify();
        } else {
            self.reload_editor(window, cx);
        }
        self.focus_source(window, cx);
    }

    fn confirm_file_reload(
        &mut self,
        request: &Arc<FileReload>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .pending_file_reload()
            .is_some_and(|pending| Arc::ptr_eq(pending, request))
        {
            self.reload_editor(window, cx);
            self.focus_source(window, cx);
        }
    }

    pub(in crate::app) fn cancel_file_reload(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor_reload = None;
        self.focus_source(window, cx);
        cx.notify();
    }

    pub(in crate::app) fn file_reload_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(request) = self.pending_file_reload().cloned() else {
            let label = if self.editor.as_ref().is_some_and(EditorDocument::dirty) {
                "放弃修改并重载…"
            } else {
                "重新载入"
            };
            return recovery_button(label, "btn-reload-file", Self::reload_editor_action, cx)
                .bg(rgb(tokens::PANEL))
                .text_color(rgb(tokens::ACCENT))
                .hover(|style| style.bg(rgb(tokens::ACCENT_SOFT)))
                .into_any_element();
        };
        div()
            .flex_none()
            .flex()
            .gap(px(tokens::GRID))
            .child(
                recovery_button(
                    "确认放弃修改",
                    "btn-confirm-reload",
                    move |app, window, cx| app.confirm_file_reload(&request, window, cx),
                    cx,
                )
                .bg(rgb(tokens::DANGER_SOFT))
                .text_color(rgb(tokens::DANGER))
                .hover(|style| style.bg(rgb(tokens::DANGER)).text_color(rgb(tokens::PANEL))),
            )
            .child(
                recovery_button(
                    "保留修改",
                    "btn-cancel-reload",
                    Self::cancel_file_reload,
                    cx,
                )
                .bg(rgb(tokens::ACCENT))
                .text_color(rgb(tokens::PANEL))
                .on_accent()
                .hover(|style| style.bg(rgb(tokens::ACCENT_HOVER))),
            )
            .into_any_element()
    }
}
