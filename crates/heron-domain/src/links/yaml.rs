use super::*;

pub fn links_yaml(file: &LinksFile) -> Result<String, String> {
    let mut file = file.clone();
    file.validate()?;
    file.schema = file.canonical_schema();
    file.sort();
    serde_norway::to_string(&file)
        .map_err(|error| format!("cannot write theory/links.yaml: {error}"))
}

impl CodeBlock {
    pub fn validate(&self) -> Result<(), String> {
        block_issue(self).map_or(Ok(()), |issue| {
            Err(format!("theory/links.yaml：代码块 `{}` 的{issue}", self.id))
        })
    }
}

impl Region {
    pub fn validate(&self) -> Result<(), String> {
        region_issue(self).map_or(Ok(()), |issue| {
            Err(format!("theory/links.yaml：区域 `{}` 的{issue}", self.id))
        })
    }
}

impl Link {
    pub fn validate(&self) -> Result<(), String> {
        link_issue(self).map_or(Ok(()), |issue| {
            Err(format!("theory/links.yaml：关联 `{}` 的{issue}", self.id))
        })
    }
}

impl Evidence {
    pub fn validate(&self) -> Result<(), String> {
        evidence_issue(self).map_or(Ok(()), |issue| {
            Err(format!("theory/links.yaml：证据 `{}` 的{issue}", self.id))
        })
    }
}

pub(super) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID
        && id.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.')
        })
}

pub(super) fn theory_path(path: &str) -> bool {
    if !is_safe_relative(path) {
        return false;
    }
    let lower = path.to_ascii_lowercase();
    let markdown = lower.starts_with("theory/") && lower.ends_with(".md");
    let theory_pdf = lower.starts_with("theory/") && lower.ends_with(".pdf");
    let paper_pdf = lower.starts_with("papers/") && lower.ends_with(".pdf");
    markdown || theory_pdf || paper_pdf
}

pub(super) fn code_path(path: &str) -> bool {
    is_safe_relative(path)
}

pub(super) fn validate_quote(quote: &QuoteAnchor, owner: &str) -> Result<(), String> {
    validate_text("quote text", &quote.text, MAX_QUOTE_TEXT)?;
    validate_text("quote prefix", &quote.prefix, MAX_CONTEXT)?;
    validate_text("quote suffix", &quote.suffix, MAX_CONTEXT)?;
    if quote.ordinal == 0 {
        return Err(format!("`{owner}` has ordinal 0"));
    }
    if !quote.hash.starts_with("sha256:") || quote.hash.len() <= 7 {
        return Err(format!("`{owner}` has an invalid quote hash"));
    }
    Ok(())
}

pub(super) fn validate_code(code: &CodeAnchor, owner: &str) -> Result<(), String> {
    if code.start == 0 || code.end < code.start {
        return Err(format!("`{owner}` has an invalid code range"));
    }
    match (code.start_column, code.end_column) {
        (None, None) => {}
        (Some(0), _) | (_, Some(0)) => {
            return Err(format!("`{owner}` has an invalid code column"));
        }
        (Some(start), Some(end)) => {
            // End column 1 represents selection through the end of the stored last line.
            if code.start == code.end && end != 1 && end <= start {
                return Err(format!("`{owner}` has an invalid code column range"));
            }
        }
        _ => return Err(format!("`{owner}` must specify both code columns")),
    }
    validate_text("code snippet", &code.snippet, MAX_SNIPPET)?;
    if !code.hash.starts_with("sha256:") || code.hash.len() <= 7 {
        return Err(format!("`{owner}` has an invalid code hash"));
    }
    if let Some(symbol) = &code.symbol {
        validate_text("code symbol", symbol, 512)?;
    }
    Ok(())
}

pub(super) fn validate_text(label: &str, value: &str, limit: usize) -> Result<(), String> {
    if value.len() > limit {
        return Err(format!("{label} exceeds {limit} bytes"));
    }
    Ok(())
}
