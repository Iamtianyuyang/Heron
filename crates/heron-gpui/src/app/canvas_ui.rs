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

mod editor;
mod paint;
mod prepaint;
mod surface;

#[cfg(test)]
mod tests;
