use super::*;

pub(in crate::app) fn canvas_note_selection_quads(
    glyph_positions: &[CanvasNoteGlyphPosition],
    range: Range<usize>,
    bounds: Bounds<Pixels>,
    scroll_y: f32,
) -> Vec<PaintQuad> {
    let mut lines: Vec<(f32, Vec<&CanvasNoteGlyphPosition>)> = Vec::new();
    for position in glyph_positions {
        if let Some((_, line)) = lines
            .iter_mut()
            .find(|(line_y, _)| (*line_y - position.y).abs() < 0.5)
        {
            line.push(position);
        } else {
            lines.push((position.y, vec![position]));
        }
    }
    let mut quads = Vec::new();
    for (line_y, line) in lines {
        let selected = line
            .iter()
            .copied()
            .filter(|position| position.byte >= range.start && position.byte <= range.end)
            .collect::<Vec<_>>();
        let Some(first) = selected.first() else {
            continue;
        };
        let mut left = first.x;
        let mut right = first.x;
        for position in selected.iter().skip(1) {
            left = left.min(position.x);
            right = right.max(position.x);
        }
        if right - left < 4.0 {
            if (right - (f32::from(bounds.size.width) - CANVAS_NOTE_PADDING)).abs() < 0.5 {
                left = (right - 4.0).max(0.0);
            } else {
                right += 4.0;
            }
        }
        let top = bounds.top() + px(line_y - scroll_y);
        let bottom = top + px(CANVAS_NOTE_LINE_HEIGHT);
        quads.push(fill(
            Bounds::from_corners(
                point(bounds.left() + px(left), top),
                point(bounds.left() + px(right), bottom),
            ),
            rgb(ACCENT_SOFT),
        ));
    }
    quads
}

pub(in crate::app) struct CanvasNoteEditorPrepaint {
    pub(in crate::app) lines: Vec<(CanvasPoint, WrappedLine)>,
    pub(in crate::app) cursor: Option<PaintQuad>,
    pub(in crate::app) selection: Vec<PaintQuad>,
    pub(in crate::app) placeholder: Option<WrappedLine>,
    pub(in crate::app) glyph_positions: Vec<CanvasNoteGlyphPosition>,
    pub(in crate::app) scroll_y: f32,
    pub(in crate::app) max_scroll: f32,
}

pub(in crate::app) struct CanvasNoteEditorElement {
    pub(in crate::app) app: Entity<HeronApp>,
}

pub(in crate::app) fn note_placeholder(target: &CanvasNoteTarget) -> &'static str {
    match target {
        CanvasNoteTarget::Sticky { .. } => "写下便签…",
        _ => "写下批注（Ctrl+Enter 保存，Esc 取消）",
    }
}

