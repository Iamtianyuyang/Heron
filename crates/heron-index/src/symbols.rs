use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use heron_domain::relative_path;
use tree_sitter::{Node, Parser, Tree};

use crate::slug::{heading_slugs, slugify};
use crate::walk::{
    collect_files, limit_label, read_bounded_path, BoundedReadError, Limits, ReadBudget,
};
use crate::{IndexDiagnostic, IndexResult};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkStatus {
    Linked,
    Unlinked(String),
}

#[derive(Debug, Clone)]
pub struct TheoryLink {
    pub reference: String,
    pub path: String,
    pub anchor: Option<String>,
    pub status: LinkStatus,
}

#[derive(Debug, Clone)]
pub struct ValidationLink {
    pub reference: String,
    pub path: String,
    pub function: Option<String>,
    pub status: LinkStatus,
}

#[derive(Debug, Clone)]
pub struct Symbol {
    pub relative_path: String,
    pub qualified_name: String,
    pub start_line: u32,
    pub end_line: u32,
    pub docstring: Option<String>,
    pub theory: Vec<TheoryLink>,
    pub validation: Vec<ValidationLink>,
}

pub fn index_plugin(root: &Path) -> Result<IndexResult<Symbol>, String> {
    Ok(index_plugin_with(root, Limits::default())?.result)
}

#[derive(Debug)]
struct IndexRun {
    result: IndexResult<Symbol>,
    #[cfg(test)]
    reference_reads: usize,
}

fn index_plugin_with(root: &Path, limits: Limits) -> Result<IndexRun, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("cannot resolve the plugin root: {error}"))?;
    let mut diagnostics = Vec::new();
    let files = collect_files(
        &root,
        &limits,
        &heron_domain::is_index_excluded_dir,
        &is_python_source,
        &mut diagnostics,
    )?;
    let mut state = IndexState::new(&root, limits, diagnostics);
    let mut symbols = Vec::new();
    for file in files {
        let relative = relative_path(&root, &file);
        let read = read_bounded_path(&file, limits.source_file_bytes);
        let bytes_read = match &read {
            Ok(bytes) => bytes.len() as u64,
            Err(error) => error.bytes_read(),
        };
        state.read_budget.charge(bytes_read, &relative)?;
        let bytes = match read {
            Ok(bytes) => bytes,
            Err(BoundedReadError::TooLarge { .. }) => {
                state.diagnostic(
                    relative,
                    format!(
                        "exceeds the {} source file limit",
                        limit_label(limits.source_file_bytes)
                    ),
                );
                continue;
            }
            Err(BoundedReadError::NotRegularFile) => {
                state.diagnostic(relative, "not a regular file");
                continue;
            }
            Err(BoundedReadError::Io { error, .. }) => {
                state.diagnostic(relative, format!("cannot read: {error}"));
                continue;
            }
        };
        let source = match String::from_utf8(bytes) {
            Ok(source) => source,
            Err(_) => {
                state.diagnostic(relative, "not valid UTF-8".to_string());
                continue;
            }
        };
        let tree = match parse(&source) {
            Ok(tree) => tree,
            Err(error) => {
                state.diagnostic(relative, format!("parse failed: {error}"));
                continue;
            }
        };
        check_ast_bounds(tree.root_node(), &relative, &mut state)?;
        collect_symbols(
            tree.root_node(),
            source.as_bytes(),
            &relative,
            &mut state,
            &mut symbols,
        )?;
    }
    symbols.sort_by(|left, right| {
        left.relative_path
            .cmp(&right.relative_path)
            .then(left.start_line.cmp(&right.start_line))
    });
    #[cfg(test)]
    let reference_reads = state.reference_reads;
    let diagnostics = state.diagnostics;
    Ok(IndexRun {
        result: IndexResult {
            symbols,
            diagnostics,
        },
        #[cfg(test)]
        reference_reads,
    })
}

fn is_python_source(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case("py"))
}

fn parse(source: &str) -> Result<Tree, String> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .map_err(|error| error.to_string())?;
    parser
        .parse(source, None)
        .ok_or_else(|| "parse returned no tree".to_string())
}

mod collect;
mod resolve;
mod state;
use collect::*;
use state::*;

#[cfg(test)]
mod tests;
