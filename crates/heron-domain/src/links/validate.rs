use super::*;

// The same formula or variable may occur in distinct paper or source blocks.
pub fn association_identity(link: &Link) -> String {
    format!(
        "{:?}|{:?}|{:?}|{:?}|{:?}|{}:{}:{:?}:{:?}|{}",
        link.region_id,
        link.theory.path,
        link.theory.quote.hash,
        link.code.path,
        link.code.hash,
        link.code.start,
        link.code.end,
        link.code.start_column,
        link.code.end_column,
        link.role.as_str()
    )
}

pub(super) fn block_issue(block: &CodeBlock) -> Option<String> {
    if !valid_id(&block.id) || block.color > MAX_REGION_TONE {
        return Some("id 或 color 无效".into());
    }
    if !code_path(&block.code.path) {
        return Some("code.path 不是安全的项目路径".into());
    }
    validate_code(&block.code, &block.id).err()
}

pub(super) fn region_issue(region: &Region) -> Option<String> {
    if let Some(area) = &region.theory.area {
        if !region.theory.path.to_ascii_lowercase().ends_with(".pdf")
            || area.page == 0
            || area.left >= area.right
            || area.top >= area.bottom
            || area.right > 1_000_000
            || area.bottom > 1_000_000
            || area.digest.len() != 64
            || !area.digest.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some("字段 theory.area 无效".to_owned());
        }
    }
    if !valid_id(&region.id) {
        return Some("id 无效".to_string());
    }
    if !theory_path(&region.theory.path) {
        return Some("theory.path 不是可读取的理论文档".to_string());
    }
    if let Err(error) = validate_quote(&region.theory.start, &region.id) {
        return Some(format!("字段 theory.start 无效（{error}）"));
    }
    if let Err(error) = validate_quote(&region.theory.end, &region.id) {
        return Some(format!("字段 theory.end 无效（{error}）"));
    }
    if region.label.len() > MAX_LABEL {
        return Some(format!(
            "字段 label 超过 {MAX_LABEL} 字节（当前 {} 字节）",
            region.label.len()
        ));
    }
    if region.summary.len() > MAX_SUMMARY {
        return Some(format!("字段 summary 超过 {MAX_SUMMARY} 字节"));
    }
    if let Some(color) = region.color {
        if color > MAX_REGION_TONE {
            return Some(format!("字段 color 超出 0–{MAX_REGION_TONE}"));
        }
    }
    None
}

pub(super) fn link_issue(link: &Link) -> Option<String> {
    if !valid_id(&link.id) {
        return Some("id 无效".to_string());
    }
    if !theory_path(&link.theory.path) {
        return Some("theory.path 不是可读取的理论文档".to_string());
    }
    if !code_path(&link.code.path) {
        return Some("code.path 不是安全的项目路径".to_string());
    }
    if let Err(error) = validate_quote(&link.theory.quote, &link.id) {
        return Some(format!("字段 theory.quote 无效（{error}）"));
    }
    if let Err(error) = validate_code(&link.code, &link.id) {
        return Some(format!("字段 code 无效（{error}）"));
    }
    if link.note.len() > MAX_NOTE {
        return Some(format!("字段 note 超过 {MAX_NOTE} 字节"));
    }
    None
}

pub(super) fn evidence_issue(item: &Evidence) -> Option<String> {
    if !valid_id(&item.id) {
        return Some("id 无效".to_string());
    }
    if item.link_id.is_none() && item.region_id.is_none() {
        return Some("link_id 与 region_id 不能同时为空".to_string());
    }
    if !is_safe_relative(&item.path) {
        return Some("path 不是安全的项目路径".to_string());
    }
    if item.note.len() > MAX_NOTE {
        return Some(format!("字段 note 超过 {MAX_NOTE} 字节"));
    }
    None
}
