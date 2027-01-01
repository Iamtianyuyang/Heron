//! `mcp.rs` 拆出的配对文本输入框与输入元素。

use super::super::HeronApp;
use super::*;
impl HeronApp {
    pub(crate) fn mcp_field_text(&self, field: McpField) -> Option<&str> {
        match field {
            McpField::Receipt => Some(&self.mcp_ui.receipt),
            McpField::Name => Some(&self.mcp_ui.name),
        }
    }

    pub(crate) fn mcp_field_text_mut(&mut self, field: McpField) -> &mut String {
        match field {
            McpField::Receipt => &mut self.mcp_ui.receipt,
            McpField::Name => &mut self.mcp_ui.name,
        }
    }

    pub(crate) fn mcp_selection_bytes(&self, text: &str) -> Option<Range<usize>> {
        let cursor = clamp_char_boundary(text, self.mcp_ui.field.cursor);
        let anchor = self
            .mcp_ui
            .field
            .anchor
            .map(|anchor| clamp_char_boundary(text, anchor))?;
        (anchor != cursor).then(|| anchor.min(cursor)..anchor.max(cursor))
    }

    /// The field `Tab` cycles through: the receipt line while the panel is
    /// unpaired, the connection name once the fingerprint has been checked.
    pub(crate) fn mcp_text_fields(&self) -> Vec<McpField> {
        if self.mcp_ui.connected.is_some() {
            Vec::new()
        } else if self.mcp_ui.checked.is_some() {
            vec![McpField::Name]
        } else {
            vec![McpField::Receipt]
        }
    }

    pub(crate) fn cycle_mcp_field(
        &mut self,
        direction: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fields = self.mcp_text_fields();
        if fields.is_empty() {
            return;
        }
        let current = self
            .mcp_ui
            .field
            .active
            .and_then(|active| fields.iter().position(|field| *field == active))
            .unwrap_or(0) as isize;
        let next = (current + direction).rem_euclid(fields.len() as isize) as usize;
        self.focus_mcp_field(fields[next], window, cx);
    }

    pub(crate) fn focus_mcp_field(
        &mut self,
        field: McpField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mcp_ui.field.active != Some(field) {
            let length = self.mcp_field_text(field).map_or(0, |text| text.len());
            self.mcp_ui.field.cursor = length;
            self.mcp_ui.field.anchor = None;
            self.mcp_ui.field.marked_range = None;
            self.mcp_ui.field.last_layout = None;
            self.mcp_ui.field.last_bounds = None;
        }
        self.mcp_ui.field.active = Some(field);
        window.focus(&self.mcp_focus, cx);
        window.request_virtual_keyboard();
        window.notify_text_input_changed(&self.mcp_focus);
        window.notify_text_selection_changed(&self.mcp_focus);
        cx.notify();
    }

    pub(crate) fn mcp_text_for_range(
        &self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
    ) -> Option<String> {
        let field = self.mcp_ui.field.active?;
        let text = self.mcp_field_text(field)?;
        let start = clamp_char_boundary(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_char_boundary(text, offset_from_utf16(text, range_utf16.end)).max(start);
        actual_range.replace(offset_to_utf16(text, start)..offset_to_utf16(text, end));
        text.get(start..end).map(str::to_string)
    }

    pub(crate) fn mcp_selection_for_input(&self) -> Option<UTF16Selection> {
        let field = self.mcp_ui.field.active?;
        let text = self.mcp_field_text(field)?;
        let cursor = clamp_char_boundary(text, self.mcp_ui.field.cursor);
        let anchor = self
            .mcp_ui
            .field
            .anchor
            .map(|anchor| clamp_char_boundary(text, anchor))
            .unwrap_or(cursor);
        let (start, end, reversed) = if anchor <= cursor {
            (anchor, cursor, false)
        } else {
            (cursor, anchor, true)
        };
        Some(UTF16Selection {
            range: offset_to_utf16(text, start)..offset_to_utf16(text, end),
            reversed,
        })
    }

    pub(crate) fn mcp_marked_text_range(&self) -> Option<Range<usize>> {
        let field = self.mcp_ui.field.active?;
        let text = self.mcp_field_text(field)?;
        self.mcp_ui.field.marked_range.as_ref().map(|range| {
            let start = clamp_char_boundary(text, range.start);
            let end = clamp_char_boundary(text, range.end).max(start);
            offset_to_utf16(text, start)..offset_to_utf16(text, end)
        })
    }

    pub(crate) fn mcp_unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mcp_ui.field.marked_range.take().is_some() {
            window.notify_text_input_changed(&self.mcp_focus);
            cx.notify();
        }
    }

