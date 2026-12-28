use std::ops::Range;
use std::sync::Arc;

use gpui::{
    canvas, div, fill, font, point, prelude::*, px, rgb, rgba, size, AnyElement, Bounds,
    ContentMask, Context, CursorStyle, Element, ElementId, ElementInputHandler, Entity,
    GlobalElementId, InspectorElementId, IntoElement, LayoutId, MouseMoveEvent, PaintQuad,
    PathBuilder, Pixels, SharedString, Style, TextRun, Window, WrappedLine,
};

use super::canvas::{
    cubic_point, wire_bounds, wire_curve_control_points, CanvasBaseScene, CanvasBounds,
    CanvasCorner, CanvasDrag, CanvasHit, CanvasMenuSubject, CanvasNoteGlyphPosition,
    CanvasNoteTarget, CanvasPoint, CanvasRect, CanvasTarget, CanvasViewport, CanvasWireEnd,
    CANVAS_CORNERS,
};
use super::design::tokens::{
    self, ACCENT, ACCENT_SOFT, DANGER as ERROR, DISABLED as FAINT, MUTED, PANEL, TEXT, WARN,
};
use super::{code_font, ui_font, HeronApp, Status, Tone, PALETTE};

const CANVAS_CARD_RADIUS: f32 = tokens::CONTROL_RADIUS;
pub(super) const CANVAS_NOTE_LINE_HEIGHT: f32 = 18.0;
pub(super) const CANVAS_NOTE_PADDING: f32 = 10.0;
pub(super) const NOTE_EDITOR_HEIGHT: f32 = 142.0;
pub(super) const NOTE_EDITOR_FOOTER_HEIGHT: f32 = 34.0;

struct CanvasPaintText {
    origin: CanvasPoint,
    clip: CanvasRect,
    lines: Vec<WrappedLine>,
    line_height: f32,
}

struct CanvasPrepaint {
    scene: Arc<CanvasBaseScene>,
    scroll_y: f32,
    selected_region: Option<String>,
    selected_link: Option<String>,
    hover: Option<CanvasHit>,
    drag: Option<CanvasDrag>,
    texts: Vec<CanvasPaintText>,
    empty_hint: Option<CanvasPaintText>,
    feedback: Option<CanvasPaintText>,
}

#[allow(clippy::too_many_arguments)] // debt: 参数聚合后再去掉
fn shape_canvas_text(
    window: &Window,
    family: &'static str,
    text: &str,
    font_size: f32,
    color: u32,
    width: f32,
    max_lines: usize,
    bold: bool,
) -> Vec<WrappedLine> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut font = font(family);
    if bold {
        font = font.bold();
    }
    let run = TextRun {
        len: text.len(),
        font,
        color: rgb(color).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_text(
            SharedString::from(text.to_string()),
            px(font_size),
            &[run],
            Some(px(width.max(40.0))),
            Some(max_lines.max(1)),
        )
        .map(|lines| lines.into_iter().collect())
        .unwrap_or_default()
}

fn preview_rect_for_region(
    drag: &Option<CanvasDrag>,
    region_id: &str,
    fallback: CanvasRect,
) -> CanvasRect {
    match drag.as_ref() {
        Some(
            CanvasDrag::Move {
                target: CanvasTarget::Region { id },
                preview_rect,
                ..
            }
            | CanvasDrag::Resize {
                target: CanvasTarget::Region { id },
                preview_rect,
                ..
            },
        ) if id == region_id => *preview_rect,
        Some(CanvasDrag::Move { followers, .. }) => followers
            .iter()
            .find(|follower| follower.id == region_id)
            .map_or(fallback, |follower| follower.preview_rect),
        _ => fallback,
    }
}

fn preview_rect_for_note(
    drag: &Option<CanvasDrag>,
    link_id: &str,
    fallback: CanvasRect,
) -> CanvasRect {
    match drag.as_ref() {
        Some(
            CanvasDrag::Move {
                target: CanvasTarget::LinkNote { link_id: active },
                preview_rect,
                ..
            }
            | CanvasDrag::Resize {
                target: CanvasTarget::LinkNote { link_id: active },
                preview_rect,
                ..
            },
        ) if active == link_id => *preview_rect,
        _ => fallback,
    }
}

fn region_output_port(rect: CanvasRect, narrow: bool) -> CanvasPoint {
    if narrow {
        CanvasPoint::new(rect.center().x, rect.bottom())
    } else {
        CanvasPoint::new(rect.right(), rect.center().y)
    }
}

fn tone_color(color: u8) -> u32 {
    PALETTE[color as usize % PALETTE.len()]
}

fn rounded_rect_path(
    rect: CanvasRect,
    radius: f32,
    stroke: Option<f32>,
    dashed: bool,
) -> Option<gpui::Path> {
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return None;
    }
    let radius = radius.min(rect.width / 2.0).min(rect.height / 2.0).max(0.0);
    let k = radius * 0.552_284_8;
    let x = rect.x;
    let y = rect.y;
    let right = rect.right();
    let bottom = rect.bottom();
    let mut builder = match stroke {
        Some(width) => PathBuilder::stroke(px(width)),
        None => PathBuilder::fill(),
    };
    if dashed {
        builder = builder.dash_array(&[px(6.), px(4.)]);
    }
    builder.move_to(point(px(x + radius), px(y)));
    builder.line_to(point(px(right - radius), px(y)));
    builder.cubic_bezier_to(
        point(px(right), px(y + radius)),
        point(px(right - radius + k), px(y)),
        point(px(right), px(y + radius - k)),
    );
    builder.line_to(point(px(right), px(bottom - radius)));
    builder.cubic_bezier_to(
        point(px(right - radius), px(bottom)),
        point(px(right), px(bottom - radius + k)),
        point(px(right - radius + k), px(bottom)),
    );
    builder.line_to(point(px(x + radius), px(bottom)));
    builder.cubic_bezier_to(
        point(px(x), px(bottom - radius)),
        point(px(x + radius - k), px(bottom)),
        point(px(x), px(bottom - radius + k)),
    );
    builder.line_to(point(px(x), px(y + radius)));
    builder.cubic_bezier_to(
        point(px(x + radius), px(y)),
        point(px(x), px(y + radius - k)),
        point(px(x + radius - k), px(y)),
    );
    builder.close();
    builder.build().ok()
}

