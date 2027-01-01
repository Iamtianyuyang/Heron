use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::Bounds;
use heron_domain::{CodeAnchor, CodeBlock, Link, Region};

use super::normalize_path;

pub(super) const CANVAS_SHEET_PADDING: f32 = 16.0;
pub(super) const CANVAS_NARROW_WIDTH: f32 = 680.0;
pub(super) const CANVAS_MOVE_THRESHOLD: f32 = 4.0;
pub(super) const CANVAS_RESIZE_THRESHOLD: f32 = 3.0;
pub(super) const CANVAS_HANDLE_HIT_SIZE: f32 = 24.0;
pub(super) const CANVAS_PORT_HIT_RADIUS: f32 = 12.0;
pub(super) const CANVAS_WIRE_HIT_WIDTH: f32 = 12.0;
pub(super) const CANVAS_MIN_CARD_WIDTH: f32 = 180.0;
pub(super) const CANVAS_MIN_CARD_HEIGHT: f32 = 72.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct CanvasPoint {
    pub x: f32,
    pub y: f32,
}

impl CanvasPoint {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn shifted(self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
        }
    }

    pub fn distance(self, other: Self) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        (dx * dx + dy * dy).sqrt()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct CanvasRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl CanvasRect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    pub fn center(self) -> CanvasPoint {
        CanvasPoint::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn contains(self, point: CanvasPoint) -> bool {
        point.x >= self.x
            && point.x <= self.right()
            && point.y >= self.y
            && point.y <= self.bottom()
    }

    pub fn intersects(self, other: Self) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }

    pub fn shifted(self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }

    pub fn inset(self, amount: f32) -> Self {
        Self {
            x: self.x + amount,
            y: self.y + amount,
            width: (self.width - amount * 2.0).max(0.0),
            height: (self.height - amount * 2.0).max(0.0),
        }
    }

    pub fn area(self) -> f32 {
        self.width.max(0.0) * self.height.max(0.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct CanvasViewport {
    pub width: u32,
    pub height: u32,
}

impl CanvasViewport {
    pub fn is_narrow(self) -> bool {
        (self.width as f32) < CANVAS_NARROW_WIDTH
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct CanvasBounds {
    pub origin_x: f32,
    pub origin_y: f32,
    pub width: f32,
    pub height: f32,
}

impl CanvasBounds {
    pub fn from_bounds(bounds: Bounds<gpui::Pixels>) -> Self {
        Self {
            origin_x: f32::from(bounds.origin.x),
            origin_y: f32::from(bounds.origin.y),
            width: f32::from(bounds.size.width).max(1.0),
            height: f32::from(bounds.size.height).max(1.0),
        }
    }

    pub fn local_point(self, window_x: f32, window_y: f32) -> CanvasPoint {
        CanvasPoint::new(window_x - self.origin_x, window_y - self.origin_y)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CanvasTarget {
    Region { id: String },
    LinkNote { link_id: String },
}

impl CanvasTarget {
    pub fn note_key(&self) -> Option<String> {
        match self {
            Self::Region { id } => Some(id.clone()),
            Self::LinkNote { link_id } => Some(format!("link-note:{link_id}")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CanvasMenuSubject {
    Target(CanvasTarget),
    Link { link_id: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CanvasCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl CanvasCorner {
    pub fn is_left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft)
    }

    pub fn is_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight)
    }

    pub fn point(self, rect: CanvasRect) -> CanvasPoint {
        match self {
            Self::TopLeft => CanvasPoint::new(rect.x, rect.y),
            Self::TopRight => CanvasPoint::new(rect.right(), rect.y),
            Self::BottomLeft => CanvasPoint::new(rect.x, rect.bottom()),
            Self::BottomRight => CanvasPoint::new(rect.right(), rect.bottom()),
        }
    }
}

pub(super) const CANVAS_CORNERS: [CanvasCorner; 4] = [
    CanvasCorner::TopLeft,
    CanvasCorner::TopRight,
    CanvasCorner::BottomLeft,
    CanvasCorner::BottomRight,
];

#[derive(Clone, Debug, PartialEq)]
pub(super) enum CanvasHit {
    EditButton {
        target: CanvasTarget,
    },
    ResizeHandle {
        target: CanvasTarget,
        corner: CanvasCorner,
    },
    Port {
        region_id: String,
    },
    CodePort {
        key: String,
    },
    Wire {
        link_id: String,
    },
    CodeCard {
        key: String,
    },
    LinkNote {
        link_id: String,
    },
    Region {
        id: String,
    },
    Empty,
}

#[derive(Clone, Debug)]
pub(super) struct CanvasRegionBox {
    pub id: String,
    pub parent_id: Option<String>,
    pub label: String,
    pub summary: String,
    pub kind: String,
    pub color: u8,
    pub stale: bool,
    pub rect: CanvasRect,
    pub auto_rect: CanvasRect,
    pub output_port: CanvasPoint,
    pub edit_button: CanvasRect,
    pub summary_lines: usize,
}

#[derive(Clone, Debug)]
pub(super) struct CanvasCodeBox {
    pub key: String,
    pub title: String,
    pub snippet: String,
    pub rect: CanvasRect,
    pub input_port: CanvasPoint,
    pub snippet_lines: usize,
}

#[derive(Clone, Debug)]
pub(super) struct CanvasNoteBox {
    pub key: String,
    pub link_id: String,
    pub text: String,
    pub role: String,
    pub color: u8,
    pub stale: bool,
    pub rect: CanvasRect,
    pub auto_rect: CanvasRect,
    pub edit_button: CanvasRect,
    pub text_lines: usize,
}

#[derive(Clone, Debug)]
pub(super) struct CanvasWire {
    pub link_id: String,
    pub region_id: String,
    pub code_key: String,
    pub from: CanvasPoint,
    pub to: CanvasPoint,
    pub color: u8,
    pub has_note: bool,
}

#[derive(Clone, Debug)]
pub(super) struct CanvasBaseScene {
    pub viewport: CanvasViewport,
    pub sheet: CanvasRect,
    pub narrow: bool,
    pub content_height: f32,
    pub regions: Vec<CanvasRegionBox>,
    pub code_cards: Vec<CanvasCodeBox>,
    pub notes: Vec<CanvasNoteBox>,
    pub wires: Vec<CanvasWire>,
    region_indices: HashMap<String, usize>,
    code_indices: HashMap<String, usize>,
}

mod base_scene;
mod layout;
mod state;
pub(super) use base_scene::*;
pub(super) use layout::*;
pub(super) use state::*;

pub(super) fn nearest_glyph_position(
    positions: &[CanvasNoteGlyphPosition],
    point: CanvasPoint,
) -> usize {
    let Some(line_y) = positions
        .iter()
        .min_by(|left, right| {
            let left_delta = (left.y + left.line_height * 0.5 - point.y).abs();
            let right_delta = (right.y + right.line_height * 0.5 - point.y).abs();
            left_delta.total_cmp(&right_delta)
        })
        .map(|position| position.y)
    else {
        return 0;
    };
    positions
        .iter()
        .filter(|position| (position.y - line_y).abs() < 0.5)
        .min_by(|left, right| {
            (left.x - point.x)
                .abs()
                .total_cmp(&(right.x - point.x).abs())
        })
        .map_or(0, |position| position.byte)
}

#[cfg(test)]
mod tests;
