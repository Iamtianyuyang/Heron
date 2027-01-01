//! `algorithms` 的这一部分：从 `algorithms.rs` 原样切出，只是换了位置。

use super::*;
pub(crate) fn module_name(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    if name.to_ascii_lowercase().ends_with(".py") {
        name[..name.len() - 3].to_string()
    } else {
        name.to_string()
    }
}

pub(crate) fn dedupe_theory(references: Vec<TheoryReference>) -> Vec<TheoryReference> {
    let mut seen = HashSet::new();
    references
        .into_iter()
        .filter(|reference| seen.insert(reference.reference.clone()))
        .collect()
}

pub(crate) fn dedupe_validation(references: Vec<ValidationReference>) -> Vec<ValidationReference> {
    let mut seen = HashSet::new();
    references
        .into_iter()
        .filter(|reference| seen.insert(reference.reference.clone()))
        .collect()
}

pub(crate) fn module_status(
    theory: &[TheoryReference],
    validation: &[ValidationReference],
) -> (ModuleStatus, Vec<String>) {
    let mut missing = Vec::new();
    let resolved_theory = theory.iter().any(|item| item.state == LinkState::Resolved);
    let resolved_validation = validation
        .iter()
        .any(|item| item.state == LinkState::Resolved);
    let broken = theory.iter().any(|item| item.state != LinkState::Resolved)
        || validation
            .iter()
            .any(|item| item.state != LinkState::Resolved);
    if theory.is_empty() {
        missing.push("缺少理论引用".to_string());
    }
    if validation.is_empty() {
        missing.push("缺少验证入口".to_string());
    }
    if !theory.is_empty() && !resolved_theory {
        missing.push("理论引用均未解析".to_string());
    }
    if !validation.is_empty() && !resolved_validation {
        missing.push("验证入口均未解析".to_string());
    }
    if broken {
        missing.push("存在失效引用".to_string());
    }
    if theory.is_empty() && validation.is_empty() {
        return (ModuleStatus::Pending, missing);
    }
    if resolved_theory && resolved_validation && !broken {
        return (ModuleStatus::Linked, missing);
    }
    (ModuleStatus::Partial, missing)
}

pub(crate) fn cap_module_references(interfaces: Vec<ParsedPythonInterface>) -> CappedInterfaces {
    let mut remaining = MAX_REFERENCES_PER_MODULE;
    let mut surplus = 0usize;
    let mut capped = Vec::with_capacity(interfaces.len());
    for mut item in interfaces {
        let theory_keep = item.theory.len().min(remaining);
        let theory_dropped = item.theory.len() - theory_keep;
        item.theory.truncate(theory_keep);
        remaining -= theory_keep;
        let validation_keep = item.validation.len().min(remaining);
        let validation_dropped = item.validation.len() - validation_keep;
        item.validation.truncate(validation_keep);
        remaining -= validation_keep;
        surplus += item.reference_surplus + theory_dropped + validation_dropped;
        capped.push(item);
    }
    CappedInterfaces {
        interfaces: capped,
        surplus,
    }
}

pub(crate) fn collect_project_entries(root: &Path) -> Vec<AlgorithmTreeEntry> {
    let mut entries = Vec::new();
    let mut truncated = false;
    walk_project_tree(root, root, 0, &mut entries, &mut truncated);
    entries
}

pub(crate) fn walk_project_tree(
    root: &Path,
    directory: &Path,
    depth: usize,
    entries: &mut Vec<AlgorithmTreeEntry>,
    truncated: &mut bool,
) {
    if entries.len() >= MAX_TREE_ENTRIES {
        *truncated = true;
        return;
    }
    let Ok(read) = fs::read_dir(directory) else {
        *truncated = true;
        return;
    };
    let mut children = Vec::new();
    for entry in read {
        let Ok(entry) = entry else {
            *truncated = true;
            continue;
        };
        let name = encode_component(&entry.file_name());
        if is_internal_hidden(&name) {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            *truncated = true;
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        let is_dir = kind.is_dir();
        if !is_dir && !kind.is_file() {
            continue;
        }
        if is_dir && is_skipped_dir(&name) {
            continue;
        }
        let Ok(path) = entry.path().canonicalize() else {
            *truncated = true;
            continue;
        };
        if !path.starts_with(root) {
            continue;
        }
        children.push((is_dir, name, path));
    }
    children.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| compare_names(&left.1, &right.1))
    });
    for (is_dir, _, path) in children {
        if entries.len() >= MAX_TREE_ENTRIES {
            *truncated = true;
            return;
        }
        let relative = relative_path(root, &path);
        if is_dir {
            entries.push(AlgorithmTreeEntry::directory(relative));
            if depth + 1 < MAX_TREE_DEPTH {
                walk_project_tree(root, &path, depth + 1, entries, truncated);
            }
        } else {
            let size = fs::symlink_metadata(&path).ok().map(|meta| meta.len());
            entries.push(AlgorithmTreeEntry::file(relative, size));
        }
    }
}

