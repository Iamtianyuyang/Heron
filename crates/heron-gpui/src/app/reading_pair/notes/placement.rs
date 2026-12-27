use super::super::margins::NoteAnchor;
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
    Placement {
        bounds: fit(room, size, preferred),
        fallback: visible.is_none() || size.height < px(MIN_HEIGHT),
    }
}

fn fit(
    room: Bounds<Pixels>,
    size: gpui::Size<Pixels>,
    preferred: gpui::Point<Pixels>,
) -> Bounds<Pixels> {
    let origin = point(
        preferred
            .x
            .clamp(room.left(), (room.right() - size.width).max(room.left())),
        preferred
            .y
            .clamp(room.top(), (room.bottom() - size.height).max(room.top())),
    );
    Bounds::new(origin, size)
}

/// Keep a margin note at its saved position when it fits. For a new note
/// prefer below the text, then above it, with the sides as a last resort.
pub(super) fn by_frame(viewport: Bounds<Pixels>, anchor: NoteAnchor, height: Pixels) -> Placement {
    let mut editor = place(viewport, anchor.card, height);
    let visible = anchor.frame.intersect(&viewport);
    if visible.is_empty() {
        return editor;
    }
    let avoid = visible.dilate(px(INSET));
    if !editor.fallback && !editor.bounds.intersects(&visible) {
        return editor;
    }

    let room = viewport.dilate(px(-INSET));
    let size = editor.bounds.size;
    let card = (!editor.fallback).then_some(editor.bounds.origin);
    let align = card.unwrap_or(visible.origin);
    let positions = [
        point(align.x, avoid.bottom()),
        point(align.x, avoid.top() - size.height),
        point(avoid.left() - size.width, align.y),
        point(avoid.right(), align.y),
    ];
    // A large selection may fill the viewport. Minimize covered paper in
    // that case and keep all controls within the available space.
    let mut best = (f32::INFINITY, f32::INFINITY);
    for position in positions {
        let bounds = fit(room, size, position);
        let overlap = bounds.intersect(&avoid);
        let area = if overlap.is_empty() {
            0.
        } else {
            f32::from(overlap.size.width) * f32::from(overlap.size.height)
        };
        let travel = card.map_or(0., |origin| {
            f32::from(bounds.left() - origin.x).abs() + f32::from(bounds.top() - origin.y).abs()
        });
        if (area, travel) < best {
            best = (area, travel);
            editor.bounds = bounds;
            if best == (0., 0.) {
                break;
            }
        }
    }
    editor.fallback = size.height < px(MIN_HEIGHT);
    editor
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    #[test]
    fn formulas_remain_readable_while_the_note_grows() {
        let viewport = rect(224., 88., 640., 680.);
        for height in [MIN_HEIGHT, 132., MAX_HEIGHT] {
            for (top, below) in [(160., true), (672., false)] {
                let frame = rect(334., top, 456., 48.);
                let editor = by_frame(viewport, NoteAnchor { frame, card: None }, px(height));
                assert!(editor.bounds.is_contained_within(&viewport));
                assert!(!editor.fallback);
                if below {
                    assert_eq!(editor.bounds.top(), frame.bottom() + px(INSET));
                } else {
                    assert_eq!(editor.bounds.bottom(), frame.top() - px(INSET));
                }
            }
        }
    }

    #[test]
    fn preserve_unobstructed_card_and_avoid_covering_a_tall_frame() {
        let viewport = rect(240., 88., 760., 500.);
        let frame = rect(590., 100., 320., 464.);
        let mut anchor = NoteAnchor {
            frame,
            card: Some(rect(256., 320., 220., 40.)),
        };
        let saved = by_frame(
            viewport,
            NoteAnchor {
                frame,
                card: anchor.card,
            },
            px(124.),
        );
        assert_eq!(saved.bounds.origin, anchor.card.unwrap().origin);
        anchor.card = Some(rect(340., 128., 220., 40.));
        let moved = by_frame(viewport, anchor, px(MAX_HEIGHT));
        assert_eq!(moved.bounds.right(), frame.left() - px(INSET));
        assert!(moved.bounds.is_contained_within(&viewport));
        assert!(!moved.fallback);
    }

    #[test]
    fn choose_least_cover_when_no_side_is_free_and_flag_an_off_page_note() {
        let viewport = rect(0., 0., 360., 360.);
        let frame = rect(12., 42., 320., 190.);
        let editor = by_frame(viewport, NoteAnchor { frame, card: None }, px(MAX_HEIGHT));
        assert_eq!(editor.bounds.bottom(), viewport.bottom() - px(INSET));
        assert!(editor.bounds.is_contained_within(&viewport));
        assert!(!editor.fallback);
        let frame = rect(12., 550., 320., 190.);
        assert!(by_frame(viewport, NoteAnchor { frame, card: None }, px(MAX_HEIGHT)).fallback);
    }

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
