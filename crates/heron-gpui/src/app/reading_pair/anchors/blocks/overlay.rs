use super::*;
use code_resize::{ResizeBand, ResizeEdge, ResizeHandle};
use density::Stroke;
use gpui::{CursorStyle, Hitbox, HitboxBehavior};
use heron_app::associations::Hit as AssociationHit;
use heron_app::StrokeMode;
use heron_domain::LinksFile;
use paths::Curve;
use ports::{CustomPortSelection, Endpoint, FrameKey, Port, PortKey};

mod counts;
mod feedback;
mod landing;
mod replay;
pub(in crate::app::reading_pair::anchors) use feedback::Callout;
pub(super) use feedback::Glyph;
pub(super) use feedback::Snap;
pub(super) use replay::WireLayer;

#[derive(Default)]
pub(in crate::app::reading_pair::anchors) struct Overlay {
    pub(super) bundle_plan: bundle::Plan,
    pub(super) bundle_handles: Vec<(usize, Hitbox)>,
    pub(super) bundling: bool,
    pub(super) bundle_routes: HashMap<String, Route>,
    pub(super) merged_ids: std::collections::HashSet<String>,
    pub(super) ports: Vec<Port>,
    pub(super) keys: Vec<PortKey>,
    pub(super) wires: Vec<Wire>,
    detours: HashMap<(PortKey, PortKey), Route>,
    pub(super) review: Option<Route>,
    pub(super) handles: Vec<(usize, Hitbox)>,
    port_hit_areas: Vec<Bounds<Pixels>>,
    pub(super) strip: Option<Hitbox>,
    pub(super) wire_tool: bool,
    pub(super) offer_sides: bool,
    pub(super) side_obstacles: Vec<Bounds<Pixels>>,
    pub(super) targets: Vec<Hitbox>,
    pub(super) preview_strokes: bool,
    pub(super) related: Vec<bool>,
    pub(super) progressive: bool,
    crowded: bool,
    passive_ports: bool,
    counts: Vec<counts::Label>,
    code_lines: Vec<u32>,
    prepared: Option<(Range<usize>, AnyElement)>,
    pub(super) resize_handles: Vec<ResizeHandle>,
    pub(super) resize_bands: Vec<ResizeBand>,
    pub(super) resize_hovered: Option<(FrameKey, ResizeEdge)>,
    pub(super) leads: Vec<Lead>,
    destinations: Vec<Destination>,
}

pub(super) struct Lead {
    hit: Option<AssociationHit>,
    pub(super) paper: usize,
    pub(super) label: String,
    pub(super) color: u32,
}

pub(in crate::app) struct Destination {
    from: gpui::Point<Pixels>,
    to: gpui::Point<Pixels>,
    line: gpui::ShapedLine,
    bounds: Bounds<Pixels>,
    ink: gpui::Hsla,
    action: Option<(Hitbox, AssociationHit)>,
}

/// Stack endpoint rows in the gap, keeping them apart and inside the band.
fn place_lead_rows(preferred: &[f32], top: f32, bottom: f32, gap: f32) -> Vec<f32> {
    let mut order: Vec<usize> = (0..preferred.len()).collect();
    order.sort_by(|a, b| preferred[*a].total_cmp(&preferred[*b]));
    let mut rows = vec![top; preferred.len()];
    let mut cursor = top;
    for &index in &order {
        let y = preferred[index].max(cursor).min(bottom);
        rows[index] = y;
        cursor = y + gap;
    }
    let mut below = bottom;
    for &index in order.iter().rev() {
        rows[index] = rows[index].min(below);
        below = rows[index] - gap;
    }
    rows
}

mod destinations;
mod ink;
mod layout;
mod paint;
mod plan;
pub(in crate::app::reading_pair::anchors::blocks) use plan::*;

#[cfg(test)]
mod lead_tests;
