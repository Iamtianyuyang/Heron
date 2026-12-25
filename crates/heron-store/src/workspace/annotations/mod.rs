use super::*;

mod storage;
pub(super) use storage::{check_replay, upsert_row};
#[cfg(test)]
mod tests;

pub const ANNOTATION_PPM: u32 = 1_000_000;
const MAX_RECTS: usize = 128;
const MAX_POINTS: usize = 4096;
const MIN_THICKNESS_PPM: u32 = 500;
const MAX_THICKNESS_PPM: u32 = 30_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnotationColor {
    Yellow,
    Green,
    Pink,
    Blue,
    Red,
    Charcoal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnnotationPoint {
    pub x_ppm: u32,
    pub y_ppm: u32,
}

impl AnnotationPoint {
    pub fn from_normalized(x: f32, y: f32) -> Option<Self> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        Some(Self {
            x_ppm: (x.clamp(0.0, 1.0) * ANNOTATION_PPM as f32).round() as u32,
            y_ppm: (y.clamp(0.0, 1.0) * ANNOTATION_PPM as f32).round() as u32,
        })
    }

    pub fn normalized(self) -> (f32, f32) {
        (
            self.x_ppm as f32 / ANNOTATION_PPM as f32,
            self.y_ppm as f32 / ANNOTATION_PPM as f32,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnnotationRect {
    pub x_ppm: u32,
    pub y_ppm: u32,
    pub w_ppm: u32,
    pub h_ppm: u32,
}

impl AnnotationRect {
    pub fn from_normalized(x: f32, y: f32, width: f32, height: f32) -> Option<Self> {
        if !x.is_finite() || !y.is_finite() || !width.is_finite() || !height.is_finite() {
            return None;
        }
        let left = (x.clamp(0.0, 1.0) * ANNOTATION_PPM as f32).round() as u32;
        let top = (y.clamp(0.0, 1.0) * ANNOTATION_PPM as f32).round() as u32;
        let right = ((x + width).clamp(0.0, 1.0) * ANNOTATION_PPM as f32).round() as u32;
        let bottom = ((y + height).clamp(0.0, 1.0) * ANNOTATION_PPM as f32).round() as u32;
        let w_ppm = right.saturating_sub(left);
        let h_ppm = bottom.saturating_sub(top);
        if w_ppm < 200 || h_ppm < 500 {
            return None;
        }
        Some(Self {
            x_ppm: left,
            y_ppm: top,
            w_ppm,
            h_ppm,
        })
    }

    pub fn normalized(self) -> (f32, f32, f32, f32) {
        (
            self.x_ppm as f32 / ANNOTATION_PPM as f32,
            self.y_ppm as f32 / ANNOTATION_PPM as f32,
            self.w_ppm as f32 / ANNOTATION_PPM as f32,
            self.h_ppm as f32 / ANNOTATION_PPM as f32,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum AnnotationShape {
    #[serde(rename = "highlight")]
    Highlight { rects: Vec<AnnotationRect> },
    #[serde(rename = "ink")]
    Ink { points: Vec<AnnotationPoint> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfAnnotationDraft {
    pub path: String,
    pub digest: String,
    pub page: u32,
    pub page_count: u32,
    pub color: AnnotationColor,
    pub shape: AnnotationShape,
    pub thickness_ppm: u32,
    pub excerpt: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PdfAnnotation {
    pub id: String,
    pub path: String,
    pub digest: String,
    pub page: u32,
    pub page_count: u32,
    pub color: AnnotationColor,
    pub shape: AnnotationShape,
    pub thickness_ppm: u32,
    pub excerpt: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnnotationChange {
    Create { draft: PdfAnnotationDraft },
    Recolor { id: String, color: AnnotationColor },
    Delete { id: String },
}

fn invalid() -> WorkspaceError {
    WorkspaceError::Validation("PDF 标注位置、颜色或笔画信息无效。".into())
}

fn lower_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn validate_fields(
    path: &str,
    digest: &str,
    page: u32,
    page_count: u32,
    shape: &AnnotationShape,
    thickness_ppm: u32,
    excerpt: &str,
) -> Result<(), WorkspaceError> {
    let parsed = SourceDraftPath::parse(path).map_err(|_| invalid())?;
    let is_pdf = Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"));
    if !is_pdf || path.contains(':') || parsed.document_path() != path {
        return Err(invalid());
    }
    if !lower_hex(digest, 64)
        || page == 0
        || page > page_count
        || page_count > i32::MAX as u32
        || excerpt.len() > 1024
        || excerpt.contains('\0')
    {
        return Err(invalid());
    }
    match shape {
        AnnotationShape::Highlight { rects } => {
            if rects.is_empty() || rects.len() > MAX_RECTS {
                return Err(invalid());
            }
            for rect in rects {
                let right = u64::from(rect.x_ppm) + u64::from(rect.w_ppm);
                let bottom = u64::from(rect.y_ppm) + u64::from(rect.h_ppm);
                if rect.w_ppm == 0
                    || rect.h_ppm == 0
                    || right > u64::from(ANNOTATION_PPM)
                    || bottom > u64::from(ANNOTATION_PPM)
                {
                    return Err(invalid());
                }
            }
        }
        AnnotationShape::Ink { points } => {
            if points.is_empty()
                || points.len() > MAX_POINTS
                || !(MIN_THICKNESS_PPM..=MAX_THICKNESS_PPM).contains(&thickness_ppm)
            {
                return Err(invalid());
            }
            for point in points {
                if point.x_ppm > ANNOTATION_PPM || point.y_ppm > ANNOTATION_PPM {
                    return Err(invalid());
                }
            }
        }
    }
    Ok(())
}

impl PdfAnnotationDraft {
    pub fn validate(&self) -> Result<(), WorkspaceError> {
        validate_fields(
            &self.path,
            &self.digest,
            self.page,
            self.page_count,
            &self.shape,
            self.thickness_ppm,
            &self.excerpt,
        )
    }
}

impl PdfAnnotation {
    pub fn draft(&self) -> PdfAnnotationDraft {
        PdfAnnotationDraft {
            path: self.path.clone(),
            digest: self.digest.clone(),
            page: self.page,
            page_count: self.page_count,
            color: self.color,
            shape: self.shape.clone(),
            thickness_ppm: self.thickness_ppm,
            excerpt: self.excerpt.clone(),
        }
    }

    pub fn matches_page(&self, path: &str, digest: &str, page: u32, page_count: u32) -> bool {
        self.path == path
            && self.digest == digest
            && self.page == page
            && self.page_count == page_count
            && self.validate().is_ok()
    }

    pub fn validate(&self) -> Result<(), WorkspaceError> {
        if !lower_hex(&self.id, 32) {
            return Err(invalid());
        }
        validate_fields(
            &self.path,
            &self.digest,
            self.page,
            self.page_count,
            &self.shape,
            self.thickness_ppm,
            &self.excerpt,
        )
    }
}

impl AnnotationChange {
    pub fn id(&self) -> Option<&str> {
        match self {
            Self::Create { .. } => None,
            Self::Recolor { id, .. } | Self::Delete { id } => Some(id),
        }
    }

    pub fn validate(&self) -> Result<(), WorkspaceError> {
        if self.id().is_some_and(|id| !lower_hex(id, 32)) {
            return Err(invalid());
        }
        if let Self::Create { draft } = self {
            draft.validate()?;
        }
        Ok(())
    }
}