pub(crate) fn is_internal_hidden(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == ".heron"
        || lower == ".heron-ref"
        || lower == ".heron.lock"
        || lower.starts_with(".heron-apply-")
}

pub(crate) fn is_skipped_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SKIP_DIRS.iter().any(|dir| *dir == lower)
}

pub(crate) trait FileSource {
    fn exists(&self, path: &str) -> bool;
    fn read(&mut self, path: &str) -> Result<String, String>;
}

pub(crate) struct CachedProjectReader<F> {
    pub(crate) tree_files: HashSet<String>,
    pub(crate) read_file: F,
    pub(crate) cache: HashMap<String, Result<String, String>>,
}

impl<F> CachedProjectReader<F> {
    pub(crate) fn new(entries: &[AlgorithmTreeEntry], read_file: F) -> Self {
        let tree_files = entries
            .iter()
            .filter(|entry| entry.is_file)
            .map(|entry| entry.path.clone())
            .collect();
        Self {
            tree_files,
            read_file,
            cache: HashMap::new(),
        }
    }
}

impl<F> FileSource for CachedProjectReader<F>
where
    F: FnMut(&str) -> Result<String, String>,
{
    fn exists(&self, path: &str) -> bool {
        self.tree_files.contains(path)
    }

    fn read(&mut self, path: &str) -> Result<String, String> {
        if let Some(cached) = self.cache.get(path) {
            return cached.clone();
        }
        let result = if self.tree_files.contains(path) {
            (self.read_file)(path)
        } else {
            Err(format!("文件不存在: {path}"))
        };
        self.cache.insert(path.to_string(), result.clone());
        result
    }
}

pub(crate) fn normalize_project_path(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.contains('\\')
        || trimmed.is_empty()
        || trimmed.starts_with('/')
        || has_windows_drive_prefix(trimmed)
        || trimmed.contains('\0')
    {
        return None;
    }
    let segments = trimmed
        .split('/')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect::<Vec<_>>();
    if segments.contains(&"..") {
        return None;
    }
    if segments.is_empty() {
        None
    } else {
        Some(segments.join("/"))
    }
}

pub(crate) fn has_windows_drive_prefix(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

pub(crate) fn is_pdf_path(path: &str) -> bool {
    extension_of(path) == "pdf"
}

pub(crate) fn split_once<'a>(value: &'a str, separator: &str) -> (&'a str, Option<&'a str>) {
    match value.find(separator) {
        Some(index) => (&value[..index], Some(&value[index + separator.len()..])),
        None => (value, None),
    }
}

pub(crate) fn resolve_theory_reference(
    reference: &str,
    reader: &mut impl FileSource,
) -> TheoryReference {
    let trimmed = reference.trim();
    let (raw_path, raw_anchor) = split_once(trimmed, "#");
    let path = normalize_project_path(raw_path);
    let anchor = raw_anchor
        .filter(|anchor| !anchor.trim().is_empty())
        .map(str::to_string);
    let Some(path) = path else {
        return TheoryReference {
            reference: trimmed.to_string(),
            path: raw_path.to_string(),
            anchor,
            state: LinkState::Unsafe,
            detail: Some("理论路径必须是项目内的相对路径".to_string()),
            title: None,
        };
    };
    if is_pdf_path(&path) {
        if !reader.exists(&path) {
            return TheoryReference {
                reference: trimmed.to_string(),
                path: path.clone(),
                anchor,
                state: LinkState::MissingFile,
                detail: Some(format!("未找到理论文档 {path}")),
                title: None,
            };
        }
        return TheoryReference {
            reference: trimmed.to_string(),
            path,
            anchor,
            state: LinkState::Resolved,
            detail: None,
            title: None,
        };
    }
    let result = reader.read(&path);
    let text = match result {
        Ok(text) => text,
        Err(error) => {
            return TheoryReference {
                reference: trimmed.to_string(),
                path: path.clone(),
                anchor,
                state: LinkState::MissingFile,
                detail: Some(if error.is_empty() {
                    format!("未找到理论文档 {path}")
                } else {
                    error
                }),
                title: None,
            };
        }
    };
    if let Some(anchor_value) = anchor.as_deref() {
        let slugs = heading_slugs(&text);
        if !slugs.contains(&slugify(anchor_value)) && !slugs.contains(anchor_value) {
            let detail = format!("未找到标题 #{anchor_value}");
            return TheoryReference {
                reference: trimmed.to_string(),
                path,
                anchor,
                state: LinkState::MissingAnchor,
                detail: Some(detail),
                title: markdown_title(&text),
            };
        }
    }
    TheoryReference {
        reference: trimmed.to_string(),
        path,
        anchor,
        state: LinkState::Resolved,
        detail: None,
        title: markdown_title(&text),
    }
}

