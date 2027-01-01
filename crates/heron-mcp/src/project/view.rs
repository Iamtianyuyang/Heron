use super::candidate::*;
use super::files::*;
use super::paths::*;
use super::range::*;
use super::*;

impl ProjectView {
    /// Reload a PDF box only against the exact saved document. The metadata
    /// hash in a geometric anchor is not itself the text the reader selected.
    pub(crate) fn pdf_excerpt(&self, file: &str, area: &PageArea) -> Value {
        if !is_doc_path(file) || !file.to_ascii_lowercase().ends_with(".pdf") || area.page == 0 {
            return json!({"status":"unsupported"});
        }
        let Ok(bytes) = self.read_safe_bytes(file, MAX_PDF_BYTES) else {
            return json!({"status":"unavailable"});
        };
        if heron_store::sha256_hex(&bytes) != area.digest {
            return json!({"status":"stale"});
        }
        let Ok(document) = PdfDocument::from_shared_bytes(Arc::new(bytes)) else {
            return json!({"status":"unavailable"});
        };
        let Ok(page) = document.page_text(area.page as usize - 1) else {
            return json!({"status":"unavailable"});
        };
        let text = area_quote(&page, area);
        if text.trim().is_empty() {
            return json!({"status":"no_text"});
        }
        let excerpt = heron_domain::clip(&text, MAX_DOCUMENT_CHUNK);
        json!({"status":"exact","text":excerpt,"truncated":text!=excerpt})
    }

    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn manifest_name(&self) -> Result<String, ProjectError> {
        let bytes = self.read_safe_bytes("project.yaml", MAX_MANIFEST_BYTES)?;
        let text = utf8_text(&bytes, true)
            .map_err(|_| ProjectError::Invalid("Cannot read project.yaml.".into()))?;
        let manifest = parse_project_manifest(&text)
            .map_err(|_| ProjectError::Invalid("Cannot read project.yaml.".into()))?;
        Ok(manifest.name)
    }

    pub fn list_documents(&self) -> Result<(Vec<String>, bool), ProjectError> {
        let mut documents = Vec::new();
        let mut remaining = 4000u64;
        let mut truncated = false;
        for folder in ["papers", "theory"] {
            self.visit_documents(folder, 1, &mut remaining, &mut documents, &mut truncated)?;
        }
        documents.sort();
        Ok((documents, truncated))
    }

    pub(super) fn visit_documents(
        &self,
        folder: &str,
        depth: usize,
        remaining: &mut u64,
        documents: &mut Vec<String>,
        truncated: &mut bool,
    ) -> Result<(), ProjectError> {
        let target = self.root.join(folder);
        if !target.exists() {
            return Ok(());
        }
        if is_link_or_reparse(&fs::symlink_metadata(&target).map_err(|_| {
            ProjectError::Unavailable("Cannot inspect the project documents.".into())
        })?) {
            return Err(ProjectError::Unavailable("Links are not readable.".into()));
        }
        let mut entries = fs::read_dir(&target)
            .map_err(|_| ProjectError::Unavailable("Cannot read the project documents.".into()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| ProjectError::Unavailable("Cannot read the project documents.".into()))?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            if *remaining == 0 || documents.len() >= 200 {
                *truncated = true;
                break;
            }
            *remaining -= 1;
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let metadata = fs::symlink_metadata(entry.path()).map_err(|_| {
                ProjectError::Unavailable("Cannot inspect the project documents.".into())
            })?;
            if is_link_or_reparse(&metadata) {
                continue;
            }
            let relative = format!("{folder}/{name}");
            if metadata.is_dir() {
                if depth < 12 {
                    self.visit_documents(&relative, depth + 1, remaining, documents, truncated)?;
                }
            } else if metadata.is_file() && is_doc_path(&relative) {
                if project_path_parts(&relative).is_some() {
                    documents.push(relative);
                }
                if documents.len() >= 200 {
                    *truncated = true;
                }
            }
        }
        Ok(())
    }

