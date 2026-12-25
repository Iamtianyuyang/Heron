use super::*;
use crate::app::reading_pair::navigator::button;

const PAPER_DRAG_SLOP: f32 = 4.;

fn paper_drag_started(start: Point<Pixels>, position: Point<Pixels>) -> bool {
    (position.x - start.x)
        .abs()
        .max((position.y - start.y).abs())
        >= px(PAPER_DRAG_SLOP)
}

impl HeronApp {
    pub(super) fn paper_draft_ready(&self) -> bool {
        self.reading_pair.as_ref().is_some_and(|pair| {
            pair.anchors.paper_pending.is_none()
                && pair
                    .anchors
                    .draft
                    .is_some_and(|draft| !draft.dragging && !draft.parameter)
                && !pair.anchors.blocks.busy()
                && pair.anchors.adjustment.is_none()
        })
    }

    pub(in crate::app) fn retain_paper_draft(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.center_view != CenterView::Document
            || !self.root_focus.is_focused(window)
            || !self.paper_draft_ready()
            || self.search_open
            || self.project_prompt_open
            || self.pair_menu_open()
            || self.choosing_stroke()
            || self.editing_paper_note()
            || self.editor_marked_range.is_some()
            || self.guard_component_composition(cx)
        {
            return false;
        }
        self.save_pdf_block(cx);
        true
    }

