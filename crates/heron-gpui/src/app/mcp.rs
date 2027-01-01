use heron_app::clamp_char_boundary;
use heron_app::sanitize_single_line;

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{
    div, fill, point, prelude::*, px, relative, rgb, rgba, size, AnyElement, Bounds, Context,
    CursorStyle, Element, ElementId, ElementInputHandler, Entity, FontWeight, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, MouseButton, PaintQuad, ShapedLine, SharedString,
    Style, TextRun, UTF16Selection, Window,
};
use heron_domain::{encode_selection_material, CurrentSelectionSnapshot};
use heron_domain::{Region, Review};
use heron_mcp::{inspect_pairing, DesktopChannel, DesktopMaterial, DesktopSnapshot};
use heron_mcp::{spawn as spawn_mcp_worker, McpCommand, McpEvent, McpWorker};

use super::design::tokens;
use super::mcp_selection::{code_origin_label, link_origin_label, theory_origin_label};
use super::widgets::ButtonKind;
use super::{
    next_char_boundary, offset_from_utf16, offset_to_utf16, previous_char_boundary, HeronApp,
};
use heron_mcp::SelectionTask;

pub(super) use super::widgets::action_button;

mod actions;
mod ask;
mod connection;
mod helpers;
mod input;
mod render;
mod request;
mod review;
mod setup;
mod state;

pub(crate) use helpers::*;
pub(super) use review::{reading_summary, ReviewedBox};
pub(crate) use state::*;
