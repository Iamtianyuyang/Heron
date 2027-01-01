use std::ops::Range;
use std::path::PathBuf;

use gpui::{
    div, fill, point, prelude::*, px, relative, rgb, rgba, size, AnyElement, Bounds, Context,
    CursorStyle, Element, ElementId, ElementInputHandler, Entity, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, MouseButton, PaintQuad, ShapedLine, SharedString,
    Style, TextRun, UTF16Selection, Window,
};
use heron_app::{clamp_char_boundary as clamp_boundary, sanitize_limited};
use heron_app::{diff_rows, SnapshotDiffRow, DIFF_LINE_LIMIT};
use heron_app::{ProjectSnapshot, SnapshotChangeKind, SnapshotContext, SnapshotDiff, SnapshotPair};

use super::{
    code_font,
    design::{motion, tokens},
    next_char_boundary, offset_from_utf16, offset_to_utf16, previous_char_boundary,
    reading_pair::same_source,
    CenterView, HeronApp, Status, Tone,
};
use crate::app::shell::{rail, rail_heading, rail_item, start_view, toolbar, Workspace};

mod research_copy;

const SNAPSHOT_PAGE_SIZE: usize = 50;
const MAX_FORK_NAME_CHARS: usize = 80;
mod capture;
mod element;
mod input;
mod pair;
mod render;
mod selection;
mod state;

pub(super) use element::*;
pub(super) use state::*;