    pub fn read_document(&self, file: &str, page: u64, offset: u64) -> Result<Value, ProjectError> {
        if page == 0 || !is_doc_path(file) {
            return Err(ProjectError::Invalid(
                "Choose a paper PDF or a theory PDF/Markdown file.".into(),
            ));
        }
        let pdf = file.to_ascii_lowercase().ends_with(".pdf");
        let bytes = self.read_safe_bytes(
            file,
            if pdf {
                MAX_PDF_BYTES
            } else {
                MAX_MARKDOWN_BYTES
            },
        )?;
        let digest = heron_store::sha256_hex(&bytes);
        let (body, pages) = if pdf {
            let document = PdfDocument::from_shared_bytes(Arc::new(bytes))
                .map_err(|_| ProjectError::Unavailable("Cannot read this PDF document.".into()))?;
            let pages = document.page_count();
            if page as usize > pages {
                return Err(ProjectError::Invalid("Page is out of bounds.".into()));
            }
            let text = document
                .page_text(page as usize - 1)
                .map_err(|_| {
                    ProjectError::Unavailable("Cannot extract this PDF page text.".into())
                })?
                .text();
            (text.trim().to_string(), pages as u64)
        } else {
            if page != 1 {
                return Err(ProjectError::Invalid(
                    "Markdown uses page 1. Use offset to continue.".into(),
                ));
            }
            let text = utf8_text(&bytes, true)
                .map_err(|_| ProjectError::Invalid("Document is not valid UTF-8.".into()))?;
            (text, 1)
        };
        let offset = usize::try_from(offset)
            .map_err(|_| ProjectError::Invalid("Offset is too large.".into()))?;
        let units = body.encode_utf16().collect::<Vec<_>>();
        if offset > units.len() {
            return Ok(json!({
                "file": file,
                "page": page,
                "pages": pages,
                "digest": digest,
                "text": "",
                "nextOffset": null
            }));
        }
        let end = (offset + MAX_DOCUMENT_CHUNK).min(units.len());
        let chunk = String::from_utf16_lossy(&units[offset..end]);
        let next = if end < units.len() {
            Some(end as u64)
        } else {
            None
        };
        Ok(json!({
            "file": file,
            "page": page,
            "pages": pages,
            "digest": digest,
            "text": chunk,
            "nextOffset": next
        }))
    }

    pub fn read_code_source(&self, file: &str) -> Result<String, ProjectError> {
        if !is_code_path(file) {
            return Err(ProjectError::Unsupported(
                "Unsupported project source path.".into(),
            ));
        }
        let bytes = self.read_safe_bytes(file, MAX_CODE_BYTES)?;
        utf8_text(&bytes, false)
            .map_err(|_| ProjectError::Unavailable("Source is not valid UTF-8.".into()))
    }

