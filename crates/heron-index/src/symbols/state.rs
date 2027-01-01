use super::*;

use super::resolve::*;

#[derive(Clone)]
pub(super) enum ReferenceError {
    Unlinked(String),
    Aggregate(String),
}

pub(super) struct IndexState<'a> {
    pub(super) root: &'a Path,
    pub(super) limits: Limits,
    pub(super) diagnostics: Vec<IndexDiagnostic>,
    pub(super) theory_cache: HashMap<PathBuf, Result<Arc<HashSet<String>>, ReferenceError>>,
    pub(super) validation_cache: HashMap<PathBuf, Result<Arc<HashSet<String>>, ReferenceError>>,
    pub(super) read_budget: ReadBudget,
    pub(super) ast_nodes: usize,
    #[cfg(test)]
    pub(super) reference_reads: usize,
}

impl<'a> IndexState<'a> {
    pub(super) fn new(root: &'a Path, limits: Limits, diagnostics: Vec<IndexDiagnostic>) -> Self {
        Self {
            root,
            limits,
            diagnostics,
            theory_cache: HashMap::new(),
            validation_cache: HashMap::new(),
            read_budget: ReadBudget::new(&limits),
            ast_nodes: 0,
            #[cfg(test)]
            reference_reads: 0,
        }
    }

    pub(super) fn diagnostic(&mut self, path: impl Into<String>, reason: impl Into<String>) {
        self.diagnostics.push(IndexDiagnostic {
            path: path.into(),
            reason: reason.into(),
        });
    }

    pub(super) fn note_ast_node(&mut self, relative_path: &str) -> Result<(), String> {
        self.ast_nodes += 1;
        if self.ast_nodes > self.limits.max_ast_nodes {
            return Err(format!(
                "`{relative_path}` exceeds the {} AST node limit",
                self.limits.max_ast_nodes
            ));
        }
        Ok(())
    }

    pub(super) fn confine(&self, path: &str, kind: &str) -> Result<PathBuf, String> {
        let canonical = self
            .root
            .join(path)
            .canonicalize()
            .map_err(|_| format!("{kind} `{path}` not found"))?;
        if !canonical.starts_with(self.root) {
            return Err(format!("{kind} `{path}` escapes the plugin directory"));
        }
        Ok(canonical)
    }

    pub(super) fn theory_slugs(
        &mut self,
        path: &str,
    ) -> Result<Arc<HashSet<String>>, ReferenceError> {
        let canonical = self
            .confine(path, "theory file")
            .map_err(ReferenceError::Unlinked)?;
        if let Some(cached) = self.theory_cache.get(&canonical) {
            return cached.clone();
        }
        let result = self
            .read_reference(&canonical, path, "theory file")
            .map(|text| Arc::new(heading_slugs(&text)));
        self.theory_cache.insert(canonical, result.clone());
        result
    }

    /// A PDF theory document is linked by existence only: it is never decoded
    /// as text and its anchor, if any, is not checked.
    pub(super) fn theory_pdf(&mut self, path: &str) -> Result<(), String> {
        let canonical = self.confine(path, "theory file")?;
        let metadata =
            fs::metadata(&canonical).map_err(|_| format!("theory file `{path}` not found"))?;
        if !metadata.is_file() {
            return Err(format!("theory file `{path}` is not a regular file"));
        }
        Ok(())
    }

    pub(super) fn validation_functions(
        &mut self,
        path: &str,
    ) -> Result<Arc<HashSet<String>>, ReferenceError> {
        let canonical = self
            .confine(path, "test file")
            .map_err(ReferenceError::Unlinked)?;
        if let Some(cached) = self.validation_cache.get(&canonical) {
            return cached.clone();
        }
        let result = self
            .read_reference(&canonical, path, "test file")
            .map(|text| Arc::new(collect_function_names(&text)));
        self.validation_cache.insert(canonical, result.clone());
        result
    }

    pub(super) fn read_reference(
        &mut self,
        canonical: &Path,
        reference: &str,
        kind: &str,
    ) -> Result<String, ReferenceError> {
        #[cfg(test)]
        {
            self.reference_reads += 1;
        }
        let read = read_bounded_path(canonical, self.limits.reference_file_bytes);
        let bytes_read = match &read {
            Ok(bytes) => bytes.len() as u64,
            Err(error) => error.bytes_read(),
        };
        self.read_budget
            .charge(bytes_read, reference)
            .map_err(ReferenceError::Aggregate)?;
        let bytes = read.map_err(|error| {
            let reason = match error {
                BoundedReadError::TooLarge { .. } => format!(
                    "{kind} `{reference}` exceeds the {} limit",
                    limit_label(self.limits.reference_file_bytes)
                ),
                BoundedReadError::NotRegularFile => {
                    format!("{kind} `{reference}` is not a regular file")
                }
                BoundedReadError::Io { .. } => {
                    format!("{kind} `{reference}` is not readable as text")
                }
            };
            ReferenceError::Unlinked(reason)
        })?;
        String::from_utf8(bytes).map_err(|_| {
            ReferenceError::Unlinked(format!("{kind} `{reference}` is not readable as text"))
        })
    }
}

/// Count every tree-sitter node, named and anonymous, including the root, and
/// check the depth of the complete syntax tree. The node budget is shared by
/// all files in one index call; declaration collection does not add to it.
pub(super) fn check_ast_bounds(
    root: Node<'_>,
    relative_path: &str,
    state: &mut IndexState<'_>,
) -> Result<(), String> {
    let mut cursor = root.walk();
    let mut depth = 0_usize;
    loop {
        if depth > state.limits.max_ast_depth {
            return Err(format!(
                "`{relative_path}` exceeds the {} AST nesting limit",
                state.limits.max_ast_depth
            ));
        }
        state.note_ast_node(relative_path)?;
        if cursor.goto_first_child() {
            depth += 1;
            continue;
        }
        loop {
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                return Ok(());
            }
            depth -= 1;
        }
    }
}