impl Element for CanvasNoteEditorElement {
    type RequestLayoutState = ();
    type PrepaintState = CanvasNoteEditorPrepaint;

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
        style.size.width = gpui::relative(1.0).into();
        style.size.height = gpui::relative(1.0).into();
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
        let app = self.app.read(cx);
        let Some(edit) = app.canvas.note_edit.as_ref() else {
            return CanvasNoteEditorPrepaint {
                lines: Vec::new(),
                cursor: None,
                selection: Vec::new(),
                placeholder: None,
                glyph_positions: Vec::new(),
                scroll_y: 0.0,
                max_scroll: 0.0,
            };
        };
        let text = edit.text.clone();
        let cursor_byte = app.canvas.note_cursor.min(text.len());
        let selection = app
            .canvas
            .note_anchor
            .map(|anchor| anchor.min(cursor_byte)..anchor.max(cursor_byte))
            .filter(|range| !range.is_empty());
        let run_font = font(ui_font());
        let line_height = px(CANVAS_NOTE_LINE_HEIGHT);
        let font_size = px(tokens::CODE);
        let wrap_width = (bounds.size.width - px(CANVAS_NOTE_PADDING * 2.0)).max(px(60.0));
        let mut lines = Vec::new();
        let mut glyph_positions = Vec::new();
        let mut paragraph_y = CANVAS_NOTE_PADDING;
        let mut paragraph_start = 0usize;
        let paragraphs: Vec<&str> = text.split('\n').collect();
        for paragraph in &paragraphs {
            let paragraph_end = paragraph_start + paragraph.len();
            if paragraph.is_empty() {
                glyph_positions.push(CanvasNoteGlyphPosition {
                    byte: paragraph_start,
                    x: CANVAS_NOTE_PADDING,
                    y: paragraph_y,
                    line_height: CANVAS_NOTE_LINE_HEIGHT,
                });
                paragraph_y += CANVAS_NOTE_LINE_HEIGHT;
            } else {
                let shaped = window
                    .text_system()
                    .shape_text(
                        SharedString::from((*paragraph).to_string()),
                        font_size,
                        &[TextRun {
                            len: paragraph.len(),
                            font: run_font.clone(),
                            color: rgb(TEXT).into(),
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        }],
                        Some(wrap_width),
                        None,
                    )
                    .map(|lines| lines.into_iter().collect::<Vec<_>>())
                    .unwrap_or_default();
                let mut paragraph_lines_height = 0.0f32;
                for wrapped in shaped {
                    let line_origin =
                        CanvasPoint::new(CANVAS_NOTE_PADDING, paragraph_y + paragraph_lines_height);
                    for (byte_in_paragraph, _) in
                        paragraph.char_indices().chain([(paragraph.len(), '\0')])
                    {
                        if let Some(position) =
                            wrapped.position_for_index(byte_in_paragraph, line_height)
                        {
                            glyph_positions.push(CanvasNoteGlyphPosition {
                                byte: paragraph_start + byte_in_paragraph,
                                x: CANVAS_NOTE_PADDING + f32::from(position.x),
                                y: line_origin.y + f32::from(position.y),
                                line_height: CANVAS_NOTE_LINE_HEIGHT,
                            });
                        }
                    }
                    paragraph_lines_height += f32::from(wrapped.size(line_height).height);
                    lines.push((line_origin, wrapped));
                }
                paragraph_y += paragraph_lines_height;
            }
            paragraph_start = paragraph_end + 1;
        }
        glyph_positions.sort_by_key(|position| position.byte);
        if text.is_empty() {
            glyph_positions.clear();
            glyph_positions.push(CanvasNoteGlyphPosition {
                byte: 0,
                x: CANVAS_NOTE_PADDING,
                y: CANVAS_NOTE_PADDING,
                line_height: CANVAS_NOTE_LINE_HEIGHT,
            });
        }
        let placeholder = if text.is_empty() {
            let hint = note_placeholder(&edit.target);
            window
                .text_system()
                .shape_text(
                    SharedString::from(hint),
                    font_size,
                    &[TextRun {
                        len: hint.len(),
                        font: run_font,
                        color: rgb(FAINT).into(),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    }],
                    Some(wrap_width),
                    Some(2),
                )
                .ok()
                .and_then(|lines| lines.into_iter().next())
        } else {
            None
        };
        let content_height = paragraph_y + CANVAS_NOTE_PADDING;
        let viewport_height = (f32::from(bounds.size.height) - NOTE_EDITOR_FOOTER_HEIGHT).max(38.0);
        let max_scroll = (content_height - viewport_height).max(0.0);
        let cursor_position = glyph_positions
            .iter()
            .find(|position| position.byte == cursor_byte)
            .or_else(|| {
                glyph_positions
                    .iter()
                    .rev()
                    .find(|position| position.byte <= cursor_byte)
            })
            .or_else(|| glyph_positions.first());
        let mut scroll_y = app.canvas.note_scroll_y.clamp(0.0, max_scroll);
        if app.canvas.note_follow_cursor {
            if let Some(position) = cursor_position {
                let minimum = position.y - CANVAS_NOTE_PADDING;
                let maximum =
                    position.y + position.line_height - viewport_height + CANVAS_NOTE_PADDING;
                if scroll_y > minimum {
                    scroll_y = minimum;
                }
                if scroll_y < maximum {
                    scroll_y = maximum;
                }
                scroll_y = scroll_y.clamp(0.0, max_scroll);
            }
        }
        let cursor = cursor_position.map(|position| {
            fill(
                Bounds::new(
                    point(
                        bounds.left() + px(position.x),
                        bounds.top() + px(position.y + 1.0 - scroll_y),
                    ),
                    size(px(1.6), px(position.line_height - 2.0)),
                ),
                rgb(ACCENT),
            )
        });
        let selection = selection
            .map(|range| canvas_note_selection_quads(&glyph_positions, range, bounds, scroll_y))
            .unwrap_or_default();
        CanvasNoteEditorPrepaint {
            lines,
            cursor,
            selection,
            placeholder,
            glyph_positions,
            scroll_y,
            max_scroll,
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
        let focus_handle = self.app.read(cx).canvas_focus.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.app.clone()),
            cx,
        );
        let viewport_height = (f32::from(bounds.size.height) - NOTE_EDITOR_FOOTER_HEIGHT).max(38.0);
        let clip = Bounds::new(bounds.origin, size(bounds.size.width, px(viewport_height)));
        let scroll_y = prepaint.scroll_y;
        window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
            for selection in &prepaint.selection {
                window.paint_quad(selection.clone());
            }
            for (origin, line) in &prepaint.lines {
                let paint_y = origin.y - scroll_y;
                let line_height = f32::from(line.size(px(CANVAS_NOTE_LINE_HEIGHT)).height);
                if paint_y + line_height < 0.0 || paint_y > viewport_height {
                    continue;
                }
                let _ = line.paint(
                    point(bounds.left() + px(origin.x), bounds.top() + px(paint_y)),
                    px(CANVAS_NOTE_LINE_HEIGHT),
                    gpui::TextAlign::Left,
                    Some(clip),
                    window,
                    cx,
                );
            }
            if let Some(placeholder) = &prepaint.placeholder {
                let _ = placeholder.paint(
                    point(
                        bounds.left() + px(CANVAS_NOTE_PADDING),
                        bounds.top() + px(CANVAS_NOTE_PADDING),
                    ),
                    px(CANVAS_NOTE_LINE_HEIGHT),
                    gpui::TextAlign::Left,
                    Some(clip),
                    window,
                    cx,
                );
            }
            if focus_handle.is_focused(window) {
                if let Some(cursor) = &prepaint.cursor {
                    window.paint_quad(cursor.clone());
                }
            }
        });
        if prepaint.max_scroll > 0.0 && viewport_height >= 34. {
            let track = Bounds::new(
                point(bounds.right() - px(7.0), bounds.top() + px(6.0)),
                size(px(3.0), px(viewport_height - 12.0)),
            );
            window.paint_quad(fill(track, rgb(tokens::BG)));
            let thumb_height = ((viewport_height - 12.0)
                * ((viewport_height) / (viewport_height + prepaint.max_scroll)))
                .clamp(22.0, viewport_height - 12.0);
            let thumb_y = f32::from(track.origin.y)
                + ((viewport_height - 12.0) - thumb_height) * (scroll_y / prepaint.max_scroll);
            window.paint_quad(fill(
                Bounds::new(
                    point(px(f32::from(track.origin.x)), px(thumb_y)),
                    size(px(3.0), px(thumb_height)),
                ),
                rgb(FAINT),
            ));
        }
        let glyph_positions = prepaint.glyph_positions.clone();
        self.app.update(cx, |app, _| {
            app.canvas.note_last_bounds = Some(bounds);
            app.canvas.note_layout = glyph_positions;
            app.canvas.note_scroll_y = scroll_y;
            app.canvas.note_max_scroll = prepaint.max_scroll;
            app.canvas.note_follow_cursor = false;
        });
    }
}