fn circle_path(center: CanvasPoint, radius: f32) -> Option<gpui::Path> {
    if radius <= 0.0 {
        return None;
    }
    let k = radius * 0.552_284_8;
    let x = center.x;
    let y = center.y;
    let mut builder = PathBuilder::fill();
    builder.move_to(point(px(x + radius), px(y)));
    builder.cubic_bezier_to(
        point(px(x), px(y + radius)),
        point(px(x + radius), px(y + k)),
        point(px(x + k), px(y + radius)),
    );
    builder.cubic_bezier_to(
        point(px(x - radius), px(y)),
        point(px(x - k), px(y + radius)),
        point(px(x - radius), px(y + k)),
    );
    builder.cubic_bezier_to(
        point(px(x), px(y - radius)),
        point(px(x - radius), px(y - k)),
        point(px(x - k), px(y - radius)),
    );
    builder.cubic_bezier_to(
        point(px(x + radius), px(y)),
        point(px(x + k), px(y - radius)),
        point(px(x + radius), px(y - k)),
    );
    builder.close();
    builder.build().ok()
}

fn paint_round_rect(
    window: &mut Window,
    rect: CanvasRect,
    radius: f32,
    fill_color: Option<u32>,
    stroke_color: Option<(gpui::Rgba, f32, bool)>,
) {
    if let Some(color) = fill_color {
        if let Some(path) = rounded_rect_path(rect, radius, None, false) {
            window.paint_path(path, rgb(color));
        }
    }
    if let Some((color, width, dashed)) = stroke_color {
        if let Some(path) = rounded_rect_path(rect, radius, Some(width), dashed) {
            window.paint_path(path, color);
        }
    }
}

pub(super) fn paint_wire_path(
    window: &mut Window,
    from: CanvasPoint,
    to: CanvasPoint,
    narrow: bool,
    color: gpui::Rgba,
    width: f32,
    dashed: bool,
) {
    if let Some(path) = wire_path(from, to, narrow, width, dashed) {
        window.paint_path(path, color);
    }
}

pub(super) fn wire_path(
    from: CanvasPoint,
    to: CanvasPoint,
    narrow: bool,
    width: f32,
    dashed: bool,
) -> Option<gpui::Path> {
    let (control_a, control_b) = wire_curve_control_points(from, to, narrow);
    let mut builder = PathBuilder::stroke(px(width));
    if dashed {
        builder = builder.dash_array(&[px(7.), px(5.)]);
    }
    builder.move_to(point(px(from.x), px(from.y)));
    builder.cubic_bezier_to(
        point(px(to.x), px(to.y)),
        point(px(control_a.x), px(control_a.y)),
        point(px(control_b.x), px(control_b.y)),
    );
    builder.build().ok()
}

fn paint_text_block(
    window: &mut Window,
    cx: &mut gpui::App,
    bounds_origin: gpui::Point<Pixels>,
    scroll_y: f32,
    text: &CanvasPaintText,
    color_override: Option<u32>,
) {
    let clip = Bounds::new(
        point(
            bounds_origin.x + px(text.clip.x),
            bounds_origin.y + px(text.clip.y - scroll_y),
        ),
        size(px(text.clip.width), px(text.clip.height)),
    );
    window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
        let mut y = text.origin.y - scroll_y;
        for line in &text.lines {
            let line_height = line.size(px(text.line_height)).height;
            let origin = point(bounds_origin.x + px(text.origin.x), bounds_origin.y + px(y));
            let _ = line.paint(
                origin,
                px(text.line_height),
                gpui::TextAlign::Left,
                Some(clip),
                window,
                cx,
            );
            y += f32::from(line_height);
        }
    });
    let _ = color_override;
}