    pub(crate) fn replace_mcp_range(
        &mut self,
        start: usize,
        end: usize,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.mcp_ui.field.active else {
            return;
        };
        let current = self.mcp_field_text(field).unwrap_or_default().to_string();
        let start = clamp_char_boundary(&current, start.min(current.len()));
        let end = clamp_char_boundary(&current, end.min(current.len())).max(start);
        let replacement = sanitize_single_line(replacement);
        self.mcp_field_text_mut(field)
            .replace_range(start..end, &replacement);
        self.mcp_ui.field.cursor = start + replacement.len();
        self.mcp_ui.field.anchor = None;
        self.mcp_ui.field.marked_range = None;
        self.mcp_ui.error = None;
        window.notify_text_input_changed(&self.mcp_focus);
        window.notify_text_selection_changed(&self.mcp_focus);
        cx.notify();
    }

    pub(crate) fn mcp_replace_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.mcp_ui.field.active else {
            return;
        };
        let Some(text) = self.mcp_field_text(field).map(str::to_string) else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_char_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_char_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.mcp_ui.field.marked_range.take() {
            (
                clamp_char_boundary(&text, marked.start),
                clamp_char_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.mcp_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_char_boundary(&text, self.mcp_ui.field.cursor);
            (cursor, cursor)
        };
        self.replace_mcp_range(start, end.max(start), new_text, window, cx);
    }

