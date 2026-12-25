use super::*;

impl Reader {
    fn normalized(&self, position: Point<Pixels>) -> Option<NormalizedPoint> {
        let bounds = self.bounds.get().filter(|bounds| !bounds.is_empty())?;
        Some(NormalizedPoint {
            x: (position.x - bounds.left()) / bounds.size.width,
            y: (position.y - bounds.top()) / bounds.size.height,
        })
    }

    pub(super) fn update_drag(&mut self) -> bool {
        let Some(drag) = &mut self.drag else {
            return false;
        };
        let Layer::Ready(text) = &self.layer else {
            if !matches!(self.layer, Layer::Waiting) {
                self.drag = None;
            }
            return false;
        };
        let Some(anchor) = drag.anchor.or_else(|| text.selection_anchor(drag.start)) else {
            self.drag = None;
            return false;
        };
        drag.anchor = Some(anchor);
        let range = (drag.start != drag.end || self.selected.is_some())
            .then(|| text.selection_range(anchor, drag.end))
            .flatten();
        if drag.released {
            self.drag = None;
        }
        let Some(range) = range else { return false };
        if self.selected.as_ref().is_some_and(|(old, _)| *old == range) {
            return false;
        }
        let Some(selection) = text.selection(range.clone()) else {
            return false;
        };
        self.selected = Some((range, selection));
        true
    }

    fn extend(&mut self, position: Point<Pixels>, released: bool) -> bool {
        let Some(drag) = &self.drag else { return false };
        if drag.released {
            return false;
        }
        let Some(end) = self.normalized(position) else {
            return false;
        };
        self.drag = Some(Drag {
            end,
            released,
            ..*drag
        });
        self.update_drag()
    }
}

impl HeronApp {
    pub(super) fn begin_pdf_text(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !event.modifiers.alt && self.hits_frame_adjustment(event.position) {
            return;
        }
        // 无模式：选字降级为修饰键（Alt 拖动）。单栏通读 PDF 时页面没有框选手势，
        // 仍然允许直接拖选文字。
        if !event.modifiers.alt && !self.pdf_text_drag_ready() {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        if self.guard_component_composition(cx)
            || self.pair_menu_open()
            || self.research_copy_open()
        {
            return;
        }
        let reader = &mut self.pdf_text;
        let Some(start) = reader.normalized(event.position) else {
            return;
        };
        reader.clear();
        reader.drag = Some(Drag {
            start,
            end: start,
            anchor: None,
            released: false,
        });
        reader.update_drag();
        if reader.drag.is_some() {
            window.focus(&reader.focus, cx);
        }
        cx.notify();
    }

    pub(super) fn move_pdf_text(
        &mut self,
        event: &gpui::MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.pressed_button != Some(MouseButton::Left) {
            self.pdf_text.drag.take_if(|drag| !drag.released);
        } else if self.pdf_text.extend(event.position, false) {
            cx.notify();
        }
    }

    pub(super) fn finish_pdf_text(
        &mut self,
        event: &gpui::MouseUpEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pdf_text.extend(event.position, true) {
            cx.notify();
        }
    }

    pub(super) fn on_pdf_text_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.pdf_text.focus.is_focused(window)
            || self.selection_target() != self.pdf_text.target
        {
            return;
        }
        let key = &event.keystroke;
        if key.key == "escape" {
            self.pdf_text.clear();
            window.focus(&self.root_focus, cx);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let modifiers = key.modifiers;
        let copy = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if copy && !modifiers.alt && !modifiers.shift && key.key == "c" {
            if let Some((_, selected)) = &self.pdf_text.selected {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(selected.text.clone()));
                cx.stop_propagation();
            }
        }
    }
}