fn build_prepaint(bounds: Bounds<Pixels>, window: &mut Window, app: &HeronApp) -> CanvasPrepaint {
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

#[allow(clippy::if_same_then_else)] // debt: 悬停态样式接入后分叉
fn paint_scene(
    bounds: Bounds<Pixels>,
    prepaint: &CanvasPrepaint,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let origin = bounds.origin;
    let border = rgba(tokens::BORDER_RGBA);
    let scroll = prepaint.scroll_y;
    window.paint_quad(fill(bounds, rgb(PANEL)));
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        let sheet = CanvasRect::new(
            f32::from(origin.x) + prepaint.scene.sheet.x,
            f32::from(origin.y) + prepaint.scene.sheet.y - scroll,
            prepaint.scene.sheet.width,
            prepaint
                .scene
                .sheet
                .height
                .max(prepaint.scene.content_height),
        );
        paint_round_rect(window, sheet, 12.0, Some(PANEL), Some((border, 1.0, false)));

        let visible = CanvasRect::new(
            0.0,
            scroll,
            f32::from(bounds.size.width),
            f32::from(bounds.size.height),
        )
        .inset(-24.0);
        for wire in &prepaint.scene.wires {
            let region_rect = prepaint
                .scene
                .region(&wire.region_id)
                .map(|region| preview_rect_for_region(&prepaint.drag, &region.id, region.rect))
                .unwrap_or_else(|| CanvasRect::new(0.0, 0.0, 1.0, 1.0));
            let from = region_output_port(region_rect, prepaint.scene.narrow);
            let to = prepaint
                .scene
                .code(&wire.code_key)
                .map(|code| code.input_port)
                .unwrap_or(wire.to);
            if !wire_bounds(from, to, prepaint.scene.narrow).intersects(visible) {
                continue;
            }
            let selected = prepaint.selected_link.as_deref() == Some(wire.link_id.as_str());
            let hovered = matches!(
                &prepaint.hover,
                Some(CanvasHit::Wire { link_id }) if link_id == &wire.link_id
            );
            let rewiring = matches!(
                &prepaint.drag,
                Some(CanvasDrag::Rewire { link_id: active, .. }) if active == &wire.link_id
            );
            let color = if rewiring {
                FAINT
            } else if selected {
                ACCENT
            } else if hovered {
                tone_color(wire.color)
            } else {
                tone_color(wire.color)
            };
            let width = if rewiring {
                1.3
            } else if selected {
                2.8
            } else if hovered {
                2.4
            } else {
                2.0
            };
            let painted_from = CanvasPoint::new(
                f32::from(origin.x) + from.x,
                f32::from(origin.y) + from.y - scroll,
            );
            let painted_to = CanvasPoint::new(
                f32::from(origin.x) + to.x,
                f32::from(origin.y) + to.y - scroll,
            );
            paint_wire_path(
                window,
                painted_from,
                painted_to,
                prepaint.scene.narrow,
                rgb(color),
                width,
                rewiring,
            );
            if wire.has_note && !rewiring {
                let (control_a, control_b) =
                    wire_curve_control_points(from, to, prepaint.scene.narrow);
                let midpoint = cubic_point(from, control_a, control_b, to, 0.5);
                let dot = CanvasPoint::new(
                    f32::from(origin.x) + midpoint.x,
                    f32::from(origin.y) + midpoint.y - scroll,
                );
                if let Some(path) = circle_path(dot, 3.5) {
                    window.paint_path(path, rgb(tone_color(wire.color)));
                }
            }
        }

        for code in &prepaint.scene.code_cards {
            let rect = CanvasRect::new(
                f32::from(origin.x) + code.rect.x,
                f32::from(origin.y) + code.rect.y - scroll,
                code.rect.width,
                code.rect.height,
            );
            if rect.bottom() < f32::from(bounds.top()) || rect.y > f32::from(bounds.bottom()) {
                continue;
            }
            paint_round_rect(
                window,
                rect,
                10.0,
                Some(tokens::SIDEBAR),
                Some((border, 1.2, false)),
            );
            let port = CanvasPoint::new(
                f32::from(origin.x) + code.input_port.x,
                f32::from(origin.y) + code.input_port.y - scroll,
            );
            let target_active = matches!(
                &prepaint.drag,
                Some(CanvasDrag::Wire {
                    target: Some(CanvasWireEnd::Code(key)),
                    ..
                }) if key == &code.key
            ) || matches!(
                &prepaint.drag,
                Some(CanvasDrag::Rewire {
                    endpoint: CanvasWireEnd::Code(_),
                    target: Some(CanvasWireEnd::Code(key)),
                    ..
                }) if key == &code.key
            );
            if let Some(path) = circle_path(port, if target_active { 6.0 } else { 4.5 }) {
                window.paint_path(path, rgb(if target_active { ACCENT } else { FAINT }));
            }
        }

        for region in &prepaint.scene.regions {
            let content_rect = preview_rect_for_region(&prepaint.drag, &region.id, region.rect);
            let rect = CanvasRect::new(
                f32::from(origin.x) + content_rect.x,
                f32::from(origin.y) + content_rect.y - scroll,
                content_rect.width,
                content_rect.height,
            );
            if rect.bottom() < f32::from(bounds.top()) || rect.y > f32::from(bounds.bottom()) {
                continue;
            }
            let selected = prepaint.selected_region.as_deref() == Some(region.id.as_str())
                && prepaint.selected_link.is_none();
            let hovered = matches!(
                &prepaint.hover,
                Some(CanvasHit::Region { id }) if id == &region.id
            );
            let tone = tone_color(region.color);
            let fill_color = if region.stale {
                tokens::BG
            } else if selected {
                ACCENT_SOFT
            } else {
                PANEL
            };
            paint_round_rect(window, rect, CANVAS_CARD_RADIUS, Some(fill_color), None);
            let border_color = if selected {
                rgb(ACCENT)
            } else if region.stale {
                rgb(WARN)
            } else if hovered {
                rgb(tone)
            } else {
                border
            };
            let border_width = if selected { 2. } else { 1. };
            paint_round_rect(
                window,
                rect,
                CANVAS_CARD_RADIUS,
                None,
                Some((border_color, border_width, region.stale)),
            );
            if region.parent_id.is_some() {
                let inset = CanvasRect::new(
                    rect.x + 5.0,
                    rect.y + 5.0,
                    rect.width - 10.0,
                    rect.height - 10.0,
                );
                paint_round_rect(window, inset, 5.0, None, Some((rgb(tone), 1.0, false)));
            }
            let edit = CanvasRect::new(
                f32::from(origin.x) + content_rect.right() - 72.0,
                f32::from(origin.y) + content_rect.y + 9.0 - scroll,
                58.0,
                22.0,
            );
            paint_round_rect(
                window,
                edit,
                6.0,
                Some(if selected { ACCENT_SOFT } else { tokens::BG }),
                Some((if selected { rgb(ACCENT) } else { border }, 1.0, false)),
            );
            let mut edit_label = shape_canvas_text(
                window,
                ui_font(),
                if region.summary.trim().is_empty() {
                    "添加摘要"
                } else {
                    "编辑摘要"
                },
                tokens::CAPTION,
                if selected { ACCENT } else { MUTED },
                54.0,
                1,
                false,
            );
            if let Some(line) = edit_label.pop() {
                let _ = line.paint(
                    point(px(edit.x + 6.0), px(edit.y + 3.0)),
                    px(16.0),
                    gpui::TextAlign::Left,
                    Some(Bounds::new(
                        point(px(edit.x), px(edit.y)),
                        size(px(edit.width), px(edit.height)),
                    )),
                    window,
                    cx,
                );
            }
            let port = CanvasPoint::new(
                f32::from(origin.x) + region_output_port(content_rect, prepaint.scene.narrow).x,
                f32::from(origin.y) + region_output_port(content_rect, prepaint.scene.narrow).y
                    - scroll,
            );
            let port_hover = matches!(
                &prepaint.hover,
                Some(CanvasHit::Port { region_id }) if region_id == &region.id
            ) || matches!(
                &prepaint.drag,
                Some(CanvasDrag::Wire {
                    target: Some(CanvasWireEnd::Region(id)),
                    ..
                }) if id == &region.id
            ) || matches!(
                &prepaint.drag,
                Some(CanvasDrag::Rewire {
                    endpoint: CanvasWireEnd::Region(_),
                    target: Some(CanvasWireEnd::Region(id)),
                    ..
                }) if id == &region.id
            );
            if let Some(path) = circle_path(port, if selected || port_hover { 6.0 } else { 4.5 }) {
                window.paint_path(path, rgb(tone));
            }
            if selected {
                for corner in CANVAS_CORNERS {
                    let point_on_corner = corner.point(rect);
                    let handle =
                        CanvasRect::new(point_on_corner.x - 4.0, point_on_corner.y - 4.0, 8.0, 8.0);
                    window.paint_quad(fill(
                        Bounds::new(
                            point(px(handle.x), px(handle.y)),
                            size(px(handle.width), px(handle.height)),
                        ),
                        rgb(PANEL),
                    ));
                    paint_round_rect(window, handle, 2.0, None, Some((rgb(ACCENT), 1.5, false)));
                }
            }
            if matches!(
                &prepaint.drag,
                Some(CanvasDrag::Move {
                    nest_mode: true,
                    drop_parent: Some(parent),
                    ..
                }) if parent == &region.id
            ) {
                paint_round_rect(
                    window,
                    rect.inset(-3.0),
                    CANVAS_CARD_RADIUS + 3.0,
                    None,
                    Some((rgb(ACCENT), 2.4, false)),
                );
            }
        }

        for note in &prepaint.scene.notes {
            let content_rect = preview_rect_for_note(&prepaint.drag, &note.link_id, note.rect);
            let rect = CanvasRect::new(
                f32::from(origin.x) + content_rect.x,
                f32::from(origin.y) + content_rect.y - scroll,
                content_rect.width,
                content_rect.height,
            );
            if rect.bottom() < f32::from(bounds.top()) || rect.y > f32::from(bounds.bottom()) {
                continue;
            }
            let selected = prepaint.selected_link.as_deref() == Some(note.link_id.as_str());
            let hovered = matches!(
                &prepaint.hover,
                Some(CanvasHit::LinkNote { link_id }) if link_id == &note.link_id
            );
            paint_round_rect(
                window,
                rect,
                CANVAS_CARD_RADIUS,
                Some(if selected { ACCENT_SOFT } else { PANEL }),
                Some((
                    if selected {
                        rgb(ACCENT)
                    } else if hovered {
                        rgb(tone_color(note.color))
                    } else {
                        border
                    },
                    if selected { 2.0 } else { 1.3 },
                    false,
                )),
            );
            let edit = CanvasRect::new(
                f32::from(origin.x) + content_rect.x + 10.0,
                f32::from(origin.y) + content_rect.bottom() - 30.0 - scroll,
                64.0,
                22.0,
            );
            paint_round_rect(
                window,
                edit,
                6.0,
                Some(tokens::BG),
                Some((border, 1.0, false)),
            );
            let mut label = shape_canvas_text(
                window,
                ui_font(),
                if note.text.trim().is_empty() {
                    "添加批注"
                } else {
                    "编辑批注"
                },
                tokens::CAPTION,
                MUTED,
                60.0,
                1,
                false,
            );
            if let Some(line) = label.pop() {
                let _ = line.paint(
                    point(px(edit.x + 6.0), px(edit.y + 3.0)),
                    px(16.0),
                    gpui::TextAlign::Left,
                    Some(Bounds::new(
                        point(px(edit.x), px(edit.y)),
                        size(px(edit.width), px(edit.height)),
                    )),
                    window,
                    cx,
                );
            }
            if selected {
                let handle = CanvasCorner::BottomRight.point(rect);
                let handle_rect = CanvasRect::new(handle.x - 4.0, handle.y - 4.0, 8.0, 8.0);
                paint_round_rect(
                    window,
                    handle_rect,
                    2.0,
                    Some(PANEL),
                    Some((rgb(ACCENT), 1.5, false)),
                );
            }
        }

        if let Some(drag) = &prepaint.drag {
            match drag {
                CanvasDrag::Move {
                    target,
                    original_rect,
                    preview_rect,
                    moved: true,
                    ..
                } => {
                    let original = CanvasRect::new(
                        f32::from(origin.x) + original_rect.x,
                        f32::from(origin.y) + original_rect.y - scroll,
                        original_rect.width,
                        original_rect.height,
                    );
                    paint_round_rect(
                        window,
                        original,
                        CANVAS_CARD_RADIUS,
                        None,
                        Some((rgb(FAINT), 1.2, true)),
                    );
                    let preview = CanvasRect::new(
                        f32::from(origin.x) + preview_rect.x,
                        f32::from(origin.y) + preview_rect.y - scroll,
                        preview_rect.width,
                        preview_rect.height,
                    );
                    paint_round_rect(
                        window,
                        preview,
                        4.0,
                        None,
                        Some((
                            match target {
                                CanvasTarget::Region { .. } => rgb(ACCENT),
                                CanvasTarget::LinkNote { .. } => rgb(tone_color(2)),
                            },
                            2.4,
                            false,
                        )),
                    );
                }
                CanvasDrag::Resize {
                    preview_rect,
                    moved: true,
                    ..
                } => {
                    let preview = CanvasRect::new(
                        f32::from(origin.x) + preview_rect.x,
                        f32::from(origin.y) + preview_rect.y - scroll,
                        preview_rect.width,
                        preview_rect.height,
                    );
                    paint_round_rect(
                        window,
                        preview,
                        CANVAS_CARD_RADIUS,
                        None,
                        Some((rgb(ACCENT), 2.2, false)),
                    );
                }
                CanvasDrag::Wire {
                    origin: wire_origin,
                    start,
                    current,
                    target,
                    existing_link,
                    rejected,
                    ..
                } => {
                    let (from_content, to_content) = match (wire_origin, target) {
                        (CanvasWireEnd::Region(region_id), Some(CanvasWireEnd::Code(code_key))) => {
                            (
                                prepaint
                                    .scene
                                    .region(region_id)
                                    .map_or(*start, |region| region.output_port),
                                prepaint
                                    .scene
                                    .code(code_key)
                                    .map_or(*current, |code| code.input_port),
                            )
                        }
                        (CanvasWireEnd::Code(code_key), Some(CanvasWireEnd::Region(region_id))) => {
                            (
                                prepaint
                                    .scene
                                    .region(region_id)
                                    .map_or(*current, |region| region.output_port),
                                prepaint
                                    .scene
                                    .code(code_key)
                                    .map_or(*start, |code| code.input_port),
                            )
                        }
                        (CanvasWireEnd::Region(_), _) => (*start, *current),
                        (CanvasWireEnd::Code(code_key), _) => {
                            let code_port = prepaint
                                .scene
                                .code(code_key)
                                .map_or(*start, |code| code.input_port);
                            (*current, code_port)
                        }
                    };
                    let from = CanvasPoint::new(
                        f32::from(origin.x) + from_content.x,
                        f32::from(origin.y) + from_content.y - scroll,
                    );
                    let to = CanvasPoint::new(
                        f32::from(origin.x) + to_content.x,
                        f32::from(origin.y) + to_content.y - scroll,
                    );
                    let valid = target.is_some() && existing_link.is_none() && rejected.is_none();
                    let color = if rejected.is_some() {
                        ERROR
                    } else if valid {
                        ACCENT
                    } else {
                        MUTED
                    };
                    paint_wire_path(
                        window,
                        from,
                        to,
                        prepaint.scene.narrow,
                        rgb(color),
                        if valid { 2.2 } else { 2.0 },
                        !valid,
                    );
                    let endpoint = if matches!(wire_origin, CanvasWireEnd::Code(_)) {
                        from
                    } else {
                        to
                    };
                    if let Some(path) = circle_path(endpoint, if valid { 5.5 } else { 4.0 }) {
                        window.paint_path(path, rgb(if valid { ACCENT } else { MUTED }));
                    }
                }
                CanvasDrag::Rewire {
                    endpoint,
                    original_from,
                    original_to,
                    current,
                    target,
                    rejected,
                    ..
                } => {
                    let moving_content = match (endpoint, target.as_ref()) {
                        (CanvasWireEnd::Region(_), Some(CanvasWireEnd::Region(region_id))) => {
                            prepaint
                                .scene
                                .region(region_id)
                                .map_or(*current, |region| region.output_port)
                        }
                        (CanvasWireEnd::Code(_), Some(CanvasWireEnd::Code(code_key))) => prepaint
                            .scene
                            .code(code_key)
                            .map_or(*current, |code| code.input_port),
                        _ => *current,
                    };
                    let (region_content, code_content) = match endpoint {
                        CanvasWireEnd::Region(_) => (moving_content, *original_to),
                        CanvasWireEnd::Code(_) => (*original_from, moving_content),
                    };
                    let from = CanvasPoint::new(
                        f32::from(origin.x) + region_content.x,
                        f32::from(origin.y) + region_content.y - scroll,
                    );
                    let to = CanvasPoint::new(
                        f32::from(origin.x) + code_content.x,
                        f32::from(origin.y) + code_content.y - scroll,
                    );
                    let valid = target.is_some() && rejected.is_none();
                    let color = if rejected.is_some() {
                        ERROR
                    } else if valid {
                        ACCENT
                    } else {
                        MUTED
                    };
                    paint_wire_path(
                        window,
                        from,
                        to,
                        prepaint.scene.narrow,
                        rgb(color),
                        if valid { 2.2 } else { 2.0 },
                        !valid,
                    );
                    let moving_endpoint = match endpoint {
                        CanvasWireEnd::Region(_) => from,
                        CanvasWireEnd::Code(_) => to,
                    };
                    if let Some(path) = circle_path(moving_endpoint, if valid { 5.5 } else { 4.0 })
                    {
                        window.paint_path(
                            path,
                            rgb(if rejected.is_some() {
                                ERROR
                            } else if valid {
                                ACCENT
                            } else {
                                MUTED
                            }),
                        );
                    }
                }
                _ => {}
            }
        }

        for text in &prepaint.texts {
            paint_text_block(window, cx, origin, scroll, text, None);
        }
        if let Some(hint) = &prepaint.empty_hint {
            paint_text_block(window, cx, origin, scroll, hint, None);
        }
        if let Some(feedback) = &prepaint.feedback {
            paint_text_block(window, cx, origin, scroll, feedback, None);
        }

        let max_scroll = prepaint.scene.max_scroll();
        if max_scroll > 0.0 && bounds.size.height >= px(44.) {
            let viewport_height = f32::from(bounds.size.height);
            let track = CanvasRect::new(
                f32::from(origin.x) + f32::from(bounds.size.width) - 9.0,
                f32::from(origin.y) + 8.0,
                4.0,
                viewport_height - 16.0,
            );
            paint_round_rect(window, track, 2.0, Some(tokens::BG), None);
            let thumb_height = (track.height * (viewport_height / prepaint.scene.content_height))
                .clamp(28.0, track.height);
            let thumb_y = track.y + (track.height - thumb_height) * (scroll / max_scroll);
            paint_round_rect(
                window,
                CanvasRect::new(track.x, thumb_y, track.width, thumb_height),
                2.0,
                Some(FAINT),
                None,
            );
        }
    });
}

