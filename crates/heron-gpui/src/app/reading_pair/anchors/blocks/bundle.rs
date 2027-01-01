use super::*;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

const HISTORY: usize = 32;
const LAYOUT_VERSION: u8 = 1;
const LANE_STEP: f32 = 6.0;
const EDGE_INSET: f32 = 18.0;
const MIN_SHARED_X: f32 = 40.0;
const MAX_Y_GAP: f32 = 100.0;
const AUTO_GAP_Y: f32 = 28.0;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub(super) enum Style {
    #[default]
    Auto,
    Plain,
    Parallel,
    Merged,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app::reading_pair::anchors::blocks) enum Kind {
    Manual,
    Auto,
    Chunk,
}

#[derive(Clone)]
pub(super) struct Span {
    pub id: String,
    pub a: Point<Pixels>,
    pub b: Point<Pixels>,
}

#[derive(Clone)]
pub(super) struct Group {
    pub ids: Vec<String>,
    pub center: Point<Pixels>,
    pub pinned: bool,
    pub merged: bool,
}

#[derive(Clone, Default)]
pub(super) struct Plan {
    pub groups: Vec<Group>,
    pub lanes: HashMap<String, Pixels>,
}

#[derive(Clone)]
pub(in crate::app::reading_pair::anchors::blocks) struct Tie {
    pub(in crate::app::reading_pair::anchors::blocks) ids: Vec<String>,
    pub(in crate::app::reading_pair::anchors::blocks) center: Point<Pixels>,
    pub(in crate::app::reading_pair::anchors::blocks) pinned: bool,
}

#[derive(Clone)]
pub(in crate::app::reading_pair::anchors::blocks) struct Snapshot {
    pub(in crate::app::reading_pair::anchors::blocks) style: Style,
    pub(in crate::app::reading_pair::anchors::blocks) manual: Vec<Tie>,
    pub(in crate::app::reading_pair::anchors::blocks) pins: Vec<Tie>,
    pub(in crate::app::reading_pair::anchors::blocks) excluded: Vec<String>,
}

/// Compact persisted bundle layout. The current layout keeps the v1 field
/// names through [`SnapshotDto`], which also describes each undo and redo
/// entry. Selection, tying and in-flight gestures are deliberately absent;
/// only retained choices and their history travel between sessions.
#[derive(Serialize, Deserialize)]
pub(in crate::app::reading_pair::anchors::blocks) struct LayoutDto {
    pub(in crate::app::reading_pair::anchors::blocks) v: u8,
    #[serde(flatten)]
    pub(in crate::app::reading_pair::anchors::blocks) current: SnapshotDto,
    #[serde(default)]
    pub(in crate::app::reading_pair::anchors::blocks) undo: Vec<SnapshotDto>,
    #[serde(default)]
    pub(in crate::app::reading_pair::anchors::blocks) redo: Vec<SnapshotDto>,
}

/// One flat layout state: a current snapshot or a single history entry. It is
/// never recursive, so a history entry cannot carry its own stacks.
#[derive(Serialize, Deserialize)]
pub(in crate::app::reading_pair::anchors::blocks) struct SnapshotDto {
    pub(in crate::app::reading_pair::anchors::blocks) style: u8,
    pub(in crate::app::reading_pair::anchors::blocks) manual: Vec<TieDto>,
    pub(in crate::app::reading_pair::anchors::blocks) pins: Vec<TieDto>,
    pub(in crate::app::reading_pair::anchors::blocks) excluded: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub(in crate::app::reading_pair::anchors::blocks) struct TieDto {
    pub(in crate::app::reading_pair::anchors::blocks) ids: Vec<String>,
    pub(in crate::app::reading_pair::anchors::blocks) x: f32,
    pub(in crate::app::reading_pair::anchors::blocks) y: f32,
    pub(in crate::app::reading_pair::anchors::blocks) pinned: bool,
}

#[derive(Default)]
pub(super) struct State {
    pub style: Style,
    pub tying: bool,
    pub selected: Vec<String>,
    pub(in crate::app::reading_pair::anchors::blocks) manual: Vec<Tie>,
    pub(in crate::app::reading_pair::anchors::blocks) pins: Vec<Tie>,
    pub(in crate::app::reading_pair::anchors::blocks) excluded: Vec<String>,
    pub(in crate::app::reading_pair::anchors::blocks) undo: Vec<Snapshot>,
    pub(in crate::app::reading_pair::anchors::blocks) redo: Vec<Snapshot>,
}

mod dto;
mod emit;
mod geometry;
mod state;

#[cfg(test)]
mod tests;
