//! `app.rs` 拆出的编辑器文本元素。

use super::*;

pub(crate) struct EditorTextElement {
    pub(super) app: Entity<HeronApp>,
    pub(super) line_count: usize,
}

pub(crate) struct EditorLinePaint {
    pub(super) index: usize,
    pub(super) top: Pixels,
    pub(super) indent: Pixels,
    pub(super) number: ShapedLine,
    pub(super) layout: ShapedLine,
    pub(super) row_background: Option<PaintQuad>,
    pub(super) selection: Option<PaintQuad>,
    pub(super) guides: editor::Guides,
}

pub(crate) struct EditorTextPrepaint {
    pub(super) lines: Vec<EditorLinePaint>,
    pub(super) cursor: Option<PaintQuad>,
    pub(super) input_bounds: Option<Bounds<Pixels>>,
}

pub(crate) enum EditorFrame {
    Live(EditorTextPrepaint),
    Cached(AnyElement),
}

impl Element for EditorTextElement {
    type RequestLayoutState = ();
    type PrepaintState = EditorFrame;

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
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let app = self.app.read(cx);
        let rows = app.editor_wrap.row_count(self.line_count);
        style.size.height = app.source_content_height(rows).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Self::PrepaintState {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let layer = self.app.update(cx, |app, cx| {
            app.refresh_editor_wrap(bounds.size.width, style.font(), font_size, cx);
            app.frame_editor_cache()?.layer(app, window, font_size, cx)
        });
        if let Some(mut layer) = layer {
            layer.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
            self.app.read(cx).record_sticky_source(bounds, window);
            EditorFrame::Cached(layer)
        } else {
            EditorFrame::Live(Self::prepare_lines(&self.app, bounds, window, cx))
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let app = self.app.read(cx);
        let focus_handle = app.editor_focus.clone();
        let input_bounds = match prepaint {
            EditorFrame::Live(lines) => lines.input_bounds,
            EditorFrame::Cached(_) => Some(app.editor_scroll.bounds()),
        };
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(input_bounds.unwrap_or(bounds), self.app.clone()),
            cx,
        );
        let focused = focus_handle.is_focused(window);
        match prepaint {
            EditorFrame::Cached(layer) => layer.paint(window, cx),
            EditorFrame::Live(lines) => {
                Self::paint_lines(&self.app, bounds, lines, window, cx);
                if focused {
                    if let Some(cursor) = lines.cursor.take() {
                        window.paint_quad(cursor);
                    }
                }
            }
        }
        self.app.update(cx, |app, _| {
            if app.editor_focus_was_active && !focused && app.editor_typing_group {
                app.end_editor_typing_group();
            }
            app.editor_focus_was_active = focused;
            if let Some(input_bounds) = input_bounds {
                app.editor_last_bounds = Some(input_bounds);
            }
        });
    }
}