fn canvas_note_selection_quads(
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

struct CanvasNoteEditorPrepaint {
    lines: Vec<(CanvasPoint, WrappedLine)>,
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
    placeholder: Option<WrappedLine>,
    glyph_positions: Vec<CanvasNoteGlyphPosition>,
    scroll_y: f32,
    max_scroll: f32,
}

struct CanvasNoteEditorElement {
    app: Entity<HeronApp>,
}

fn note_placeholder(target: &CanvasNoteTarget) -> &'static str {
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

impl HeronApp {
    pub(super) fn render_note_input(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .relative()
            .w_full()
            .h(px(NOTE_EDITOR_HEIGHT))
            .when(self.editing_paper_note(), |input| input.h_full())
            .cursor(CursorStyle::IBeam)
            .track_focus(&self.canvas_focus)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(Self::on_canvas_note_mouse_down),
            )
            .on_mouse_move(cx.listener(Self::on_canvas_note_mouse_move))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(Self::on_canvas_note_mouse_up),
            )
            .on_scroll(cx.listener(Self::on_canvas_note_scroll))
            .child(CanvasNoteEditorElement { app: cx.entity() })
            .into_any_element()
    }

    pub(super) fn canvas_scene(&self, viewport: CanvasViewport) -> Arc<CanvasBaseScene> {
        let generation = self
            .session
            .as_ref()
            .map(|session| session.generation())
            .unwrap_or(0);
        let revision = self
            .session
            .as_ref()
            .map(|session| session.state().registry_revision)
            .unwrap_or(0);
        let document_path = self
            .document
            .as_ref()
            .map(|document| document.path.clone())
            .unwrap_or_default();
        let pdf_page = self
            .document
            .as_ref()
            .and_then(|document| document.pdf.as_ref())
            .map(|pdf| pdf.current_page);
        let pdf_digest = self
            .document
            .as_ref()
            .and_then(|document| document.pdf_digest.clone());
        let key = super::canvas::SceneCacheKey {
            generation,
            revision,
            document: document_path.clone(),
            pdf_page,
            pdf_digest: pdf_digest.clone(),
            viewport,
        };
        if let Some(scene) = self.canvas.cached_scene(&key) {
            return scene;
        }
        let positions = self.canvas_positions.as_slice();
        let (regions, links, code_blocks) = self
            .session
            .as_ref()
            .map(|session| {
                let file = &session.registry().file;
                (
                    file.regions.as_slice(),
                    file.links.as_slice(),
                    file.code_blocks.as_slice(),
                )
            })
            .unwrap_or((&[][..], &[][..], &[][..]));
        self.canvas.scene_for(key, || {
            CanvasBaseScene::build(
                &document_path,
                regions,
                links,
                code_blocks,
                positions,
                pdf_page,
                pdf_digest.as_deref(),
                viewport,
            )
        })
    }

    pub(super) fn toggle_canvas_from_control(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.guard_navigation_composition(window, cx) {
            return;
        }
        let active = self.canvas.active;
        self.toggle_canvas_mode_action(cx);
        if self.canvas.active != active {
            window.focus(&self.root_focus, cx);
        }
    }

    pub(super) fn toggle_canvas_mode_action(&mut self, cx: &mut Context<Self>) {
        if self.guard_component_composition(cx) {
            return;
        }
        if self.guard_source_draft(cx) {
            return;
        }
        if self.canvas.active {
            if self.guard_dirty_canvas_note("返回文档") || self.guard_dirty_inspector("返回文档")
            {
                cx.notify();
                return;
            }
            self.discard_inspector_edit();
            self.canvas.active = false;
            self.canvas.drag = None;
            self.canvas.hover = None;
            self.canvas.menu = None;
            self.canvas.pending_rewire = None;
            self.discard_canvas_note_edit();
            self.status = Status {
                tone: Tone::Info,
                message: if self.canvas.return_pair.is_some() {
                    "已返回论文与代码对照".into()
                } else {
                    "已返回文档".into()
                },
            };
            self.resume_canvas_pair(cx);
            cx.notify();
            return;
        }
        if self.center_view != super::CenterView::Document
            || self.guard_paper_queue(cx)
            || self.panel_gesture_active()
        {
            return;
        }
        if self.guard_dirty_inspector("进入对照画布") {
            cx.notify();
            return;
        }
        if self.editing && self.editor.as_ref().is_some_and(|editor| editor.dirty()) {
            self.status = Status {
                tone: Tone::Warn,
                message: "当前文件有未保存修改，请先保存后再进入画布".to_string(),
            };
            cx.notify();
            return;
        }
        if self.document.is_none() || self.session.is_none() {
            self.status = Status {
                tone: Tone::Warn,
                message: "请先打开项目和文档".to_string(),
            };
            cx.notify();
            return;
        }
        self.end_editor_typing_group();
        if !self.suspend_canvas_pair(cx) {
            return;
        }
        self.editing = false;
        self.discard_inspector_edit();
        self.canvas.active = true;
        self.canvas.drag = None;
        self.canvas.hover = None;
        self.canvas.menu = None;
        self.canvas.pending_rewire = None;
        self.canvas.scroll_y = 0.0;
        self.canvas.note_feedback = None;
        self.canvas.scene.borrow_mut().take();
        self.status = Status {
            tone: Tone::Info,
            message: "对照画布 · 拖动卡片或连接代码块".into(),
        };
        cx.notify();
    }

    pub(super) fn canvas_return_label(&self) -> &'static str {
        if self.canvas.return_pair.is_some() {
            "返回论文与代码"
        } else {
            "返回文档"
        }
    }

    pub(super) fn canvas_return_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let label = self.canvas_return_label();
        super::design::controls::press_button(
            div()
                .id("canvas-return")
                .debug_selector(|| "canvas-return".into())
                .role(gpui::Role::Button)
                .aria_label(label)
                .flex_none()
                .flex()
                .items_center()
                .gap(px(tokens::GRID))
                .h(px(tokens::ROW))
                .px(px(2. * tokens::GRID))
                .rounded(px(tokens::CONTROL_RADIUS))
                .text_size(px(tokens::BODY))
                .text_color(rgb(ACCENT))
                .font_weight(gpui::FontWeight::MEDIUM)
                .bg(rgb(ACCENT_SOFT))
                .hover(|s| s.bg(rgba(tokens::HOVER_RGBA)))
                .cursor_pointer()
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                })
                .child(super::design::icons::Icon::Back.draw(16., ACCENT))
                .child(label),
            cx.listener(|app, _, window, cx| {
                if app.canvas.active {
                    app.toggle_canvas_from_control(window, cx);
                }
            }),
        )
        .into_any_element()
    }

    pub(super) fn render_canvas(&self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_col()
            .bg(rgb(PANEL))
            .child(
                div()
                    .flex_none()
                    .h(px(tokens::BAR))
                    .px(px(tokens::PAGE_PAD))
                    .flex()
                    .items_center()
                    .gap(px(tokens::SECTION_GAP))
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(tokens::TITLE))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(TEXT))
                            .child("对照画布"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(MUTED))
                            .child("拖动卡片调整位置 · Home 复位 · Shift+F10 打开操作"),
                    ),
            )
            .child(self.canvas_surface(cx))
            .into_any_element()
    }

    fn canvas_surface(&self, cx: &mut Context<Self>) -> AnyElement {
        let entity = cx.entity();
        let paint_entity = entity.clone();
        let mut root = div()
            .id("document-canvas")
            .debug_selector(|| "document-canvas".to_string())
            .relative()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_hidden()
            .cursor(CursorStyle::Arrow)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(Self::on_canvas_mouse_down),
            )
            .on_mouse_move(cx.listener(Self::on_canvas_mouse_move))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(Self::on_canvas_mouse_up),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(Self::on_canvas_mouse_up),
            )
            .on_scroll(cx.listener(Self::on_canvas_scroll))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let app = entity.read(cx);
                        build_prepaint(bounds, window, app)
                    },
                    move |bounds, prepaint, window, cx| {
                        if prepaint.drag.is_some() {
                            let entity = paint_entity.clone();
                            window.on_mouse_event(
                                move |event: &MouseMoveEvent, phase, window, cx| {
                                    if !phase.capture() {
                                        return;
                                    }
                                    let bounds = entity.read(cx).canvas.bounds.get();
                                    let point_x = f32::from(event.position.x);
                                    let point_y = f32::from(event.position.y);
                                    if point_x >= bounds.origin_x
                                        && point_y >= bounds.origin_y
                                        && point_x <= bounds.origin_x + bounds.width
                                        && point_y <= bounds.origin_y + bounds.height
                                    {
                                        return;
                                    }
                                    entity.update(cx, |app, cx| {
                                        app.on_canvas_mouse_move(event, window, cx);
                                    });
                                },
                            );
                        }
                        paint_scene(bounds, &prepaint, window, cx);
                    },
                )
                .size_full(),
            );

        // 浮层与鼠标命中共用预绘制时记录的工作面坐标。尺寸变化时下一帧校准。
        let canvas_bounds = self.canvas.bounds.get();
        if (self.canvas.note_edit.is_none() && self.canvas.menu.is_none())
            || canvas_bounds.width <= 1.
            || canvas_bounds.height <= 1.
        {
            return root.into_any_element();
        }
        let scene = self.canvas_scene(CanvasViewport {
            width: canvas_bounds.width.round() as u32,
            height: canvas_bounds.height.round() as u32,
        });
        let scroll_y = self.canvas.scroll_y.clamp(0., scene.max_scroll());
        if let Some(edit) = &self.canvas.note_edit {
            let target = match edit.target() {
                CanvasNoteTarget::Sticky { .. } => return root.into_any_element(),
                CanvasNoteTarget::RegionSummary { region_id } => CanvasTarget::Region {
                    id: region_id.clone(),
                },
                CanvasNoteTarget::LinkNote { link_id } => CanvasTarget::LinkNote {
                    link_id: link_id.clone(),
                },
            };
            if let Some(rect) = scene.rect_for_target(&target) {
                let width = rect
                    .width
                    .max(260.0)
                    .min((canvas_bounds.width - 16.0).max(1.));
                let x = rect.x.min(canvas_bounds.width - width - 8.0).max(8.0);
                let desired_y = rect.y - scroll_y;
                let y = desired_y
                    .min(canvas_bounds.height - NOTE_EDITOR_HEIGHT - 8.0)
                    .max(8.0);
                let error = edit.error.clone();
                root = root.child(
                    div()
                        .id("canvas-note-editor")
                        .debug_selector(|| "canvas-note-editor".to_string())
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(width))
                        .h(px(
                            NOTE_EDITOR_HEIGHT + if error.is_some() { 24.0 } else { 0.0 }
                        ))
                        .rounded_md()
                        .border_2()
                        .border_color(rgb(ACCENT))
                        .bg(rgb(PANEL))
                        .shadow_md()
                        .occlude()
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(|_, _, _, cx| cx.stop_propagation()),
                        )
                        .child(self.render_note_input(cx))
                        .child(
                            div()
                                .absolute()
                                .right(px(8.))
                                .bottom(px(6.))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(px(tokens::CAPTION))
                                        .text_color(rgb(FAINT))
                                        .mr_1()
                                        .child("Ctrl+Enter 保存"),
                                )
                                .child(
                                    div()
                                        .id("canvas-note-cancel")
                                        .debug_selector(|| "canvas-note-cancel".to_string())
                                        .px_2()
                                        .py(px(3.))
                                        .rounded_md()
                                        .border_1()
                                        .border_color(rgba(tokens::BORDER_RGBA))
                                        .bg(rgb(PANEL))
                                        .text_size(px(tokens::CAPTION))
                                        .text_color(rgb(MUTED))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.cancel_canvas_note_edit(Some(window), cx);
                                        }))
                                        .child("取消"),
                                )
                                .child(
                                    div()
                                        .id("canvas-note-save")
                                        .debug_selector(|| "canvas-note-save".to_string())
                                        .px_2()
                                        .py(px(3.))
                                        .rounded_md()
                                        .bg(rgb(ACCENT))
                                        .text_size(px(tokens::CAPTION))
                                        .text_color(rgb(PANEL))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.commit_canvas_note_edit(Some(window), cx);
                                        }))
                                        .child("保存"),
                                ),
                        )
                        .when_some(error, |element, message| {
                            element.child(
                                div()
                                    .absolute()
                                    .left(px(10.))
                                    .bottom(px(6.))
                                    .max_w(px(width - 180.0))
                                    .truncate()
                                    .text_size(px(tokens::CAPTION))
                                    .text_color(rgb(ERROR))
                                    .child(message),
                            )
                        }),
                );
            }
        }

        if let Some(menu) = &self.canvas.menu {
            let anchor = match &menu.subject {
                CanvasMenuSubject::Target(target) => scene.rect_for_target(target),
                CanvasMenuSubject::Link { link_id } => scene
                    .note(&format!("link-note:{link_id}"))
                    .map(|note| note.rect)
                    .or_else(|| {
                        scene
                            .wires
                            .iter()
                            .find(|wire| &wire.link_id == link_id)
                            .map(|wire| {
                                let (control_a, control_b) =
                                    wire_curve_control_points(wire.from, wire.to, scene.narrow);
                                let midpoint =
                                    cubic_point(wire.from, control_a, control_b, wire.to, 0.5);
                                CanvasRect::new(midpoint.x - 1.0, midpoint.y - 1.0, 2.0, 2.0)
                            })
                    }),
            };
            if let Some(rect) = anchor {
                let menu_width = 146.0;
                let is_link = matches!(menu.subject, CanvasMenuSubject::Link { .. });
                let can_rewire = match &menu.subject {
                    CanvasMenuSubject::Link { link_id } => self.canvas_link_is_rewirable(link_id),
                    CanvasMenuSubject::Target(_) => false,
                };
                let item_count = if is_link {
                    if can_rewire {
                        4
                    } else {
                        3
                    }
                } else {
                    2
                };
                let menu_height = 2. * tokens::GRID + 2. + item_count as f32 * tokens::ROW;
                let x = rect
                    .right()
                    .min(canvas_bounds.width - menu_width - 8.0)
                    .max(8.0);
                let y = (rect.y + 34.0 - scroll_y)
                    .min(canvas_bounds.height - menu_height - 8.0)
                    .max(8.0);
                let mut items: Vec<AnyElement> = Vec::with_capacity(item_count);
                items.push(
                    div()
                        .id("canvas-menu-edit")
                        .debug_selector(|| "canvas-menu-edit".to_string())
                        .px_2()
                        .h(px(tokens::ROW))
                        .flex()
                        .items_center()
                        .rounded_sm()
                        .text_size(px(tokens::BODY))
                        .text_color(rgb(TEXT))
                        .cursor_pointer()
                        .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.canvas_menu_edit_action(window, cx);
                        }))
                        .child("编辑批注")
                        .into_any_element(),
                );
                if can_rewire {
                    items.push(
                        div()
                            .id("canvas-menu-rewire")
                            .debug_selector(|| "canvas-menu-rewire".to_string())
                            .px_2()
                            .h(px(tokens::ROW))
                            .flex()
                            .items_center()
                            .rounded_sm()
                            .text_size(px(tokens::BODY))
                            .text_color(rgb(TEXT))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.canvas_menu_rewire_action(cx);
                            }))
                            .child("改接")
                            .into_any_element(),
                    );
                }
                if is_link {
                    items.push(
                        div()
                            .id("canvas-menu-disconnect")
                            .debug_selector(|| "canvas-menu-disconnect".to_string())
                            .px_2()
                            .h(px(tokens::ROW))
                            .flex()
                            .items_center()
                            .rounded_sm()
                            .text_size(px(tokens::BODY))
                            .text_color(rgb(ERROR))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgba(tokens::DIFF_DEL_RGBA)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.canvas_menu_disconnect_action(cx);
                            }))
                            .child("断开连线")
                            .into_any_element(),
                    );
                }
                items.push(
                    div()
                        .id("canvas-menu-reset")
                        .debug_selector(|| "canvas-menu-reset".to_string())
                        .px_2()
                        .h(px(tokens::ROW))
                        .flex()
                        .items_center()
                        .rounded_sm()
                        .text_size(px(tokens::BODY))
                        .text_color(rgb(MUTED))
                        .cursor_pointer()
                        .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.canvas_menu_reset_action(cx);
                        }))
                        .child("复位位置")
                        .into_any_element(),
                );
                root = root.child(
                    div()
                        .id("canvas-action-menu")
                        .debug_selector(|| "canvas-action-menu".to_string())
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(menu_width))
                        .p(px(tokens::GRID))
                        .rounded_md()
                        .border_1()
                        .border_color(rgba(tokens::BORDER_RGBA))
                        .bg(rgb(PANEL))
                        .shadow_md()
                        .flex()
                        .flex_col()
                        .occlude()
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(|_, _, _, cx| cx.stop_propagation()),
                        )
                        .children(items),
                );
            }
        }
        root.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sticky_placeholder_leaves_save_shortcuts_to_the_footer() {
        let sticky = CanvasNoteTarget::Sticky {
            id: None,
            serial: 1,
        };
        let link = CanvasNoteTarget::LinkNote {
            link_id: "link".into(),
        };
        assert_eq!(note_placeholder(&sticky), "写下便签…");
        assert_eq!(
            note_placeholder(&link),
            "写下批注（Ctrl+Enter 保存，Esc 取消）"
        );
    }

    fn note_positions() -> Vec<CanvasNoteGlyphPosition> {
        vec![
            CanvasNoteGlyphPosition {
                byte: 0,
                x: 10.0,
                y: 10.0,
                line_height: 18.0,
            },
            CanvasNoteGlyphPosition {
                byte: 1,
                x: 50.0,
                y: 10.0,
                line_height: 18.0,
            },
            CanvasNoteGlyphPosition {
                byte: 2,
                x: 100.0,
                y: 10.0,
                line_height: 18.0,
            },
            CanvasNoteGlyphPosition {
                byte: 3,
                x: 10.0,
                y: 28.0,
                line_height: 18.0,
            },
            CanvasNoteGlyphPosition {
                byte: 4,
                x: 60.0,
                y: 28.0,
                line_height: 18.0,
            },
        ]
    }

    #[test]
    fn note_selection_is_drawn_per_visual_line() {
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(300.), px(142.)));
        let quads = canvas_note_selection_quads(&note_positions(), 1..4, bounds, 0.0);
        assert_eq!(quads.len(), 2);
        assert_eq!(f32::from(quads[0].bounds.origin.x), 50.0);
        assert_eq!(f32::from(quads[0].bounds.origin.y), 10.0);
        assert_eq!(f32::from(quads[0].bounds.size.width), 50.0);
        assert_eq!(f32::from(quads[1].bounds.origin.x), 10.0);
        assert_eq!(f32::from(quads[1].bounds.origin.y), 28.0);
        assert_eq!(f32::from(quads[1].bounds.size.width), 50.0);

        let scrolled = canvas_note_selection_quads(&note_positions(), 1..4, bounds, 12.0);
        assert_eq!(f32::from(scrolled[0].bounds.origin.y), -2.0);
        assert_eq!(f32::from(scrolled[1].bounds.origin.y), 16.0);
    }

    #[test]
    fn note_selection_at_wrap_boundary_marks_both_line_edges() {
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(300.), px(142.)));
        let quads = canvas_note_selection_quads(&note_positions(), 2..3, bounds, 0.0);
        assert_eq!(quads.len(), 2);
        assert_eq!(f32::from(quads[0].bounds.origin.x), 100.0);
        assert_eq!(f32::from(quads[0].bounds.size.width), 4.0);
        assert_eq!(f32::from(quads[1].bounds.origin.x), 10.0);
        assert_eq!(f32::from(quads[1].bounds.size.width), 4.0);
    }
}