    pub(crate) fn mcp_replace_and_mark_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.mcp_ui.field.active else {
            return;
        };
        let Some(text) = self.mcp_field_text(field).map(str::to_string) else {
            return;
        };
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_char_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_char_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.mcp_ui.field.marked_range.take() {
            (
                clamp_char_boundary(&text, marked.start),
                clamp_char_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.mcp_selection_bytes(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_char_boundary(&text, self.mcp_ui.field.cursor);
            (cursor, cursor)
        };
        let sanitized = sanitize_single_line(new_text);
        self.replace_mcp_range(start, end.max(start), &sanitized, window, cx);
        if !sanitized.is_empty() {
            self.mcp_ui.field.marked_range = Some(start..start + sanitized.len());
            if let Some(selected) = new_selected_range_utf16 {
                let relative_start = offset_from_utf16(&sanitized, selected.start);
                let relative_end = offset_from_utf16(&sanitized, selected.end).max(relative_start);
                self.mcp_ui.field.anchor = Some(start + relative_start);
                self.mcp_ui.field.cursor = start + relative_end;
            }
            window.notify_text_input_changed(&self.mcp_focus);
            window.notify_text_selection_changed(&self.mcp_focus);
            cx.notify();
        }
    }

    pub(crate) fn mcp_bounds_for_range(
        &self,
        range_utf16: Range<usize>,
        bounds: Bounds<gpui::Pixels>,
    ) -> Option<Bounds<gpui::Pixels>> {
        let field = self.mcp_ui.field.active?;
        let text = self.mcp_field_text(field)?;
        let line = self.mcp_ui.field.last_layout.as_ref()?;
        let display = sanitize_single_line(text);
        if line.text.as_ref() != display.as_str() {
            return None;
        }
        let start = clamp_char_boundary(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_char_boundary(text, offset_from_utf16(text, range_utf16.end));
        Some(Bounds::from_corners(
            point(bounds.left() + line.x_for_index(start), bounds.top()),
            point(bounds.left() + line.x_for_index(end), bounds.bottom()),
        ))
    }

    pub(crate) fn mcp_character_index_for_point(
        &self,
        point: gpui::Point<gpui::Pixels>,
    ) -> Option<usize> {
        let field = self.mcp_ui.field.active?;
        let text = self.mcp_field_text(field)?;
        let line = self.mcp_ui.field.last_layout.as_ref()?;
        let bounds = self.mcp_ui.field.last_bounds?;
        let point = bounds.localize(&point)?;
        let display = sanitize_single_line(text);
        if line.text.as_ref() != display.as_str() {
            return None;
        }
        let utf8_index = clamp_char_boundary(text, line.closest_index_for_x(point.x));
        Some(offset_to_utf16(text, utf8_index))
    }

    pub(crate) fn mcp_text_length_utf16(&self) -> usize {
        self.mcp_ui
            .field
            .active
            .and_then(|field| self.mcp_field_text(field))
            .map_or(0, |text| text.encode_utf16().count())
    }

    pub(crate) fn mcp_set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.mcp_ui.field.active else {
            return;
        };
        let Some(text) = self.mcp_field_text(field).map(str::to_string) else {
            return;
        };
        let start = clamp_char_boundary(&text, offset_from_utf16(&text, range_utf16.start));
        let end = clamp_char_boundary(&text, offset_from_utf16(&text, range_utf16.end));
        self.mcp_ui.field.cursor = end;
        self.mcp_ui.field.anchor = (start != end).then_some(start);
        window.notify_text_selection_changed(&self.mcp_focus);
        cx.notify();
    }

    pub(crate) fn mcp_accepts_text_input(&self) -> bool {
        self.mcp_ui.open && self.mcp_ui.field.active.is_some()
    }

    pub(crate) fn move_mcp_cursor(
        &mut self,
        target: usize,
        extend_selection: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.mcp_ui.field.active else {
            return;
        };
        let Some(text) = self.mcp_field_text(field).map(str::to_string) else {
            return;
        };
        let new_cursor = clamp_char_boundary(&text, target);
        if extend_selection {
            if self.mcp_ui.field.anchor.is_none() {
                self.mcp_ui.field.anchor =
                    Some(clamp_char_boundary(&text, self.mcp_ui.field.cursor));
            }
        } else {
            self.mcp_ui.field.anchor = None;
        }
        self.mcp_ui.field.cursor = new_cursor;
        self.mcp_ui.field.marked_range = None;
        window.notify_text_selection_changed(&self.mcp_focus);
        cx.notify();
    }

    pub(crate) fn on_mcp_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mcp_ui.field.active.is_none() || self.mcp_ui.field.marked_range.is_some() {
            return;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        let secondary = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if secondary && key == "a" {
            let Some(text) = self
                .mcp_ui
                .field
                .active
                .and_then(|field| self.mcp_field_text(field))
                .map(str::to_string)
            else {
                return;
            };
            self.mcp_ui.field.anchor = Some(0);
            self.mcp_ui.field.cursor = text.len();
            self.mcp_ui.field.marked_range = None;
            window.notify_text_selection_changed(&self.mcp_focus);
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if secondary && matches!(key.as_str(), "c" | "x" | "v") {
            let Some(text) = self
                .mcp_ui
                .field
                .active
                .and_then(|field| self.mcp_field_text(field))
                .map(str::to_string)
            else {
                return;
            };
            let selection = self.mcp_selection_bytes(&text);
            match key.as_str() {
                "c" => {
                    if let Some(range) = selection {
                        if let Some(selected) = text.get(range) {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                selected.to_string(),
                            ));
                        }
                    }
                }
                "x" => {
                    if let Some(range) = selection {
                        self.replace_mcp_range(range.start, range.end, "", window, cx);
                    }
                }
                "v" => {
                    if let Some(pasted) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        let (start, end) = selection.map_or_else(
                            || {
                                let cursor = clamp_char_boundary(&text, self.mcp_ui.field.cursor);
                                (cursor, cursor)
                            },
                            |range| (range.start, range.end),
                        );
                        self.replace_mcp_range(start, end, &pasted, window, cx);
                    }
                }
                _ => {}
            }
            cx.stop_propagation();
            return;
        }
        let Some(text) = self
            .mcp_ui
            .field
            .active
            .and_then(|field| self.mcp_field_text(field))
            .map(str::to_string)
        else {
            return;
        };
        let cursor = clamp_char_boundary(&text, self.mcp_ui.field.cursor);
        let selection = self.mcp_selection_bytes(&text);
        let extend = modifiers.shift;
        match key.as_str() {
            "escape" | "enter" => {
                self.mcp_ui.field.clear_input_focus();
                window.focus(&self.root_focus, cx);
                cx.notify();
            }
            "tab" => self.cycle_mcp_field(if modifiers.shift { -1 } else { 1 }, window, cx),
            "left" => {
                let target = selection.map_or_else(
                    || previous_char_boundary(&text, cursor),
                    |range| range.start,
                );
                self.move_mcp_cursor(target, extend, window, cx);
            }
            "right" => {
                let target =
                    selection.map_or_else(|| next_char_boundary(&text, cursor), |range| range.end);
                self.move_mcp_cursor(target, extend, window, cx);
            }
            "home" => self.move_mcp_cursor(0, extend, window, cx),
            "end" => self.move_mcp_cursor(text.len(), extend, window, cx),
            "backspace" => {
                if let Some(range) = selection {
                    self.replace_mcp_range(range.start, range.end, "", window, cx);
                } else if cursor > 0 {
                    let previous = previous_char_boundary(&text, cursor);
                    self.replace_mcp_range(previous, cursor, "", window, cx);
                }
            }
            "delete" => {
                if let Some(range) = selection {
                    self.replace_mcp_range(range.start, range.end, "", window, cx);
                } else if cursor < text.len() {
                    let next = next_char_boundary(&text, cursor);
                    self.replace_mcp_range(cursor, next, "", window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(crate) fn render_mcp_input(
        &self,
        field: McpField,
        selector: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.mcp_ui.field.active == Some(field);
        let value = self.mcp_field_text(field).unwrap_or_default().to_string();
        let placeholder = mcp_field_placeholder(field);
        let listener = cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.focus_mcp_field(field, window, cx);
        });
        let id_selector = selector.clone();
        let debug_selector = selector;
        let mut input = div()
            .id(id_selector)
            .debug_selector(move || debug_selector.clone())
            .h(px(28.))
            .w_full()
            .px_2()
            .flex()
            .items_center()
            .rounded(px(tokens::CONTROL_RADIUS))
            .border_1()
            .border_color(if active {
                rgb(tokens::ACCENT)
            } else {
                rgba(tokens::BORDER_RGBA)
            })
            .bg(rgb(tokens::PANEL))
            .text_size(px(tokens::BODY))
            .text_color(rgb(tokens::TEXT))
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(MouseButton::Left, listener);
        if active {
            input = input
                .track_focus(&self.mcp_focus)
                .on_key_down(cx.listener(Self::on_mcp_key_down))
                .child(McpInputElement {
                    app: cx.entity(),
                    field,
                });
        } else if value.is_empty() {
            input = input.child(
                div()
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::DISABLED))
                    .child(placeholder),
            );
        } else {
            input = input.child(
                div()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .truncate()
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::TEXT))
                    .child(sanitize_single_line(&value)),
            );
        }
        input.into_any_element()
    }
}

