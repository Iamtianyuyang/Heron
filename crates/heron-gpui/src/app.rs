use std::cell::{Ref, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    div, fill, img, list, point, prelude::*, px, relative, rgb, rgba, size, uniform_list,
    AnyElement, Bounds, Context, Element, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, Focusable, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, ListAlignment, ListState, PaintQuad, Pixels, Render, RenderImage, ScrollHandle,
    ShapedLine, SharedString, Style, TextRun, UTF16Selection, UniformListScrollHandle, Window,
};
use heron_app::resolve_project_path;
use heron_app::{
    code_language_label, code_symbol_kind_label, open_project, CodeMemory, CodeSymbolKind,
    PathSearchEntry, ProjectSession, RegionSearchHit, SearchHit,
};
use heron_app::{normalize_path, truncate_chars as truncate_text};

pub use heron_app::initial_project;
use heron_domain::{Link, RegionKind};
use heron_editor::{EditorDocument, Position, TextRange};
use heron_markdown::MarkdownModel;
use heron_pdf::{NormalizedRect, PageText, PdfDocument, RenderOptions, RenderedPage};
#[cfg(test)]
use heron_store::Database;
use heron_store::{HistoryEntityKind, HistoryEntry, ReadingPosition, ReadingSelection};

mod algorithms;
mod canvas;
mod canvas_input;
mod canvas_ui;
mod chrome;
mod code_outline;
pub(crate) mod design;
mod editor;
mod explorer;
mod inspector_edit;
mod mcp;
mod mcp_selection;
mod navigation;
mod pdf;
mod reading_pair;
mod reading_progress;
mod settings_page;
mod shell;
mod sidebar;
mod snapshots;
mod tex;
mod tool_motion;
mod tool_skins;
mod widgets;
mod window_close;
mod writing;

use algorithms::AlgorithmUiState;
use canvas::{CanvasSavedPosition, CanvasState};
use code_outline::{OutlineUiState, SidebarMode};
use design::tokens;
use inspector_edit::{inspector_danger_button, inspector_secondary_button, InspectorEdit};
use mcp::McpUiState;
use snapshots::SnapshotUiState;
use writing::{SavedDocumentEditor, WritingUiState};

// S0：旧色板降级为 `design::tokens` 的别名（唯一定义点在 tokens.rs）。
// Palette positions are persisted tone indices shared by blocks and wires.
const BG: u32 = tokens::BG;
const PANEL: u32 = tokens::PANEL;
const SIDEBAR: u32 = tokens::SIDEBAR;
const BORDER: u32 = tokens::LINE;
const TEXT: u32 = tokens::TEXT;
const MUTED: u32 = tokens::MUTED;
const FAINT: u32 = tokens::DISABLED;
const ACCENT: u32 = tokens::ACCENT;
const ACCENT_SOFT: u32 = tokens::ACCENT_SOFT;
const HIGHLIGHT: u32 = tokens::ACCENT_SOFT;
const ERROR: u32 = tokens::DANGER;
const WARN: u32 = tokens::WARN;
const OK: u32 = tokens::OK;
const PDF_CACHE_LIMIT: usize = 3;
// S1：编辑器行几何 / 当前行不再持有页面局部数值定义，全部指向 `tokens`。
// 名称保留为别名，因为 editor/、阅读台命中测试、粘纸几何与写作页共 80 处引用
// （p4-slice-plan.md §4 S0「被外部引用时保留别名而非删引用」）。
const EDITOR_CURRENT_LINE: u32 = tokens::CURRENT_LINE;
#[cfg(test)]
const EDITOR_LINE_HEIGHT: f32 = tokens::CODE_LINE;
const EDITOR_GUTTER_WIDTH: f32 = tokens::CODE_GUTTER;
const EDITOR_TOP_PADDING: f32 = tokens::CODE_TOP_PAD;
const EDITOR_BOTTOM_PADDING: f32 = tokens::CODE_BOTTOM_PAD;
const INSPECTOR_WIDTH: f32 = tokens::INSPECTOR_WIDTH;
const PALETTE: [u32; 8] = [
    0x3268C6, 0x087F7C, 0x7C3AED, 0xA44382, 0xC75C28, 0xAA7411, 0x328451, 0xC43E50,
];

mod actions;
mod anchors;
mod construct;
mod editor_edit;
mod editor_ime;
mod editor_input;
mod editor_text;
mod excerpt;
mod frame;
mod inspector_links;
mod keys;
mod pdf_flow;
mod project;
mod render_center;
mod render_inspector;
mod render_page;
mod render_search;
mod render_sidebar;
mod search;
mod search_input;
mod text_input;
mod toolbar;
mod types;

pub(crate) use editor_text::*;
pub(crate) use search_input::*;
pub(crate) use toolbar::*;
pub(crate) use types::*;

#[cfg(test)]
mod snapshot_tests;
#[cfg(test)]
mod tests;