impl EditorTextElement {
    pub(super) fn prepare_lines(
        entity: &Entity<HeronApp>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> EditorTextPrepaint {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let app = entity.read(cx);
        let Some(editor) = app.editor.as_ref() else {
            return EditorTextPrepaint {
                lines: Vec::new(),
                cursor: None,
                input_bounds: None,
            };
        };
        let line_count = app.editor_wrap.row_count(editor.len_lines());
        let scroll_top = -app.editor_scroll.offset().y;
        let viewport = app.editor_scroll.bounds();
        let viewport_height = if viewport.size.height > px(0.) {
            viewport.size.height
        } else {
            px(520.)
        };
        let pitch = app.editor_wrap.row_height();
        let first =
            (((f32::from(scroll_top) - tokens::CODE_TOP_PAD) / pitch).floor()).max(0.) as usize;
        let visible_count =
            ((f32::from(viewport_height) / pitch).ceil() as usize).saturating_add(2);
        let end = first.saturating_add(visible_count).min(line_count);
        let text_color = style.color;
        let cursor_position = cursor_position_for(editor, app.editor_anchor);
        let cursor_row = app.editor_wrap.row_for(cursor_position);
        let first_line = app
            .editor_wrap
            .row(first)
            .start
            .line
            .min(editor.len_lines());
        let end_line =
            (app.editor_wrap.row(end.saturating_sub(1)).start.line + 1).min(editor.len_lines());
        let guides = editor::Guides::visible(editor, first_line..end_line, cursor_position.line);
        let snapshot = editor.snapshot();
        let mut visible = 0..0;
        let selection = editor.selection();
        let selection_non_empty = selection.start != selection.end;
        let review = app.mcp_preview_source();
        let focused = app.editor_focus.is_focused(window);
        let mut lines = Vec::with_capacity(end.saturating_sub(first));
        let number_font = app.numerals.gutter(style.font());
        let mut cursor = None;
        let mut source = String::new();

        let content_top = if viewport.size.height > px(0.) {
            viewport.top() - scroll_top
        } else {
            bounds.top()
        };
        for index in first..end {
            let line_top = content_top + px(tokens::CODE_TOP_PAD + index as f32 * pitch);
            let row = app.editor_wrap.row(index);
            let code_x = bounds.left() + px(tokens::CODE_GUTTER) + row.indent;
            if index == first || row.start_byte == 0 {
                source = editor.line_text(row.start.line).unwrap_or_default();
            }
            let line_text = row.text(&source);
            let shared_text: SharedString = line_text.to_string().into();
            let run = TextRun {
                len: shared_text.len(),
                font: style.font(),
                color: text_color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let start = snapshot.line_to_byte(row.start.line) + row.start_byte;
            if index == first {
                visible.start = start;
            }
            visible.end = start + shared_text.len();
            let runs = app.editor_syntax.runs(editor.revision(), start, run);
            let layout = window
                .text_system()
                .shape_line(shared_text, font_size, &runs, None);
            let number_text: SharedString = if row.start_byte == 0 {
                format!("{:>4}", row.start.line + 1).into()
            } else {
                "".into()
            };
            let reviewing = review
                .is_some_and(|(start, end)| (start..=end).contains(&(row.start.line as u32 + 1)));
            let number_run = TextRun {
                len: number_text.len(),
                font: number_font.clone(),
                color: rgb(if reviewing { ACCENT } else { tokens::MUTED }).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let number =
                window
                    .text_system()
                    .shape_line(number_text, font_size, &[number_run], None);
            let row_background = (reviewing || (focused && cursor_row == index)).then(|| {
                fill(
                    Bounds::new(
                        point(bounds.left(), line_top),
                        size(bounds.size.width, px(pitch)),
                    ),
                    rgb(if reviewing {
                        ACCENT_SOFT
                    } else {
                        tokens::CURRENT_LINE
                    }),
                )
            });
            let row_end = Position {
                line: row.start.line,
                column: row.start.column + line_text.chars().count(),
            };
            let selection = if selection_non_empty
                && selection.end > row.start
                && (selection.start < row_end
                    || (selection.start == row_end && row.end_byte.is_none()))
            {
                let start_column = selection.start.max(row.start).column - row.start.column;
                let end_column = selection.end.min(row_end).column - row.start.column;
                let start_byte = byte_index_for_column(line_text, start_column);
                let end_byte = byte_index_for_column(line_text, end_column);
                let start_x = code_x + layout.x_for_index(start_byte);
                let mut end_x = code_x + layout.x_for_index(end_byte);
                if end_x <= start_x {
                    end_x = start_x + px(6.);
                }
                Some(fill(
                    Bounds::from_corners(
                        point(start_x, line_top + px(2.)),
                        point(end_x, line_top + px(pitch - 2.)),
                    ),
                    rgba(0x2563EB33),
                ))
            } else {
                None
            };
            if focused && index == cursor_row {
                let byte =
                    byte_index_for_column(line_text, cursor_position.column - row.start.column);
                let x = code_x + layout.x_for_index(byte);
                cursor = Some(fill(
                    Bounds::new(point(x, line_top + px(2.)), size(px(1.5), px(pitch - 4.))),
                    rgb(ACCENT),
                ));
            }
            lines.push(EditorLinePaint {
                index,
                top: line_top,
                indent: row.indent,
                number,
                layout,
                row_background,
                selection,
                guides: guides
                    .get(row.start.line - first_line)
                    .copied()
                    .unwrap_or_default(),
            });
        }
        let input_bounds = if viewport.size.height > px(0.) {
            Some(viewport)
        } else {
            None
        };
        let layouts = lines
            .iter()
            .map(|line| (line.index, line.layout.clone()))
            .collect();
        // Measure the actual numeral runs, including DPI and font changes.
        // A badge must never cover a digit or change how the source wraps.
        let gutter_space = if app.reading_pair.is_some() {
            let width = lines
                .iter()
                .map(|row| {
                    let digits = row.number.text.trim_start();
                    row.number.width()
                        - row.number.x_for_index(row.number.text.len() - digits.len())
                })
                .max()
                .unwrap_or_default();
            (px(tokens::CODE_GUTTER - 10.) - width).max(px(0.))
        } else {
            px(0.)
        };
        entity.update(cx, |app, cx| {
            app.record_badge_gutter(gutter_space);
            app.editor_visible_layouts = layouts;
            app.editor_scroll_offset = scroll_top;
            app.record_sticky_source(bounds, window);
            if let Some(editor) = &app.editor {
                app.editor_syntax.request(editor, visible, cx);
            }
        });
        EditorTextPrepaint {
            lines,
            cursor,
            input_bounds,
        }
    }

    pub(super) fn paint_lines(
        _entity: &Entity<HeronApp>,
        bounds: Bounds<Pixels>,
        prepaint: &EditorTextPrepaint,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let code_x = bounds.left() + px(tokens::CODE_GUTTER);
        let gutter_width = px(tokens::CODE_GUTTER - 10.);
        let scale = window.scale_factor();
        if let Some(viewport) = prepaint.input_bounds {
            let rail = Bounds::new(
                viewport.origin,
                size(px(tokens::CODE_GUTTER), viewport.size.height),
            );
            window.paint_quad(fill(rail, rgb(tokens::CODE_RAIL)));
        }
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let pitch = tokens::source_leading(f32::from(font_size));
        let font = window.text_system().resolve_font(&style.font());
        let space = window.text_system().layout_width(font, font_size, ' ');
        for line in &prepaint.lines {
            let line_top = line.top;
            #[cfg(test)]
            if let Some(input_bounds) = prepaint.input_bounds {
                let expected = input_bounds.top()
                    + _entity.read(cx).editor_scroll.offset().y
                    + px(tokens::CODE_TOP_PAD + line.index as f32 * pitch);
                assert!(
                    (line_top - expected).abs() < px(1.),
                    "glyph row {} painted at {line_top:?} instead of {expected:?}",
                    line.index
                );
            }
            if let Some(background) = &line.row_background {
                window.paint_quad(background.clone());
            }
            line.guides
                .paint(point(code_x, line_top), space, px(pitch), window);
            if let Some(selection) = &line.selection {
                window.paint_quad(selection.clone());
            }
            let number_x =
                tokens::snap_to_pixel(bounds.left() + gutter_width - line.number.width(), scale);
            line.number
                .paint(
                    point(number_x, line_top),
                    px(pitch),
                    gpui::TextAlign::Left,
                    None,
                    window,
                    cx,
                )
                .ok();
            line.layout
                .paint(
                    point(code_x + line.indent, line_top),
                    px(pitch),
                    gpui::TextAlign::Left,
                    None,
                    window,
                    cx,
                )
                .ok();
        }
    }
}
