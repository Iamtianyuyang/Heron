//! 属性检查器的编辑状态与字段规则。
//!
//! 这里只回答「正在编辑什么、算不算改脏、最大允许多长」，不包含任何绘制细节。
//! 视图侧把本模块的状态放进 `HeronApp`，把改动提交回领域模型。

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use heron_domain::links::{RegionKind, Role};

pub const MAX_LABEL_BYTES: usize = 200;
pub const MAX_SUMMARY_BYTES: usize = 2_000;
pub const MAX_NOTE_BYTES: usize = 4_096;

/// 保留其余类型的选择器编号，旧记录的类型仅在用户主动选择时更新。
pub const REGION_KINDS: [(usize, RegionKind); 7] = [
    (0, RegionKind::Assumption),
    (1, RegionKind::Definition),
    (2, RegionKind::Derivation),
    (3, RegionKind::Objective),
    (4, RegionKind::Algorithm),
    (6, RegionKind::Caveat),
    (7, RegionKind::Other),
];

pub const ROLES: [Role; 5] = [
    Role::Implements,
    Role::Assumes,
    Role::Validates,
    Role::Caveat,
    Role::Reference,
];

static NEXT_RECORD_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectorField {
    RegionLabel,
    RegionSummary,
    LinkNote,
}

#[derive(Clone, Debug)]
pub enum InspectorEdit {
    Region {
        region_id: String,
        label: String,
        summary: String,
        kind: RegionKind,
        original_label: String,
        original_summary: String,
        original_kind: RegionKind,
        original_color: Option<u8>,
        color: Option<u8>,
        field: InspectorField,
        error: Option<String>,
    },
    Link {
        link_id: String,
        note: String,
        role: Role,
        original_note: String,
        original_role: Role,
        error: Option<String>,
    },
}

impl InspectorEdit {
    pub fn is_dirty(&self) -> bool {
        match self {
            Self::Region {
                label,
                summary,
                kind,
                original_label,
                original_summary,
                original_kind,
                original_color,
                color,
                ..
            } => {
                label != original_label
                    || summary != original_summary
                    || kind != original_kind
                    || color != original_color
            }
            Self::Link {
                note,
                role,
                original_note,
                original_role,
                ..
            } => note != original_note || role != original_role,
        }
    }

    pub fn field(&self) -> InspectorField {
        match self {
            Self::Region { field, .. } => *field,
            Self::Link { .. } => InspectorField::LinkNote,
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Self::Region {
                field: InspectorField::RegionLabel,
                label,
                ..
            } => label,
            Self::Region {
                field: InspectorField::RegionSummary,
                summary,
                ..
            } => summary,
            Self::Region { label, .. } => label,
            Self::Link { note, .. } => note,
        }
    }

    pub fn text_mut(&mut self) -> &mut String {
        match self {
            Self::Region {
                field: InspectorField::RegionSummary,
                summary,
                ..
            } => summary,
            Self::Region { label, .. } => label,
            Self::Link { note, .. } => note,
        }
    }

    pub fn set_error(&mut self, message: Option<String>) {
        match self {
            Self::Region { error, .. } | Self::Link { error, .. } => *error = message,
        }
    }
}

pub fn generate_record_id(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let sequence = NEXT_RECORD_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("{}_{:x}_{:x}", prefix, nanos, sequence)
}

pub fn truncate_utf8_bytes(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_string();
    }
    let mut end = limit;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

pub fn clamp_char_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// 单行清洗后再按字符数截断，用于文件与文档这类有长度上限的输入框。
pub fn sanitize_limited(text: &str, max_chars: usize) -> String {
    sanitize_single_line(text).chars().take(max_chars).collect()
}

pub fn sanitize_single_line(text: &str) -> String {
    single_line_display(text)
}

pub fn single_line_display(text: &str) -> String {
    text.chars()
        .map(|character| {
            if matches!(character, '\r' | '\n' | '\t') {
                ' '
            } else {
                character
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncates_on_a_char_boundary_instead_of_bytes() {
        // 「中」占三个字节，按字节切会切坏字符，这里必须回退到完整字符。
        assert_eq!(truncate_utf8_bytes("ab中", 3), "ab");
        assert_eq!(truncate_utf8_bytes("ab中", 5), "ab中");
        assert_eq!(truncate_utf8_bytes("abc", 10), "abc");
    }

    #[test]
    fn clamps_a_byte_index_back_to_the_previous_boundary() {
        assert_eq!(clamp_char_boundary("中x", 2), 0);
        assert_eq!(clamp_char_boundary("中x", 3), 3);
        assert_eq!(clamp_char_boundary("abc", 99), 3);
    }

    #[test]
    fn flattens_line_breaks_for_single_line_fields() {
        assert_eq!(single_line_display("a\r\nb\tc"), "a  b c");
        assert_eq!(sanitize_single_line("a\nb"), "a b");
        assert_eq!(sanitize_limited("a\nb", 1), "a");
        assert_eq!(sanitize_limited("标题\t二", 8), "标题 二");
    }

    #[test]
    fn dirty_state_follows_the_edited_field_only() {
        let clean = InspectorEdit::Region {
            region_id: "r1".to_string(),
            label: "原文".to_string(),
            summary: "原摘要".to_string(),
            kind: RegionKind::Assumption,
            original_label: "原文".to_string(),
            original_summary: "原摘要".to_string(),
            original_kind: RegionKind::Assumption,
            original_color: Some(0),
            color: Some(0),
            field: InspectorField::RegionLabel,
            error: None,
        };
        assert!(!clean.is_dirty());
        assert_eq!(clean.text(), "原文");

        let mut edited = clean.clone();
        edited.set_error(Some("标签太长".to_string()));
        assert!(!edited.is_dirty(), "只改错误文案不算改脏");
        edited.text_mut().push('改');
        assert!(edited.is_dirty());
        assert_eq!(edited.text(), "原文改");
    }

    #[test]
    fn record_ids_are_unique_and_prefixed() {
        let first = generate_record_id("region");
        let second = generate_record_id("region");
        assert!(first.starts_with("region_"));
        assert_ne!(first, second);
    }
}