pub(crate) struct McpInputElement {
    pub(crate) app: Entity<HeronApp>,
    pub(crate) field: McpField,
}

pub(crate) struct McpInputPrepaint {
    pub(crate) line: ShapedLine,
    pub(crate) selection: Option<PaintQuad>,
    pub(crate) cursor: PaintQuad,
    pub(crate) scroll_x: gpui::Pixels,
}

impl Element for McpInputElement {
    type RequestLayoutState = ();
    type PrepaintState = McpInputPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        // 这四个文件按归位表判在应用层，等到拆出视图代码时再共用 design::layout。
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().max(px(22.)).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Self::PrepaintState {
        let app = self.app.read(cx);
        let style = window.text_style();
        let text = app
            .mcp_field_text(self.field)
            .unwrap_or_default()
            .to_string();
        let placeholder = mcp_field_placeholder(self.field);
        let display_text: SharedString = if text.is_empty() {
            placeholder.into()
        } else {
            sanitize_single_line(&text).into()
        };
        let display_color = if text.is_empty() {
            rgb(tokens::DISABLED).into()
        } else {
            style.color
        };
        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: display_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let font_pixels = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_pixels, &[run], None);
        let cursor_index = if text.is_empty() {
            0
        } else {
            clamp_char_boundary(&text, app.mcp_ui.field.cursor)
        };
        let cursor_x = line.x_for_index(cursor_index);
        let max_visible_x = (bounds.size.width - px(12.)).max(px(0.));
        let scroll_x = if cursor_x > max_visible_x {
            cursor_x - max_visible_x
        } else {
            px(0.)
        };
        let visible_cursor_x = (cursor_x - scroll_x).max(px(0.));
        let cursor = fill(
            Bounds::new(
                point(bounds.left() + visible_cursor_x, bounds.top() + px(2.)),
                size(px(1.5), bounds.size.height - px(4.)),
            ),
            rgb(tokens::ACCENT),
        );
        let selection = if text.is_empty() {
            None
        } else {
            app.mcp_selection_bytes(&text)
                .filter(|range| range.end > range.start)
                .and_then(|range| {
                    let start_x = (line.x_for_index(range.start) - scroll_x).max(px(0.));
                    let end_x = (line.x_for_index(range.end) - scroll_x).max(start_x);
                    (end_x > start_x).then(|| {
                        fill(
                            Bounds::from_corners(
                                point(bounds.left() + start_x, bounds.top() + px(2.)),
                                point(bounds.left() + end_x, bounds.bottom() - px(2.)),
                            ),
                            rgba((tokens::ACCENT << 8) | 51),
                        )
                    })
                })
        };
        McpInputPrepaint {
            line,
            selection,
            cursor,
            scroll_x,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let focus_handle = self.app.read(cx).mcp_focus.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.app.clone()),
            cx,
        );
        if let Some(selection) = &prepaint.selection {
            window.paint_quad(selection.clone());
        }
        prepaint
            .line
            .paint(
                point(bounds.left() - prepaint.scroll_x, bounds.top()),
                bounds.size.height,
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            )
            .ok();
        let focused = focus_handle.is_focused(window);
        if focused {
            window.paint_quad(prepaint.cursor.clone());
        }
        let line = prepaint.line.clone();
        self.app.update(cx, |app, _| {
            app.mcp_ui.field.last_layout = Some(line);
            app.mcp_ui.field.last_bounds = Some(bounds);
            if !focused && app.mcp_ui.field.marked_range.is_some() {
                app.mcp_ui.field.marked_range = None;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::method_label;

    #[test]
    pub(crate) fn every_method_has_its_own_readable_label() {
        assert_eq!(method_label("keyword"), "关键词检索");
        assert_eq!(method_label("related"), "关联检索");
        assert_eq!(method_label("semantic"), "语义检索");
        // Lead decision: the selection card must not fall back to a library label.
        assert_eq!(method_label("current_selection"), "当前框选读取");
        assert_ne!(method_label("current_selection"), method_label("keyword"));
        assert_ne!(method_label("current_selection"), "资料检索");
        assert_eq!(method_label("something-else"), "资料检索");
    }
}