    pub(in crate::app) fn guard_anchor_write(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(message) = self
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.saving_hint())
        else {
            return false;
        };
        self.status = Status {
            tone: Tone::Info,
            message: message.into(),
        };
        cx.notify();
        true
    }

    pub(in crate::app) fn guard_paper_box(&mut self, cx: &mut Context<Self>) -> bool {
        if self.guard_paper_queue(cx) {
            return true;
        }
        if !self.paper_box_active() {
            return false;
        }
        let message = if self.picking_parameter() {
            "请点右侧变量完成配对，或按 Esc 取消"
        } else if self
            .reading_pair
            .as_ref()
            .is_some_and(|pair| pair.anchors.draft.is_some() && !pair.anchors.blocks.busy())
        {
            "请先关联代码或保留为块，或按 Esc 取消框选"
        } else {
            "请先完成当前操作，或按 Esc 取消"
        };
        self.status = Status {
            tone: Tone::Warn,
            message: message.into(),
        };
        cx.notify();
        true
    }

    pub(in crate::app) fn clear_paper_box(&mut self) -> bool {
        let Some(pair) = &mut self.reading_pair else {
            return false;
        };
        if pair.anchors.saving_hint().is_some() {
            return false;
        }
        let adjustment = pair.anchors.adjustment.take();
        let blocked = pair.anchors.blocks.cancel();
        pair.anchors.blocks.select_custom_port(None);
        let margin = pair.margins.cancel_drag();
        let pending = pair.anchors.paper_pending.take().is_some();
        pair.anchors.draft.take().is_some() || pending || adjustment.is_some() || blocked || margin
    }

    pub(in crate::app) fn cancel_paper_box(&mut self, cx: &mut Context<Self>) -> bool {
        if self.center_view != CenterView::Document {
            return false;
        }
        if self
            .reading_pair
            .as_ref()
            .is_some_and(|pair| pair.anchors.paper_pending.is_some())
        {
            if self
                .reading_pair
                .as_ref()
                .is_some_and(|pair| pair.anchors.saving_hint().is_some())
            {
                return self.guard_paper_queue(cx);
            }
            let Some(pending) = self
                .reading_pair
                .as_mut()
                .and_then(|pair| pair.anchors.paper_pending.take())
            else {
                return false;
            };
            let layout = self
                .reading_pair
                .as_ref()
                .and_then(|pair| pair.anchors.layout.get());
            self.restore_pending_paper_box(
                pending,
                layout,
                pending.start,
                pending.restore_actions,
                cx,
            );
            self.status = Status {
                tone: Tone::PaperCancelled,
                message: "已取消操作".to_string(),
            };
            cx.notify();
            return true;
        }
        if !self.clear_paper_box() {
            return self.guard_paper_queue(cx);
        }
        self.status = Status {
            tone: Tone::PaperCancelled,
            message: "已取消操作".to_string(),
        };
        cx.notify();
        true
    }

    pub(super) fn start_paper_box(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.guard_margin_queue(cx) || self.guard_paper_note("重新框选", cx) {
            return;
        }
        if self.paper_queue().is_some_and(|queue| {
            queue.failed_head().is_some() || (queue.full() && self.paper_draft_ready())
        }) {
            self.guard_paper_queue(cx);
            return;
        }
        let preserve_ready_draft = self.paper_draft_ready();
        let _restore_actions = preserve_ready_draft && self.inline_actions_open();
        if self
            .reading_pair
            .as_ref()
            .is_some_and(|pair| pair.anchors.paper_pending.is_some())
        {
            return;
        }
        let Some(layout) = self
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.layout.get())
            .filter(|layout| layout.visible.contains(&event.position))
        else {
            return;
        };
        if self.pdf_text_mode() {
            if !self.paper_gesture_active() && !self.pair_menu_open() {
                if self.begin_adjustment(layout, event.position, window, cx) {
                    cx.stop_propagation();
                } else if event.modifiers.alt
                    && self.paper_block_at(layout, event.position).is_some()
                    && self.begin_frame_move(layout, event.position, window, cx)
                {
                    cx.stop_propagation();
                }
            }
            return;
        }
        if self.pdf_wire_mode() {
            if self.begin_adjustment(layout, event.position, window, cx) {
                cx.stop_propagation();
                return;
            }
            if self
                .reading_pair
                .as_ref()
                .is_some_and(|pair| pair.anchors.blocks.busy())
            {
                return;
            }
            if !self.paper_gesture_active()
                && self.paper_block_at(layout, event.position).is_some()
                && self.begin_frame_move(layout, event.position, window, cx)
            {
                cx.stop_propagation();
            }
            return;
        }
        if let Some(pair) = &mut self.reading_pair {
            pair.anchors.blocks.cancel_quick_link();
        }
        if self
            .reading_pair
            .as_ref()
            .is_some_and(|pair| pair.anchors.blocks.busy())
        {
            return;
        }
        if self.begin_adjustment(layout, event.position, window, cx) {
            cx.stop_propagation();
            return;
        }
        let preserve_ready_draft = self.paper_draft_ready();
        let inside = self.paper_block_at(layout, event.position);
        if inside.is_some() && !event.modifiers.alt {
            if self.begin_frame_move(layout, event.position, window, cx) {
                cx.stop_propagation();
            }
            return;
        }
        if let Some(id) = &inside {
            let hint = self.session.as_ref().and_then(|session| {
                let regions = &session.registry().file.regions;
                let region = regions.iter().find(|region| &region.id == id)?;
                Some(
                    match region
                        .parent_id
                        .as_deref()
                        .and_then(|parent| regions.iter().find(|region| region.id == parent))
                    {
                        Some(parent) => format!(
                            "在「{}」上拖动整框 · 按住 Alt 新建子框（上级：{}）",
                            region.label, parent.label
                        ),
                        None => format!("在「{}」上拖动整框 · 按住 Alt 新建子框", region.label),
                    },
                )
            });
            if let Some(hint) = hint {
                self.status = Status {
                    tone: Tone::Info,
                    message: hint,
                };
            }
            cx.notify();
        }
        let restore_actions = preserve_ready_draft && self.inline_actions_open();
        if self
            .reading_pair
            .as_ref()
            .is_some_and(|pair| pair.anchors.paper_pending.is_some())
        {
            return;
        }
        let Some(pair) = &mut self.reading_pair else {
            return;
        };
        let start = layout.normalized(event.position);
        let draft = Draft {
            start,
            end: start,
            dragging: true,
            parameter: false,
        };
        if preserve_ready_draft {
            let previous = pair.anchors.draft.unwrap_or(draft);
            pair.anchors.draft = Some(previous);
            pair.anchors.paper_pending = Some(PaperPending {
                start: event.position,
                previous,
                activated: false,
                restore_actions,
            });
        } else {
            pair.anchors.paper_pending = None;
            pair.anchors.draft = Some(draft);
        }
        self.status.clear_paper_cancellation();
        window.focus(&self.root_focus, cx);
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn move_paper_box(
        &mut self,
        event: &gpui::MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pdf_text_mode() {
            return;
        }
        let pending = self.reading_pair.as_ref().and_then(|pair| {
            let layout = pair.anchors.layout.get()?;
            pair.anchors.paper_pending.map(|pending| (pending, layout))
        });
        if let Some((pending, layout)) = pending {
            if event.pressed_button != Some(MouseButton::Left) {
                self.restore_pending_paper_box(
                    pending,
                    Some(layout),
                    event.position,
                    pending.activated && pending.restore_actions,
                    cx,
                );
                return;
            }
            let Some(pair) = &mut self.reading_pair else {
                return;
            };
            if !pending.activated {
                if !paper_drag_started(pending.start, event.position) {
                    return;
                }
                pair.anchors.paper_pending = Some(PaperPending {
                    activated: true,
                    ..pending
                });
                pair.anchors.draft = Some(Draft {
                    start: layout.normalized(pending.start),
                    end: layout.normalized(event.position),
                    dragging: true,
                    parameter: false,
                });
            } else if let Some(draft) = pair.anchors.draft.as_mut().filter(|draft| draft.dragging) {
                draft.end = layout.normalized(event.position);
            }
            cx.notify();
            return;
        }
        let Some(pair) = &mut self.reading_pair else {
            return;
        };
        let Some(layout) = pair.anchors.layout.get() else {
            return;
        };
        let Some(draft) = pair.anchors.draft.as_mut().filter(|draft| draft.dragging) else {
            return;
        };
        if event.pressed_button == Some(MouseButton::Left) {
            draft.end = layout.normalized(event.position);
        } else {
            pair.anchors.draft = None;
        }
        cx.notify();
    }

    pub(super) fn finish_paper_box(
        &mut self,
        event: &gpui::MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pdf_text_mode() {
            return;
        }
        if self
            .reading_pair
            .as_ref()
            .is_some_and(|pair| pair.anchors.paper_pending.is_some())
        {
            self.finish_pending_paper_box(event, window, cx);
            return;
        }
        let Some(pair) = &mut self.reading_pair else {
            return;
        };
        let Some(draft) = pair.anchors.draft.as_mut().filter(|draft| draft.dragging) else {
            return;
        };
        let Some(layout) = pair.anchors.layout.get() else {
            return;
        };
        draft.end = layout.normalized(event.position);
        draft.dragging = false;
        let bounds = layout.rect(draft.start, draft.end);
        if bounds.size.width < px(4.) || bounds.size.height < px(4.) {
            pair.anchors.draft = None;
            if self.guard_paper_queue(cx) {
                return;
            }
            if let Some(id) = self.paper_block_at(layout, event.position) {
                self.activate_block_port(&id, true, event.position, false, cx);
            } else {
                self.clear_block_selection(cx);
            }
            cx.notify();
            return;
        }
        self.show_draft_actions(bounds, event.position, false, cx);
        cx.notify();
        window.defer(cx, |window, cx| window.draw(cx).clear(cx));
    }

    fn finish_pending_paper_box(
        &mut self,
        event: &gpui::MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pending) = self
            .reading_pair
            .as_mut()
            .and_then(|pair| pair.anchors.paper_pending.take())
        else {
            return;
        };
        let layout = self
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.layout.get());
        let started = pending.activated || paper_drag_started(pending.start, event.position);
        if !started {
            if self.inline_actions_open() {
                self.close_inline_actions(window, cx);
            }
            self.restore_pending_paper_box(pending, layout, event.position, false, cx);
            return;
        }
        let Some(layout) = layout else {
            self.restore_pending_paper_box(pending, None, event.position, false, cx);
            return;
        };
        let start = layout.normalized(pending.start);
        let end = layout.normalized(event.position);
        let bounds = layout.rect(start, end);
        if bounds.size.width < px(PAPER_DRAG_SLOP) || bounds.size.height < px(PAPER_DRAG_SLOP) {
            self.restore_pending_paper_box(
                pending,
                Some(layout),
                event.position,
                pending.restore_actions,
                cx,
            );
            return;
        }
        if let Some(pair) = &mut self.reading_pair {
            pair.anchors.draft = Some(Draft {
                start,
                end,
                dragging: false,
                parameter: false,
            });
        }
        self.show_draft_actions(bounds, event.position, false, cx);
        cx.notify();
        window.defer(cx, |window, cx| window.draw(cx).clear(cx));
    }

    fn restore_pending_paper_box(
        &mut self,
        pending: PaperPending,
        layout: Option<PageLayout>,
        position: Point<Pixels>,
        restore_actions: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(pair) = &mut self.reading_pair {
            pair.anchors.paper_pending = None;
            pair.anchors.draft = Some(pending.previous);
        }
        if restore_actions && !self.inline_actions_open() {
            if let Some(layout) = layout {
                let frame = layout.rect(pending.previous.start, pending.previous.end);
                self.show_draft_actions(frame, position, false, cx);
            }
        }
        cx.notify();
    }

    fn draft_source(&self) -> String {
        if self.editor.as_ref().is_some_and(EditorDocument::dirty) {
            "请先保存源码".into()
        } else if self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.selection().start != editor.selection().end)
        {
            "代码选区".into()
        } else if let Some(position) = self.editor_cursor_position() {
            format!("第 {} 行", position.line + 1)
        } else {
            "请选中右侧代码".into()
        }
    }
}

