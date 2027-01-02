use super::navigator::{button, button_base};
use super::*;
use crate::app::{canvas::CanvasNoteTarget, design::tokens};

mod placement;
pub(super) mod stickies;

#[cfg(test)]
mod tests;

impl HeronApp {
    pub(in crate::app) fn editing_paper_note(&self) -> bool {
        self.canvas.note_edit.as_ref().is_some_and(|edit| {
            self.reading_pair.is_some() || matches!(edit.target, CanvasNoteTarget::Sticky { .. })
        })
    }

    pub(in crate::app) fn guard_paper_note(
        &mut self,
        destination: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.editing_paper_note() || !self.guard_dirty_canvas_note(destination) {
            return false;
        }
        cx.notify();
        true
    }

    pub(super) fn edit_selected_paper_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.selected_link.clone() {
            self.edit_paper_note(&id, window, cx);
        } else if let Some(id) = self.selected_region.clone() {
            self.edit_paper_summary(&id, window, cx);
        }
    }

    pub(super) fn edit_paper_summary(
        &mut self,
        region_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.paper_box_active() || !self.page_frames().any(|(_, id, _)| id == region_id) {
            return;
        }
        self.start_canvas_note_edit(
            CanvasNoteTarget::RegionSummary {
                region_id: region_id.to_string(),
            },
            window,
            cx,
        );
        if self.selected_region.as_deref() == Some(region_id) && self.selected_link.is_none() {
            self.sync_pdf_selection(cx);
            self.save_current_reading_selection();
        }
    }

    pub(super) fn edit_paper_note(
        &mut self,
        link_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.paper_box_active() || !self.page_links().any(|(_, link, _)| link.id == link_id) {
            return;
        }
        let changed = self.selected_link.as_deref() != Some(link_id);
        self.start_canvas_note_edit(
            CanvasNoteTarget::LinkNote {
                link_id: link_id.to_string(),
            },
            window,
            cx,
        );
        if changed && self.selected_link.as_deref() == Some(link_id) {
            self.sync_pdf_selection(cx);
            self.save_current_reading_selection();
        }
    }

    pub(super) fn render_paper_note_editor(
        &self,
        left: Pixels,
        width: impl Into<gpui::Length> + Clone,
        paper_visible: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let edit = self.canvas.note_edit.as_ref()?;
        let entity = cx.entity();
        let input = self.render_note_input(cx);
        let actions = self.note_actions(&edit.target, cx);
        let error = edit.error.clone();
        let hint = if self.canvas.note_marked_range.is_some() {
            "请先完成输入法选字"
        } else if matches!(edit.target, CanvasNoteTarget::Sticky { .. }) {
            if self.sticky_pending() {
                "正在保存便签"
            } else if edit.confirm_cancel {
                "再按 Esc 放弃修改 · Ctrl+S 保存"
            } else {
                "便签 · Ctrl+S / Ctrl+Enter 保存，Esc 取消"
            }
        } else if edit.text.is_empty() && !edit.original.is_empty() {
            "保存后移除批注"
        } else if matches!(edit.target, CanvasNoteTarget::RegionSummary { .. }) {
            "原文批注 · Ctrl+S / Ctrl+Enter 保存"
        } else {
            "关联批注 · Ctrl+S / Ctrl+Enter 保存"
        };
        Some(
            gpui::canvas(
                move |viewport, window, cx| {
                    let app = entity.read(cx);
                    let edit = app.canvas.note_edit.as_ref()?;
                    let text = &edit.text;
                    let sticky = matches!(edit.target, CanvasNoteTarget::Sticky { .. });
                    let height = placement::height(text, placement::width(viewport), window);
                    let placed = if sticky {
                        placement::place(viewport, app.sticky_edit_anchor(cx), height)
                    } else if let Some(anchor) =
                        paper_visible.then(|| app.paper_note_anchor()).flatten()
                    {
                        placement::by_frame(viewport, anchor, height)
                    } else {
                        placement::place(viewport, None, height)
                    };
                    let bounds = placed.bounds;
                    let failed = error.is_some();
                    let tone = if failed {
                        tokens::DANGER
                    } else if placed.fallback {
                        tokens::WARN
                    } else {
                        tokens::MUTED
                    };
                    let label = error.unwrap_or_else(|| {
                        if placed.fallback && sticky {
                            app.sticky_fallback().to_owned()
                        } else if placed.fallback {
                            "批注 · 原位置不可见".to_owned()
                        } else {
                            hint.to_owned()
                        }
                    });
                    let footer = div()
                        .id("desk-note-footer")
                        .aria_label(label.clone())
                        .debug_selector(|| "desk-note-footer".into())
                        .absolute()
                        .bottom(px(0.))
                        .left(px(0.))
                        .right(px(0.))
                        .h(px(placement::FOOTER))
                        .px(px(2. * tokens::GRID))
                        .flex()
                        .items_center()
                        .gap(px(tokens::GRID))
                        .bg(rgb(if failed {
                            tokens::DANGER_SOFT
                        } else {
                            tokens::BG
                        }))
                        .border_t_1()
                        .border_color(rgba(tokens::BORDER_RGBA))
                        .occlude()
                        .on_mouse_down(gpui::MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_size(px(tokens::CAPTION))
                                .text_color(rgb(tone))
                                .child(label),
                        )
                        .child(actions);
                    let mut card = tokens::overlay()
                        .id("desk-note-editor")
                        .debug_selector(|| "desk-note-editor".into())
                        .relative()
                        .w(bounds.size.width)
                        .h(bounds.size.height)
                        .overflow_hidden()
                        .occlude()
                        .bg(rgb(tokens::PANEL))
                        .rounded(px(tokens::CONTROL_RADIUS))
                        .border_color(rgb(if failed {
                            tokens::DANGER
                        } else {
                            tokens::ACCENT
                        }))
                        .child(input)
                        .child(footer)
                        .into_any_element();
                    card.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
                    Some(card)
                },
                |_, card, window, cx| {
                    if let Some(mut card) = card {
                        card.paint(window, cx);
                    }
                },
            )
            .absolute()
            .top(px(0.))
            .left(left)
            .w(width)
            .h_full()
            .into_any_element(),
        )
    }

    fn note_actions(&self, target: &CanvasNoteTarget, cx: &mut Context<Self>) -> AnyElement {
        let cancel = target.clone();
        let save = target.clone();
        let marked = self.canvas.note_marked_range.is_some();
        div()
            .flex_none()
            .flex()
            .gap(px(tokens::GRID))
            .child(
                button(
                    "取消",
                    "desk-note-cancel",
                    move |app, window, cx| {
                        if app
                            .canvas
                            .note_edit
                            .as_ref()
                            .is_some_and(|edit| edit.target == cancel)
                        {
                            app.cancel_canvas_note_edit(Some(window), cx);
                        }
                    },
                    cx,
                )
                .w(px(10. * tokens::GRID))
                .text_color(rgb(tokens::MUTED)),
            )
            .child(
                button_base(
                    "保存",
                    "desk-note-save",
                    move |app, window, cx| {
                        if app
                            .canvas
                            .note_edit
                            .as_ref()
                            .is_some_and(|edit| edit.target == save)
                            && app.canvas.note_marked_range.is_none()
                            && !app.guard_margin_queue(cx)
                        {
                            app.commit_canvas_note_edit(Some(window), cx);
                        }
                    },
                    cx,
                )
                .bg(rgb(if marked { tokens::LINE } else { tokens::ACCENT }))
                .text_color(rgb(if marked { tokens::TEXT } else { tokens::PANEL }))
                .on_accent(),
            )
            .into_any_element()
    }
}
