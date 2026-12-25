use super::*;

mod storage;
pub(super) use storage::{check_replay, upsert_row};
#[cfg(test)]
mod tests;

const MAX_BODY_BYTES: usize = 4096;
const MAX_CURSOR: u32 = 16 * 1024 * 1024 + 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StickyNote {
    pub id: String,
    pub body: String,
    pub anchor: StickyAnchor,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum StickyAnchor {
    #[serde(rename = "paper_v1")]
    Paper {
        path: String,
        digest: String,
        page: u32,
        page_count: u32,
        x_ppm: u32,
        y_ppm: u32,
    },
    #[serde(rename = "source_v1")]
    Source {
        path: String,
        file_hash: String,
        line: u32,
        column_utf16: u32,
        dx_milli: i32,
        dy_milli: i32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StickyChange {
    Create { body: String, anchor: StickyAnchor },
    Edit { id: String, body: String },
    Move { id: String, anchor: StickyAnchor },
    Delete { id: String },
}

fn invalid() -> WorkspaceError {
    WorkspaceError::Validation("便签标识、正文或定位信息无效。".into())
}

fn lower_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn validate_body(body: &str) -> Result<(), WorkspaceError> {
    if body.len() > MAX_BODY_BYTES || body.trim().is_empty() || body.contains('\0') {
        return Err(WorkspaceError::Validation(format!(
            "便签不能为空或含空字符，正文限 {MAX_BODY_BYTES} 字节。"
        )));
    }
    Ok(())
}

impl StickyAnchor {
    pub fn path(&self) -> &str {
        match self {
            Self::Paper { path, .. } | Self::Source { path, .. } => path,
        }
    }

    pub fn matches_paper(&self, path: &str, verified: Option<(&str, u32)>, page: u32) -> bool {
        matches!(self, Self::Paper { path: file, digest, page: target, page_count, .. }
            if file == path && *target == page && verified == Some((digest.as_str(), *page_count))
                && self.validate().is_ok())
    }

    pub fn matches_source(&self, path: &str, verified_clean_hash: Option<&str>) -> bool {
        matches!(self, Self::Source { path: file, file_hash, .. }
            if file == path && verified_clean_hash == Some(file_hash.as_str())
                && self.validate().is_ok())
    }

    pub fn validate(&self) -> Result<(), WorkspaceError> {
        let path = self.path();
        let parsed = SourceDraftPath::parse(path).map_err(|_| invalid())?;
        if path.contains(':') || parsed.document_path() != path {
            return Err(invalid());
        }
        let pdf = Path::new(path)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"));
        let valid = match self {
            Self::Paper {
                digest,
                page,
                page_count,
                x_ppm,
                y_ppm,
                ..
            } => {
                pdf && lower_hex(digest, 64)
                    && *page > 0
                    && page <= page_count
                    && *page_count <= i32::MAX as u32
                    && *x_ppm <= 1_000_000
                    && *y_ppm <= 1_000_000
            }
            Self::Source {
                file_hash,
                line,
                column_utf16,
                dx_milli,
                dy_milli,
                ..
            } => {
                !pdf && file_hash
                    .strip_prefix("sha256:")
                    .is_some_and(|hash| lower_hex(hash, 64))
                    && (1..=MAX_CURSOR).contains(line)
                    && (1..=MAX_CURSOR).contains(column_utf16)
                    && dx_milli.unsigned_abs() <= 1_024_000
                    && dy_milli.unsigned_abs() <= 1_024
            }
        };
        if !valid {
            return Err(invalid());
        }
        Ok(())
    }
}

impl StickyNote {
    fn validate(&self) -> Result<(), WorkspaceError> {
        if !lower_hex(&self.id, 32) {
            return Err(invalid());
        }
        validate_body(&self.body)?;
        self.anchor.validate()
    }
}

impl StickyChange {
    pub fn id(&self) -> Option<&str> {
        match self {
            Self::Create { .. } => None,
            Self::Edit { id, .. } | Self::Move { id, .. } | Self::Delete { id } => Some(id),
        }
    }

    pub fn destination(&self) -> Option<&StickyAnchor> {
        match self {
            Self::Create { anchor, .. } | Self::Move { anchor, .. } => Some(anchor),
            Self::Edit { .. } | Self::Delete { .. } => None,
        }
    }

    pub fn validate(&self) -> Result<(), WorkspaceError> {
        if self.id().is_some_and(|id| !lower_hex(id, 32)) {
            return Err(invalid());
        }
        if let Self::Create { body, .. } | Self::Edit { body, .. } = self {
            validate_body(body)?;
        }
        if let Some(anchor) = self.destination() {
            anchor.validate()?;
        }
        Ok(())
    }
}