const HINT_MAX: f32 = 50. * crate::app::design::tokens::GRID;

impl HeronApp {
    pub(in crate::app) fn pair_context(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.document.as_ref()?;
        let mut row = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(crate::app::design::tokens::GRID))
            .whitespace_nowrap()
            .text_color(rgb(crate::app::design::tokens::MUTED))
            .text_size(px(crate::app::design::tokens::CAPTION))
            .debug_selector(|| "desk-context-tools".into());
        if let Some(prompt) = self.wire_command_prompt(cx) {
            return Some(row.child(prompt).into_any_element());
        }
        if let Some(prompt) = self.margin_queue_controls(cx) {
            return Some(row.child(prompt).into_any_element());
        }
        let queue = self.paper_queue();
        let mut hint: Option<String> = None;
        if let Some((queue, head)) = queue.and_then(|queue| Some((queue, queue.failed_head()?))) {
            let retry = head.clone();
            let discard = head.clone();
            row = row
                .child(
                    button(
                        "重试",
                        "desk-paper-retry",
                        move |app, _, cx| app.retry_paper_block(&retry, cx),
                        cx,
                    )
                    .w(px(13. * crate::app::design::tokens::GRID)),
                )
                .child(
                    button(
                        "放弃红框",
                        "desk-paper-discard",
                        move |app, _, cx| app.discard_paper_block(&discard, cx),
                        cx,
                    )
                    .w(px(20. * crate::app::design::tokens::GRID)),
                );
            hint = Some(queue.hint());
        } else if let Some(edit) = self
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.adjustment.as_ref())
        {
            hint = Some(edit.hint().to_string());
        } else if let Some(text) = self
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.blocks.hint())
        {
            hint = Some(text.to_owned());
        } else if self.picking_parameter() {
            row = row.child(
                button(
                    "取消配对",
                    "desk-cancel",
                    |app, _, cx| {
                        app.cancel_paper_box(cx);
                    },
                    cx,
                )
                .w(px(18. * crate::app::design::tokens::GRID)),
            );
            hint = Some("点右侧变量完成配对 · Esc 取消".to_string());
        } else if self.paper_draft_ready() && !self.inline_actions_open() {
            if self.draft_shortcuts().is_some() {
                hint = Some(queue.map_or_else(|| self.draft_source(), blocks::PaperQueue::hint));
            }
            row = row
                .debug_selector(|| "desk-draft-fallback".into())
                .child(
                    button(
                        "关联代码",
                        "desk-connect",
                        |app, _, cx| app.connect_paper_box(cx),
                        cx,
                    )
                    .w(px(14. * crate::app::design::tokens::GRID))
                    .bg(rgb(crate::app::design::tokens::ACCENT_SOFT))
                    .text_color(rgb(crate::app::design::tokens::ACCENT)),
                )
                .child(
                    button(
                        "绑定参数",
                        "desk-parameter",
                        |app, _, cx| app.begin_parameter(cx),
                        cx,
                    )
                    .w(px(14. * crate::app::design::tokens::GRID)),
                )
                .child(
                    button(
                        "保留为块",
                        "desk-paper-block",
                        |app, _, cx| app.save_pdf_block(cx),
                        cx,
                    )
                    .w(px(14. * crate::app::design::tokens::GRID)),
                )
                .child(
                    button(
                        "取消",
                        "desk-cancel",
                        |app, _, cx| {
                            app.cancel_paper_box(cx);
                        },
                        cx,
                    )
                    .w(px(8. * crate::app::design::tokens::GRID)),
                );
            hint = hint.or_else(|| Some(self.draft_source()));
        } else if self.pdf_text_mode() {
            hint = Some(self.pdf_text.hint().to_owned());
        } else if let Some(queue) = queue {
            hint = Some(queue.hint());
        } else {
            if self
                .document
                .as_ref()
                .and_then(|document| document.pdf.as_ref())
                .is_some_and(|pdf| pdf.linked_page.is_some_and(|page| page != pdf.current_page))
            {
                row = row.child(
                    button(
                        "返回关联",
                        "desk-revisit",
                        |app, _, cx| app.revisit_paper_link(cx),
                        cx,
                    )
                    .w(px(12. * crate::app::design::tokens::GRID)),
                );
            } else if self.selected_actions_available() {
                row = row.child(
                    button("操作", "desk-actions", Self::open_selected_actions, cx)
                        .w(px(8. * crate::app::design::tokens::GRID))
                        .with_focus_handle(self.actions_focus.clone())
                        .aria_label("打开所选关联或原文框的操作菜单")
                        .bg(rgb(crate::app::design::tokens::ACCENT_SOFT))
                        .text_color(rgb(crate::app::design::tokens::ACCENT)),
                );
            }
            row = row.children(self.render_checkpoint_resume(cx));
            hint =
                self.selected_margin_fallback().or_else(|| {
                    if self.pdf_wire_mode() {
                        if self.selected_link.is_some() {
                            Some("拖动圆点连线或移动位置 · 同点重拖断开 · Esc 退出".to_string())
                        } else {
                            Some("拖动圆点连线或移动位置 · Esc 退出".to_string())
                        }
                    } else if self.selected_link.as_deref().is_some_and(|id| {
                        self.checkpoint_needs_review(id) || self.stale_parameter(id)
                    }) {
                        Some("源码位置待核对".to_string())
                    } else {
                        self.selected_link
                            .as_deref()
                            .and_then(|id| self.parameter_mark(id))
                            .map(|mark| format!("参数 {} · 点击编号定位另一端", mark.number))
                    }
                });
        }
        if let Some(hint) = hint.filter(|hint| !hint.is_empty()) {
            row = row.child(
                div()
                    .id("desk-hint-chip")
                    .debug_selector(|| "desk-hint-chip".into())
                    .flex_none()
                    .min_w(px(0.))
                    .max_w(px(HINT_MAX))
                    .truncate()
                    .text_color(rgb(crate::app::design::tokens::MUTED))
                    .tooltip({
                        let hint = hint.clone();
                        move |_, cx| {
                            cx.new(|_| crate::app::sidebar::NavigationTip(hint.clone()))
                                .into()
                        }
                    })
                    .child(hint),
            );
        }
        Some(row.into_any_element())
    }

    fn selected_actions_available(&self) -> bool {
        (self.selected_link.is_some() || self.selected_region.is_some())
            && !self.inline_actions_open()
            && !self.inspector_owns_actions()
            && !self.pdf_text_mode()
    }

    fn open_selected_actions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.prevent_default();
        window.focus(&self.root_focus, cx);
        let Some(layout) = self
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.layout.get())
        else {
            return;
        };
        let anchor = self
            .selected_link
            .as_deref()
            .and_then(|id| {
                self.page_links()
                    .find(|(_, link, _)| link.id == id)
                    .map(|(area, _, _)| layout.area(area))
            })
            .or_else(|| {
                let region = self.selected_region.as_deref()?;
                self.page_frames()
                    .find(|(_, id, _)| *id == region)
                    .map(|(area, _, _)| layout.area(area))
            })
            .filter(|frame| !frame.intersect(&layout.visible).is_empty());
        let position = anchor
            .map(|frame| frame.center())
            .filter(|center| layout.visible.contains(center))
            .unwrap_or_else(|| layout.visible.center());
        if let Some(id) = self.selected_link.clone() {
            self.show_wire_actions(&id, position, cx);
            return;
        }
        if let Some(region) = self.selected_region.clone() {
            self.show_paper_actions(&region, position, cx);
        }
    }
}
