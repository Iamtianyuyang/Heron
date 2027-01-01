use std::ops::Range;

use gpui::{
    div, fill, point, prelude::*, px, relative, rgb, rgba, size, AnyElement, App, Bounds, Context,
    CursorStyle, Element, ElementId, ElementInputHandler, Entity, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, MouseButton, PaintQuad, ShapedLine, SharedString,
    Style, TextRun, UTF16Selection, Window,
};
use heron_domain::{Link, Region, RegionKind, Role};

use super::design::tokens::{
    self, ACCENT, ACCENT_SOFT, DANGER as ERROR, DISABLED as FAINT, MUTED, PANEL, TEXT,
};
use super::{
    kind_label, next_char_boundary, offset_from_utf16, offset_to_utf16, previous_char_boundary,
    role_label, HeronApp, Tone, PALETTE,
};

use heron_app::{
    clamp_char_boundary, generate_record_id, sanitize_single_line, single_line_display,
    truncate_utf8_bytes, MAX_LABEL_BYTES, MAX_NOTE_BYTES, MAX_SUMMARY_BYTES, REGION_KINDS, ROLES,
};
pub(super) use heron_app::{InspectorEdit, InspectorField};

fn unused_region_tone(regions: &[Region]) -> u8 {
    for tone in 0..PALETTE.len() as u8 {
        if !regions.iter().any(|region| region.color == Some(tone)) {
            return tone;
        }
    }
    (regions.len() % PALETTE.len()) as u8
}

mod button;
mod edit;
mod element;
mod fields;
mod text;
pub(in crate::app) use button::*;
