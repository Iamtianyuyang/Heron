//! 界面共用的小文本处理：截断与路径归一。
//!
//! 这两条原来各抄在 `heron-gpui` 的面板里。按 `architecture/README.md` 的判定口径，
//! "摘要取多少个字符"、"比较路径时大小写与分隔符怎么归一"都是用例规则而不是绘制，
//! 两个面板都要遵守同一条，所以落在应用层。

/// 去掉首尾空白后最多保留 `limit` 个字符，超出时补一个省略号。
///
/// 省略号本身也是约定的一部分:截断后的摘要要能让用户看出这是截断过的,
/// 而不是内容本来就这么短。
pub fn truncate_chars(text: &str, limit: usize) -> String {
    let trimmed = text.trim();
    let mut chars = trimmed.chars();
    let collected: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

/// 比较路径用:统一分隔符并忽略 ASCII 大小写。
///
/// 只在比较时用,不要拿去打开文件——磁盘上的大小写和分隔符必须保持原样。
pub fn normalize_path(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::{normalize_path, truncate_chars};

    #[test]
    fn truncation_marks_that_it_cut() {
        assert_eq!(truncate_chars("  abcdef  ", 3), "abc…");
        assert_eq!(truncate_chars("abc", 3), "abc");
        assert_eq!(truncate_chars("   ", 3), "");
    }

    #[test]
    fn truncation_counts_characters_not_bytes() {
        assert_eq!(truncate_chars("论文框选与连线", 3), "论文框…");
    }

    #[test]
    fn path_comparison_ignores_separators_and_ascii_case() {
        assert_eq!(normalize_path("Theory\\Paper.PDF"), "theory/paper.pdf");
        assert_eq!(
            normalize_path("theory/paper.pdf"),
            normalize_path("Theory\\Paper.PDF")
        );
    }
}
