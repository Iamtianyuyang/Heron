use super::*;

pub(in crate::app) fn build_prepaint(
    bounds: Bounds<Pixels>,
    window: &mut Window,
    app: &HeronApp,
) -> CanvasPrepaint {
    let captured = CanvasBounds::from_bounds(bounds);
    if app.canvas.bounds.replace(captured) != captured
        && (app.canvas.note_edit.is_some() || app.canvas.menu.is_some())
    {
        window.request_animation_frame();
    }
    let viewport = CanvasViewport {
        width: captured.width.round().max(1.0) as u32,
        height: captured.height.round().max(1.0) as u32,
    };
    let scene = app.canvas_scene(viewport);
    let scroll_y = app.canvas.scroll_y.clamp(0.0, scene.max_scroll());
    let visible = CanvasRect::new(0.0, scroll_y, viewport.width as f32, viewport.height as f32);
    let drag = app.canvas.drag.clone();
    let selected_region = app.selected_region.clone();
    let selected_link = app.selected_link.clone();
    let hover = app.canvas.hover.clone();
    let mut texts = Vec::new();

    for region in &scene.regions {
        let rect = preview_rect_for_region(&drag, &region.id, region.rect);
        if !rect.intersects(visible.inset(-18.0)) {
            continue;
        }
        let title = if region.stale {
            format!("{} · {} · PDF 指纹已变化", region.label, region.kind)
        } else {
            format!("{} · {}", region.label, region.kind)
        };
        texts.push(CanvasPaintText {
            origin: CanvasPoint::new(rect.x + 12.0, rect.y + 10.0),
            clip: CanvasRect::new(rect.x + 8.0, rect.y + 6.0, rect.width - 80.0, 20.0),
            lines: shape_canvas_text(
                window,
                ui_font(),
                &title,
                tokens::BODY,
                if region.stale { WARN } else { TEXT },
                rect.width - 98.0,
                1,
                true,
            ),
            line_height: 16.0,
        });
        let summary = if region.summary.trim().is_empty() {
            "点击“编辑摘要”添加批注…".to_string()
        } else {
            region.summary.clone()
        };
        texts.push(CanvasPaintText {
            origin: CanvasPoint::new(rect.x + 12.0, rect.y + 34.0),
            clip: CanvasRect::new(
                rect.x + 8.0,
                rect.y + 30.0,
                rect.width - 16.0,
                (rect.height - 38.0).max(20.0),
            ),
            lines: shape_canvas_text(
                window,
                ui_font(),
                &summary,
                tokens::BODY,
                if region.summary.trim().is_empty() {
                    FAINT
                } else {
                    MUTED
                },
                rect.width - 24.0,
                region.summary_lines,
                false,
            ),
            line_height: 17.0,
        });
    }

    for note in &scene.notes {
        let rect = preview_rect_for_note(&drag, &note.link_id, note.rect);
        if !rect.intersects(visible.inset(-18.0)) {
            continue;
        }
        let title = format!("批注 · {}", note.role);
        texts.push(CanvasPaintText {
            origin: CanvasPoint::new(rect.x + 12.0, rect.y + 9.0),
            clip: CanvasRect::new(rect.x + 8.0, rect.y + 5.0, rect.width - 16.0, 20.0),
            lines: shape_canvas_text(
                window,
                ui_font(),
                &title,
                tokens::BODY,
                tone_color(note.color),
                rect.width - 24.0,
                1,
                true,
            ),
            line_height: 16.0,
        });
        let body = if note.text.trim().is_empty() {
            "点击“添加批注”写下实现与原文的关系…".to_string()
        } else {
            note.text.clone()
        };
        texts.push(CanvasPaintText {
            origin: CanvasPoint::new(rect.x + 12.0, rect.y + 32.0),
            clip: CanvasRect::new(
                rect.x + 8.0,
                rect.y + 28.0,
                rect.width - 16.0,
                (rect.height - 38.0).max(20.0),
            ),
            lines: shape_canvas_text(
                window,
                ui_font(),
                &body,
                tokens::BODY,
                if note.text.trim().is_empty() {
                    FAINT
                } else {
                    TEXT
                },
                rect.width - 24.0,
                note.text_lines,
                false,
            ),
            line_height: 17.0,
        });
    }

    for code in &scene.code_cards {
        if !code.rect.intersects(visible.inset(-18.0)) {
            continue;
        }
        texts.push(CanvasPaintText {
            origin: CanvasPoint::new(code.rect.x + 12.0, code.rect.y + 9.0),
            clip: CanvasRect::new(
                code.rect.x + 8.0,
                code.rect.y + 5.0,
                code.rect.width - 16.0,
                20.0,
            ),
            lines: shape_canvas_text(
                window,
                code_font(),
                &code.title,
                tokens::CODE,
                TEXT,
                code.rect.width - 24.0,
                1,
                true,
            ),
            line_height: 16.0,
        });
        let snippet = if code.snippet.trim().is_empty() {
            "（无代码摘录）".to_string()
        } else {
            code.snippet.replace('\t', "  ")
        };
        texts.push(CanvasPaintText {
            origin: CanvasPoint::new(code.rect.x + 12.0, code.rect.y + 30.0),
            clip: CanvasRect::new(
                code.rect.x + 8.0,
                code.rect.y + 26.0,
                code.rect.width - 16.0,
                (code.rect.height - 32.0).max(20.0),
            ),
            lines: shape_canvas_text(
                window,
                code_font(),
                &snippet,
                tokens::CODE,
                MUTED,
                code.rect.width - 24.0,
                code.snippet_lines,
                false,
            ),
            line_height: 16.0,
        });
    }

    let empty_hint =
        (scene.regions.is_empty() && scene.code_cards.is_empty()).then(|| CanvasPaintText {
            origin: CanvasPoint::new(24.0, 108.0),
            clip: CanvasRect::new(12.0, 96.0, (viewport.width as f32 - 24.0).max(80.0), 56.0),
            lines: shape_canvas_text(
                window,
                ui_font(),
                "暂无对照内容。先在文档中标注区域，再关联代码。",
                tokens::BODY,
                MUTED,
                (viewport.width as f32 - 48.0).max(80.0),
                2,
                true,
            ),
            line_height: 22.0,
        });
    let feedback = app
        .canvas
        .note_feedback
        .as_ref()
        .map(|message| CanvasPaintText {
            origin: CanvasPoint::new(22.0, 18.0),
            clip: CanvasRect::new(12.0, 10.0, (viewport.width as f32 - 24.0).max(80.0), 28.0),
            lines: shape_canvas_text(
                window,
                ui_font(),
                message,
                tokens::CAPTION,
                ACCENT,
                (viewport.width as f32 - 44.0).max(80.0),
                1,
                false,
            ),
            line_height: 18.0,
        });

    CanvasPrepaint {
        scene,
        scroll_y,
        selected_region,
        selected_link,
        hover,
        drag,
        texts,
        empty_hint,
        feedback,
    }
}
