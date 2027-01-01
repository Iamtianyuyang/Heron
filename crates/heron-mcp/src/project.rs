pub(crate) mod code_search;

use std::fmt;
use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use heron_domain::parse_project_manifest;
use heron_domain::{CodeAnchor, Link, PageArea};
use heron_pdf::{NormalizedRect, PageText, PdfDocument};
use serde_json::{json, Map, Value};

pub(crate) use heron_exec::is_link_or_reparse;

pub const MAX_DOCUMENT_CHUNK: usize = 8_000;
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_MARKDOWN_BYTES: u64 = 2 * 1024 * 1024;
const MAX_CODE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_PDF_BYTES: u64 = 32 * 1024 * 1024;
const MAX_CANDIDATE_EXCERPT: usize = 4000;
const MAX_CANDIDATE_TEXT: usize = 1024;

#[derive(Debug)]
pub enum ProjectError {
    NotFound(String),
    Unavailable(String),
    Invalid(String),
    Unsupported(String),
}

impl fmt::Display for ProjectError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(message)
            | Self::Unavailable(message)
            | Self::Invalid(message)
            | Self::Unsupported(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for ProjectError {}

#[derive(Clone)]
pub struct ProjectView {
    root: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileState {
    identity: (u64, u64),
    links: u32,
    len: u64,
    modified: SystemTime,
}

pub fn area_rect(area: &PageArea) -> NormalizedRect {
    const UNIT: f32 = 1_000_000.;
    NormalizedRect {
        x: area.left as f32 / UNIT,
        y: area.top as f32 / UNIT,
        width: area.right.saturating_sub(area.left) as f32 / UNIT,
        height: area.bottom.saturating_sub(area.top) as f32 / UNIT,
    }
}

pub fn area_quote(page: &PageText, area: &PageArea) -> String {
    page.lines_in_rect(area_rect(area))
        .into_iter()
        .map(|row| row.text)
        .collect::<Vec<_>>()
        .join("\n")
}

mod candidate;
mod files;
mod paths;
mod range;
mod view;

pub use candidate::{utf16_len, validate_candidate};
pub use paths::{is_code_path, is_doc_path, is_review_source, project_path_parts};
pub use range::keeps_outside_selection;
pub(crate) use range::{is_identifier_continue, is_identifier_start};

#[cfg(test)]
mod tests;
