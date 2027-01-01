use super::*;

pub(in crate::app) fn header_action(
    label: impl Into<SharedString>,
    selector: &'static str,
    enabled: bool,
    color: u32,
    action: fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>),
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let label = label.into();
    let frame = div()
        .id(selector)
        .debug_selector(move || selector.to_string())
        .flex_none()
        .h(px(controls::INPUT_HEIGHT))
        .px(px(2. * tokens::GRID))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(tokens::CONTROL_RADIUS))
        .text_size(px(tokens::BODY))
        .text_color(rgb(if enabled { color } else { tokens::DISABLED }))
        .child(label);
    if !enabled {
        return frame.into_any_element();
    }
    controls::press_button(
        frame
            .cursor_pointer()
            .hover(|style| style.bg(rgba(tokens::HOVER_RGBA))),
        cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
            cx.stop_propagation();
            action(this, window, cx);
        }),
    )
    .into_any_element()
}

pub(in crate::app) fn writing_field_placeholder(field: WritingField) -> &'static str {
    match field {
        WritingField::NewTitle => "新草稿标题",
        WritingField::ExportTitle => "导出标题（纯 Markdown）",
    }
}

pub(in crate::app) struct WritingInputElement {
    pub(in crate::app) app: Entity<HeronApp>,
    pub(in crate::app) field: WritingField,
}

pub(in crate::app) struct WritingInputPrepaint {
    pub(in crate::app) line: gpui::ShapedLine,
    pub(in crate::app) selection: Option<PaintQuad>,
    pub(in crate::app) cursor: PaintQuad,
    pub(in crate::app) scroll_x: gpui::Pixels,
}

impl Element for WritingInputElement {
    type RequestLayoutState = ();
    type PrepaintState = WritingInputPrepaint;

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
            .writing_field_text(self.field)
            .unwrap_or_default()
            .to_string();
        let placeholder = writing_field_placeholder(self.field);
        let display_text: SharedString = if text.is_empty() {
            placeholder.into()
        } else {
            text.clone().into()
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
            clamp_boundary(&text, app.writing_ui.title_cursor)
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
            app.writing_field_selection_bytes(&text)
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
                            Hsla::from(rgb(tokens::ACCENT)).opacity(0.2),
                        )
                    })
                })
        };
        WritingInputPrepaint {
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
        let focus_handle = self.app.read(cx).writing_focus().clone();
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
        if focus_handle.is_focused(window) {
            window.paint_quad(prepaint.cursor.clone());
        }
        let line = prepaint.line.clone();
        self.app.update(cx, |app, _| {
            app.writing_ui.title_last_layout = Some(line);
            app.writing_ui.title_last_bounds = Some(bounds);
        });
    }
}