pub(crate) fn resolve_validation_reference(
    reference: &str,
    reader: &mut impl FileSource,
) -> ValidationReference {
    let trimmed = reference.trim();
    let (raw_path, raw_test) = split_once(trimmed, "::");
    let path = normalize_project_path(raw_path);
    let test = raw_test
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let Some(path) = path else {
        return ValidationReference {
            reference: trimmed.to_string(),
            path: raw_path.to_string(),
            test,
            state: LinkState::Unsafe,
            detail: Some("测试路径必须是项目内的相对路径".to_string()),
            line: None,
        };
    };
    let result = reader.read(&path);
    let text = match result {
        Ok(text) => text,
        Err(error) => {
            return ValidationReference {
                reference: trimmed.to_string(),
                path: path.clone(),
                test,
                state: LinkState::MissingFile,
                detail: Some(if error.is_empty() {
                    format!("未找到测试文件 {path}")
                } else {
                    error
                }),
                line: None,
            };
        }
    };
    if let Some(test_name) = test.as_deref() {
        match function_definition_line(&text, test_name) {
            Some(line) => ValidationReference {
                reference: trimmed.to_string(),
                path,
                test,
                state: LinkState::Resolved,
                detail: None,
                line: Some(line),
            },
            None => ValidationReference {
                detail: Some(format!("测试文件中未找到 {test_name}()")),
                reference: trimmed.to_string(),
                path,
                test,
                state: LinkState::MissingTest,
                line: None,
            },
        }
    } else {
        ValidationReference {
            reference: trimmed.to_string(),
            path,
            test,
            state: LinkState::Resolved,
            detail: None,
            line: None,
        }
    }
}

pub(crate) fn markdown_title(markdown: &str) -> Option<String> {
    let mut fallback: Option<String> = None;
    for line in markdown.split('\n') {
        let Some((hashes, content)) = parse_title_heading(line) else {
            continue;
        };
        let mut text = replace_markdown_links(content);
        text.retain(|character| !matches!(character, '*' | '_' | '`' | '~'));
        let text = text.trim().to_string();
        if text.is_empty() {
            continue;
        }
        if hashes == 1 {
            return Some(text);
        }
        if fallback.is_none() {
            fallback = Some(text);
        }
    }
    fallback
}

pub(crate) fn parse_title_heading(line: &str) -> Option<(usize, &str)> {
    let bytes = line.as_bytes();
    let mut index = 0usize;
    let mut whitespace_count = 0usize;
    while index < bytes.len() && whitespace_count < 4 {
        let character = line[index..].chars().next()?;
        if !character.is_whitespace() {
            break;
        }
        whitespace_count += 1;
        index += character.len_utf8();
    }
    if whitespace_count > 3 {
        return None;
    }
    let mut hashes = 0usize;
    while index < bytes.len() && bytes[index] == b'#' {
        hashes += 1;
        index += 1;
    }
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &line[index..];
    if rest.is_empty() || !rest.chars().next()?.is_whitespace() {
        return None;
    }
    let mut content = rest.trim_start().trim_end();
    while content.ends_with('#') {
        content = content[..content.len() - 1].trim_end();
    }
    Some((hashes, content))
}

pub(crate) fn replace_markdown_links(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let bytes = value.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'[' {
            if let Some(close_bracket) = value[index + 1..]
                .find(']')
                .map(|offset| index + 1 + offset)
            {
                let label = &value[index + 1..close_bracket];
                if !label.is_empty()
                    && value[close_bracket + 1..].starts_with('(')
                    && value[close_bracket + 1..].find(')').is_some()
                {
                    let open_paren = close_bracket + 1;
                    let close_paren = value[open_paren..]
                        .find(')')
                        .map(|offset| open_paren + offset)
                        .unwrap();
                    output.push_str(label);
                    index = close_paren + 1;
                    continue;
                }
            }
        }
        let character = value[index..].chars().next().unwrap();
        output.push(character);
        index += character.len_utf8();
    }
    output
}