    pub fn resolve_link(&self, link: &Link, with_text: bool, cached_source: Option<&str>) -> Value {
        let mut out = Map::new();
        out.insert("id".into(), json!(link.id));
        out.insert("symbol".into(), json!(link.code.symbol));
        out.insert("role".into(), json!(link.role));
        out.insert("review".into(), json!(link.review));
        if with_text && !link.note.is_empty() {
            out.insert("note".into(), json!(link.note));
        }
        if !is_code_path(&link.code.path) || link.code.end < link.code.start {
            out.insert("status".into(), json!("unsupported"));
            return Value::Object(out);
        }
        let source = match cached_source {
            Some(source) => Ok(source.to_string()),
            None => self.read_code_source(&link.code.path),
        };
        let source = match source {
            Ok(source) => source,
            Err(ProjectError::NotFound(_)) => {
                out.insert("status".into(), json!("missing"));
                return Value::Object(out);
            }
            Err(_) => {
                out.insert("status".into(), json!("unavailable"));
                return Value::Object(out);
            }
        };
        let resolution = resolve_code_range(&source, &link.code);
        if resolution.status == ResolveStatus::Stale {
            out.insert("path".into(), json!(link.code.path));
            out.insert("status".into(), json!("stale"));
            return Value::Object(out);
        }
        out.insert("path".into(), json!(link.code.path));
        out.insert("start".into(), json!(resolution.start));
        out.insert("end".into(), json!(resolution.end));
        out.insert(
            "status".into(),
            json!(if resolution.status == ResolveStatus::Exact {
                "exact"
            } else {
                "moved"
            }),
        );
        let columns = verify_columns(&source, &link.code, &resolution);
        let verified = match columns {
            ColumnState::Invalid => {
                out.remove("start");
                out.remove("end");
                out.insert("status".into(), json!("stale"));
                return Value::Object(out);
            }
            ColumnState::Absent => None,
            ColumnState::Verified(columns) => Some(columns),
        };
        if let Some(columns) = &verified {
            out.insert("startColumn".into(), json!(columns.start));
            out.insert("endColumn".into(), json!(columns.end));
            if with_text && utf16_len(&columns.selection) <= 6000 {
                out.insert("selection".into(), json!(columns.selection));
            }
        }
        if with_text {
            let excerpt = normalized_lines(&source)
                .into_iter()
                .skip(resolution.start as usize - 1)
                .take((resolution.end - resolution.start + 1) as usize)
                .collect::<Vec<_>>()
                .join("\n");
            let excerpt_units = excerpt.encode_utf16().collect::<Vec<_>>();
            let truncated = excerpt_units.len() > 6000;
            let excerpt = String::from_utf16_lossy(&excerpt_units[..excerpt_units.len().min(6000)]);
            out.insert("excerpt".into(), json!(excerpt));
            out.insert("truncated".into(), json!(truncated));
        }
        Value::Object(out)
    }

    pub(super) fn read_safe_bytes(
        &self,
        relative: &str,
        max_bytes: u64,
    ) -> Result<Vec<u8>, ProjectError> {
        let parts = project_path_parts(relative)
            .ok_or_else(|| ProjectError::Invalid("Unsupported project path.".into()))?;
        let mut target = self.root.clone();
        for part in &parts {
            target.push(part);
            let metadata = fs::symlink_metadata(&target).map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    ProjectError::NotFound("Project file is missing.".into())
                } else {
                    ProjectError::Unavailable("Cannot inspect this project file.".into())
                }
            })?;
            if is_link_or_reparse(&metadata) {
                return Err(ProjectError::Unavailable("Links are not readable.".into()));
            }
        }
        let metadata = fs::symlink_metadata(&target)
            .map_err(|_| ProjectError::Unavailable("Cannot inspect this project file.".into()))?;
        if !metadata.is_file() {
            return Err(ProjectError::Invalid(
                "Expected a regular project file.".into(),
            ));
        }
        if metadata.len() > max_bytes {
            return Err(ProjectError::Unavailable(
                "File exceeds MCP read limits.".into(),
            ));
        }
        let initial_modified = metadata
            .modified()
            .map_err(|_| ProjectError::Unavailable("Cannot inspect this project file.".into()))?;
        let canonical = fs::canonicalize(&target)
            .map_err(|_| ProjectError::Unavailable("Cannot resolve this project file.".into()))?;
        if !canonical.starts_with(&self.root) {
            return Err(ProjectError::Unavailable("Path leaves the project.".into()));
        }
        let file = File::open(&canonical)
            .map_err(|_| ProjectError::Unavailable("Cannot open this project file.".into()))?;
        let opened = file_state(&file)?;
        if opened.len > max_bytes {
            return Err(ProjectError::Unavailable(
                "File exceeds MCP read limits.".into(),
            ));
        }
        if opened.len != metadata.len() || opened.modified != initial_modified {
            return Err(changed_error());
        }
        read_checked_file(&target, &canonical, file, &opened, max_bytes)
    }
}
