use super::*;

pub(in crate::app) fn outline_empty_state(
    selector: &'static str,
    title: &str,
    detail: Option<&str>,
) -> AnyElement {
    let mut empty = div()
        .id(selector)
        .debug_selector(move || selector.to_string())
        .px(px(13.))
        .py(px(19.))
        .flex()
        .flex_col()
        .gap(px(5.))
        .child(
            div()
                .text_size(px(tokens::CAPTION))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(TEXT))
                .child(title.to_string()),
        );
    if let Some(detail) = detail {
        empty = empty.child(
            div()
                .max_w(px(260.))
                .whitespace_normal()
                .text_size(px(tokens::CAPTION))
                .line_height(px(17.85))
                .text_color(rgb(MUTED))
                .child(detail.to_string()),
        );
    }
    empty.into_any_element()
}

pub(in crate::app) fn symbol_visuals(kind: CodeSymbolKind) -> &'static str {
    match kind {
        CodeSymbolKind::Class
        | CodeSymbolKind::Struct
        | CodeSymbolKind::Interface
        | CodeSymbolKind::Trait => "C",
        CodeSymbolKind::Enum => "E",
        CodeSymbolKind::Type => "T",
        CodeSymbolKind::Constant | CodeSymbolKind::Macro => "K",
        CodeSymbolKind::Variable => "V",
        CodeSymbolKind::Method => "M",
        CodeSymbolKind::Function => "ƒ",
    }
}

pub(in crate::app) fn single_line_display(text: &str) -> String {
    sanitize_single_line(text)
}

pub(in crate::app) struct OutlineFilterInputElement {
    pub(in crate::app) app: Entity<HeronApp>,
}

pub(in crate::app) struct OutlineFilterInputPrepaint {
    pub(in crate::app) line: ShapedLine,
    pub(in crate::app) selection: Option<PaintQuad>,
    pub(in crate::app) cursor: PaintQuad,
    pub(in crate::app) scroll_x: gpui::Pixels,
}

impl Element for OutlineFilterInputElement {
    type RequestLayoutState = ();
    type PrepaintState = OutlineFilterInputPrepaint;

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
        (
            crate::app::design::layout::single_line_row(window, px(20.), cx),
            (),
        )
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
        let text = app.code_outline.filter.clone();
        let display_text: SharedString = if text.is_empty() {
            OUTLINE_FILTER_PLACEHOLDER.into()
        } else {
            single_line_display(&text).into()
        };
        let display_color = if text.is_empty() {
            rgb(FAINT).into()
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
            clamp_boundary(&text, app.code_outline.cursor)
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
            rgb(ACCENT),
        );
        let selection = if text.is_empty() {
            None
        } else {
            app.outline_selection_bytes_for(&text)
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
                            rgb(ACCENT_SOFT),
                        )
                    })
                })
        };
        OutlineFilterInputPrepaint {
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
        let focus_handle = self.app.read(cx).outline_focus.clone();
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
            app.code_outline.last_layout = Some(line);
            app.code_outline.last_bounds = Some(bounds);
            if !focused && app.code_outline.marked_range.is_some() {
                app.code_outline.marked_range = None;
            }
        });
    }
}
