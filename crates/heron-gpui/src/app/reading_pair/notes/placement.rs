use super::*;

pub(super) use crate::app::canvas_ui::NOTE_EDITOR_FOOTER_HEIGHT as FOOTER;
use crate::app::canvas_ui::{
    CANVAS_NOTE_LINE_HEIGHT as LINE_HEIGHT, CANVAS_NOTE_PADDING as INPUT_PADDING,
};

const INSET: f32 = 2. * tokens::GRID;
const WIDTH: f32 = 82. * tokens::GRID;
const MIN_HEIGHT: f32 = 23. * tokens::GRID;
const MAX_HEIGHT: f32 = 55. * tokens::GRID;
const BORDER_WIDTH: f32 = 1.;

pub(super) struct Placement {
    pub bounds: Bounds<Pixels>,
    pub fallback: bool,
}

pub(super) fn width(viewport: Bounds<Pixels>) -> Pixels {
    (viewport.size.width - px(2. * INSET)).clamp(px(0.), px(WIDTH))
}

pub(super) fn height(text: &str, width: Pixels, window: &mut Window) -> Pixels {
    let wrap = (width - px(2. * (INPUT_PADDING + BORDER_WIDTH))).max(px(60.));
    let mut height = px(2. * (INPUT_PADDING + BORDER_WIDTH) + FOOTER);
    for paragraph in text.split('\n') {
        if paragraph.len() > 1024 {
            return px(MAX_HEIGHT);
        }
        let mut line = px(LINE_HEIGHT);
        if !paragraph.is_empty() {
            let run = TextRun {
                len: paragraph.len(),
                font: gpui::font(ui_font()),
                color: rgb(tokens::TEXT).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            if let Ok(lines) = window.text_system().shape_text(
                SharedString::from(paragraph.to_owned()),
                px(12.5),
                &[run],
                Some(wrap),
                None,
            ) {
                line = lines
                    .iter()
                    .fold(px(0.), |total, wrapped| {
                        total + wrapped.size(px(LINE_HEIGHT)).height
                    })
                    .max(line);
            }
        }
        height += line;
        if height >= px(MAX_HEIGHT) {
            return px(MAX_HEIGHT);
        }
    }
    let rows = (f32::from(height) / tokens::GRID).ceil();
    px(rows * tokens::GRID).max(px(MIN_HEIGHT))
}

pub(super) fn place(
    viewport: Bounds<Pixels>,
    anchor: Option<Bounds<Pixels>>,
    height: Pixels,
) -> Placement {
    let room = viewport.dilate(px(-INSET));
    let size = size(width(viewport), height.min(room.size.height.max(px(0.))));
    let visible = anchor
        .map(|rect| rect.intersect(&viewport))
        .filter(|rect| !rect.is_empty());
    let preferred = visible.map_or(room.origin, |rect| rect.origin);
    let origin = point(
        preferred
            .x
            .clamp(room.left(), (room.right() - size.width).max(room.left())),
        preferred
            .y
            .clamp(room.top(), (room.bottom() - size.height).max(room.top())),
    );
    Placement {
        bounds: Bounds::new(origin, size),
        fallback: visible.is_none() || size.height < px(MIN_HEIGHT),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_clamps_to_visible_paper_without_moving_its_anchor() {
        let viewport = Bounds::new(point(px(224.), px(48.)), size(px(703.), px(992.)));
        let note = Bounds::new(point(px(481.), px(257.)), size(px(204.), px(40.)));
        let placed = place(viewport, Some(note), px(128.));
        assert_eq!(placed.bounds.origin, note.origin);
        assert!(!placed.fallback);
        let edge = Bounds::new(point(px(900.), px(1010.)), note.size);
        let clipped = place(viewport, Some(edge), px(MAX_HEIGHT));
        assert!(clipped.bounds.intersects(&edge));
        assert_eq!(clipped.bounds.right(), viewport.right() - px(INSET));
        assert_eq!(clipped.bounds.bottom(), viewport.bottom() - px(INSET));
        let hidden = Bounds::new(point(px(310.), px(1500.)), note.size);
        let fallback = place(viewport, Some(hidden), px(140.));
        assert!(fallback.fallback);
        assert!(fallback.bounds.is_contained_within(&viewport));
        assert_eq!(place(viewport, None, px(140.)).bounds, fallback.bounds);
        assert_eq!(
            place(viewport, Some(note), px(200.)).bounds.origin,
            note.origin
        );
    }
}
