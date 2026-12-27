//! Bounded, literal source lookup for an active desktop selection task.
//! File contents always go through ProjectView's checked, contained reader.
use super::{fs, is_link_or_reparse, project_path_parts, ProjectView, MAX_CODE_BYTES};
use crate::selection_task::{source_path, source_revision};
use heron_domain::links::LinksFile;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CodeSearch {
    pub task_id: String,
    pub query: Option<String>,
    pub file: Option<String>,
    pub start: Option<usize>,
    pub end: Option<usize>,
}

pub(crate) struct TaskSources {
    project: ProjectView,
    excluded: HashSet<String>,
}

impl TaskSources {
    pub(crate) fn new(project: ProjectView, registry: &LinksFile) -> Self {
        // Do not reveal a hidden anchor indirectly via an adjacent hit.
        let visible = registry
            .regions
            .iter()
            .filter(|r| !r.muted)
            .map(|r| r.id.as_str())
            .collect::<HashSet<_>>();
        let excluded = registry
            .links
            .iter()
            .filter(|l| l.muted || l.region_id.as_deref().is_some_and(|r| !visible.contains(r)))
            .map(|l| l.code.path.to_lowercase())
            .collect();
        Self { project, excluded }
    }

    fn allowed(&self, file: &str) -> bool {
        source_path(file) && !self.excluded.contains(&file.to_lowercase())
    }

    pub(crate) fn read(&self, file: &str) -> Result<String, String> {
        if !self.allowed(file) {
            return Err("Choose a visible, supported project source under code/.".into());
        }
        self.project
            .read_code_source(file)
            .map_err(|e| e.to_string())
    }

    fn files(&self) -> (Vec<String>, bool) {
        let mut folders = vec!["code".to_string()];
        let mut files = Vec::new();
        let mut remaining = 12000usize;
        let mut incomplete = false;
        while let Some(folder) = folders.pop() {
            let path = self.project.root.join(&folder);
            if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir() && !is_link_or_reparse(&m))
                || !path
                    .canonicalize()
                    .is_ok_and(|p| p.starts_with(&self.project.root))
            {
                incomplete = true;
                continue;
            }
            let Ok(entries) = fs::read_dir(&path) else {
                incomplete = true;
                continue;
            };
            for entry in entries {
                if remaining == 0 {
                    return (files, true);
                }
                remaining -= 1;
                let Ok(entry) = entry else {
                    incomplete = true;
                    continue;
                };
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                let relative = format!("{folder}/{name}");
                if project_path_parts(&relative).is_none() {
                    continue;
                }
                let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                    incomplete = true;
                    continue;
                };
                if is_link_or_reparse(&meta) {
                    continue;
                }
                if meta.is_dir() {
                    folders.push(relative);
                } else if meta.is_file() && self.allowed(&relative) {
                    if meta.len() > MAX_CODE_BYTES {
                        incomplete = true;
                        continue;
                    }
                    files.push(relative);
                }
            }
        }
        (files, incomplete)
    }

    pub(crate) fn find(&self, input: CodeSearch) -> Result<Value, String> {
        let term = input
            .query
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .to_lowercase();
        if term.len() > 160
            || term.chars().any(char::is_control)
            || (term.is_empty() && input.file.is_none())
        {
            return Err(
                "Supply a literal query (1–160 bytes), or file and a 1-based start.".into(),
            );
        }
        let start = input.start.unwrap_or(1);
        let end = input.end.unwrap_or_else(|| start.saturating_add(31));
        if start == 0
            || start > u32::MAX as usize
            || (input.file.is_none() && input.start.is_some())
            || (input.end.is_some() && !term.is_empty())
            || end < start
            || end - start >= 80
        {
            return Err(
                "Choose a file for start. Read at most 80 lines, or omit end when searching."
                    .into(),
            );
        }
        let single = input.file.is_some();
        let (mut files, mut truncated) = match input.file {
            Some(file) => (vec![file], false),
            None => self.files(),
        };
        files.sort();
        let mut hits = Vec::new();
        let mut bytes = 0;
        let mut scanned = 0;
        'search: for path in files {
            if bytes >= 64 * 1024 * 1024 || scanned >= 2400 {
                truncated = true;
                break;
            }
            let source = match self.read(&path) {
                Ok(text) => text,
                Err(error) if single => return Err(error),
                Err(_) => {
                    truncated = true;
                    continue;
                }
            };
            bytes += source.len();
            scanned += 1;
            let revision = source_revision(&source);
            let lines = source.lines().collect::<Vec<_>>();
            if single && start > lines.len() {
                return Err("Start is past the end of the source.".into());
            }
            let mut after = 0;
            for (i, line) in lines.iter().enumerate().skip(start - 1) {
                if i < after || (!term.is_empty() && !line.to_lowercase().contains(&term)) {
                    continue;
                }
                if hits.len() == 8 {
                    truncated = true;
                    break 'search;
                }
                let (lo, hi) = if term.is_empty() {
                    (start - 1, end.min(lines.len()))
                } else {
                    (i.saturating_sub(2).max(start - 1), (i + 6).min(lines.len()))
                };
                let text = lines[lo..hi].join("\n");
                if text.len() > 8192 {
                    if term.is_empty() {
                        return Err("Range too long, choose fewer lines.".into());
                    }
                    truncated = true;
                    continue;
                }
                hits.push(json!({"file":path,"start":lo+1,"end":hi,"matchLine":i+1,"revision":revision,"text":text}));
                if term.is_empty() {
                    break;
                }
                after = hi;
            }
        }
        Ok(json!({"hits":hits,"truncated":truncated,"scannedFiles":scanned}))
    }
}
