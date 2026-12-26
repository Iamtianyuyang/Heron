use super::*;

impl HeronApp {
    pub(in crate::app) fn standalone_pdf(&self) -> bool {
        self.center_view == CenterView::Document
            && !self.canvas.active
            && self.reading_pair.is_none()
            && self.document.as_ref().is_some_and(|paper| paper.is_pdf)
    }

    pub(in crate::app) fn standalone_source(&self) -> bool {
        self.center_view == CenterView::Document
            && !self.canvas.active
            && self.reading_pair.is_none()
            && self.editor.is_some()
            && self.document.as_ref().is_some_and(|document| {
                !document.is_pdf
                    && document.error.is_none()
                    && document.markdown.is_none()
                    && !is_markdown_path(&document.path)
            })
    }

    pub(in crate::app) fn uses_desk_bar(&self) -> bool {
        (self.center_view == CenterView::Document && self.reading_pair.is_some())
            || self.standalone_source()
            || self.standalone_pdf()
    }

    pub(in crate::app) fn prepare_desk_for_file(&mut self, _path: &str) {
        self.desk.menu = None;
    }

    pub(in crate::app) fn desk_sidebar_visible(&self) -> bool {
        if self.center_view != CenterView::Document {
            return true;
        }
        if let Some(pair) = &self.reading_pair {
            return pair.sidebar_visible();
        }
        !self.desk.sidebar_hidden || !self.standalone_source()
    }

    pub(super) fn toggle_desk_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reading_pair.is_some() {
            self.toggle_pair_sidebar(cx);
            return;
        }
        if self.standalone_pdf() {
            let width = window.viewport_size().width;
            let show = !self.pdf_sidebar_visible(width);
            if self.guard_panel_toggle(cx) {
                return;
            }
            if show && !self.pdf_room_for_both(width) && self.inspector_edit.is_some() {
                self.guard_dirty_inspector("展开目录");
                cx.notify();
                return;
            }
            self.set_pdf_navigation(show, window, cx);
            cx.notify();
            return;
        }
        if self.guard_file_composition(cx) {
            return;
        }
        self.desk.sidebar_hidden = !self.desk.sidebar_hidden;
        if self.desk.sidebar_hidden {
            self.code_outline.clear_input_focus();
        }
        if self.editing && self.inspector_edit.is_none() && self.mcp_ui.field.active.is_none() {
            self.focus_source(window, cx);
        }
        cx.notify();
    }

    fn pdf_room_for_both(&self, width: Pixels) -> bool {
        let dock = if self.mcp_ui.open {
            mcp::MCP_DOCK_WIDTH
        } else {
            0.
        };
        width >= px(dock + tokens::SIDEBAR_WIDTH + tokens::INSPECTOR_WIDTH + 204.)
    }

    pub(super) fn has_pdf_context(&self) -> bool {
        let links = self.inspector_links();
        self.inspector_edit.is_some() || links.region_count > 0 || links.link_count > 0
    }

    pub(in crate::app) fn pdf_context_visible(&self, width: Pixels) -> bool {
        self.inspector_edit.is_some()
            || (self.desk.pdf_inspector_open
                && self.has_pdf_context()
                && (self.desk.pdf_sidebar_hidden || self.pdf_room_for_both(width)))
    }

    pub(in crate::app) fn pdf_sidebar_visible(&self, width: Pixels) -> bool {
        !self.desk.pdf_sidebar_hidden
            && (self.inspector_edit.is_none() || self.pdf_room_for_both(width))
    }

    pub(super) fn toggle_pdf_context(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.standalone_pdf() || self.guard_panel_toggle(cx) || !self.has_pdf_context() {
            return;
        }
        if self.guard_dirty_inspector("收起对照") || self.inspector_edit.is_some() {
            cx.notify();
            return;
        }
        let width = window.viewport_size().width;
        self.desk.pdf_inspector_open = !self.pdf_context_visible(width);
        if self.desk.pdf_inspector_open && !self.pdf_room_for_both(width) {
            self.set_pdf_navigation(false, window, cx);
        }
        cx.notify();
    }

    fn set_pdf_navigation(&mut self, show: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.desk.pdf_sidebar_hidden = !show;
        if !show {
            self.code_outline.clear_input_focus();
            if self.sidebar.handle_focused(window) || self.outline_focus.is_focused(window) {
                let focus = if self.editing_paper_note() {
                    &self.canvas_focus
                } else {
                    &self.root_focus
                };
                window.focus(focus, cx);
            }
        }
    }

    fn has_project_context(&self) -> bool {
        self.session.as_ref().is_some_and(|session| {
            let file = &session.registry().file;
            !file.regions.is_empty() || !file.links.is_empty() || !file.code_blocks.is_empty()
        })
    }

    pub(in crate::app) fn show_desk_context(&self) -> bool {
        if self.document.is_none() && self.inspector_edit.is_none() {
            return self.has_project_context();
        }
        if !self.standalone_source() || self.inspector_edit.is_some() {
            return true;
        }
        self.has_project_context() && self.desk.context_override.unwrap_or(false)
    }

    pub(super) fn render_context_toggle(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.has_project_context() {
            return None;
        }
        Some(
            button(
                "对照",
                "desk-toggle-context",
                |app, _, cx| {
                    if app.guard_file_composition(cx) || app.guard_dirty_inspector("收起对照") {
                        cx.notify();
                        return;
                    }
                    if app.inspector_edit.is_none() {
                        app.desk.context_override = Some(!app.show_desk_context());
                        cx.notify();
                    }
                },
                cx,
            )
            .when(self.show_desk_context(), |item| {
                item.bg(rgb(SIDEBAR)).text_color(rgb(ACCENT))
            })
            .into_any_element(),
        )
    }
}
