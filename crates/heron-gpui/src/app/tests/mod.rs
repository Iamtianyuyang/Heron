use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{size, Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};
use heron_app::{
    clean_markdown, code_language_label, code_symbol_kind_label, AlgorithmStatusFilter,
    CodeSymbolKind, CodeSymbolLanguage, ModuleStatus, Outline, OutlineSymbol,
    DRAFT_CONFLICT_MESSAGE, DRAFT_EXISTS_MESSAGE, INVALID_DRAFT_TITLE_MESSAGE,
};
use heron_domain::links_yaml;
use heron_domain::{CodeBlock, Evidence, LinksFile, PageArea, RegionKind, Role, LINKS_PATH};
use heron_markdown::BlockKind;

use super::algorithms::{CandidateLookupResult, CandidateSource};
use super::code_outline::OutlineProvider;
use super::*;

use fixtures::{tempdir, TempDir};

#[path = "../../../../test_support/channel.rs"]
mod channel;
pub(super) mod fixtures;
mod settings_page;
pub(super) mod tab_navigation;

pub(super) struct Fixture {
    _temp: TempDir,
    pub(super) project: PathBuf,
    pub(super) data: PathBuf,
}

mod support;
pub(crate) use support::*;

mod algorithms_view;
mod canvas_nesting;
mod canvas_notes;
mod canvas_resize;
mod canvas_rewire;
mod canvas_wires;
mod code_outline_view;
mod editor_input;
mod editor_scroll;
mod inspector_forms;
mod mcp_warning;
mod preserves_draft;
mod project_picker;
mod registry_flow;
mod writing_view;
