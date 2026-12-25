use super::{AppError, CheckpointLocation};
use crate::session::blocks::selection::{lines, selected};
use heron_domain::links::CodeAnchor;

pub(super) fn anchor_matches(text: &str, anchor: &CodeAnchor) -> bool {
    let Some(block) = selected(text, anchor) else {
        return false;
    };
    let snippet = anchor.snippet.replace("\r\n", "\n").replace('\r', "\n");
    if snippet.trim().is_empty() {
        return false;
    }
    if anchor.start_column.is_some() {
        block == snippet
    } else {
        block.trim() == snippet.trim()
    }
}

pub(super) fn resume_range(
    saved: &str,
    current: &str,
    start: u32,
    end: u32,
    unchanged: bool,
) -> CheckpointLocation {
    let Some(original) = lines(saved, start, end).filter(|text| !text.trim().is_empty()) else {
        return CheckpointLocation::Stale;
    };
    if unchanged {
        return CheckpointLocation::Located { start, end };
    }
    let Some(offset) = current.find(original) else {
        return CheckpointLocation::Changed;
    };
    if current.rfind(original) != Some(offset) {
        return CheckpointLocation::Ambiguous;
    }
    let prefix = &current[..offset];
    let suffix = &current[offset + original.len()..];
    if (!prefix.is_empty() && !prefix.ends_with('\n'))
        || (!suffix.is_empty() && !suffix.starts_with('\n'))
    {
        return CheckpointLocation::Changed;
    }
    if saved.find(original) != saved.rfind(original) {
        return CheckpointLocation::Ambiguous;
    }
    let first = prefix.bytes().filter(|byte| *byte == b'\n').count() as u32 + 1;
    CheckpointLocation::Located {
        start: first,
        end: first + (end - start),
    }
}

pub(super) fn saved_range(
    before: &str,
    after: &str,
    start: u32,
    end: u32,
) -> Result<(u32, u32), AppError> {
    if before == after && lines(before, start, end).is_some_and(|text| !text.trim().is_empty()) {
        return Ok((start, end));
    }
    let old = before.split('\n');
    let new = after.split('\n');
    let prefix = old
        .clone()
        .zip(new.clone())
        .take_while(|(left, right)| left == right)
        .count();
    let old_count = old.clone().count();
    let new_count = new.clone().count();
    let suffix = old
        .rev()
        .zip(new.rev())
        .take(old_count.min(new_count) - prefix)
        .take_while(|(left, right)| left == right)
        .count();
    let first = prefix + 1;
    let old_end = old_count - suffix;
    let new_end = new_count - suffix;
    let last = (end as usize + new_end).saturating_sub(old_end) as u32;
    if first >= start as usize
        && old_end <= end as usize
        && (first <= old_end || (first > start as usize && first <= end as usize))
        && lines(after, start, last).is_some_and(|text| !text.trim().is_empty())
    {
        return Ok((start, last));
    }
    match resume_range(before, after, start, end, false) {
        CheckpointLocation::Located { start, end } => Ok((start, end)),
        CheckpointLocation::Ambiguous => {
            Err(AppError::Validation("源码位置不唯一，请重新选择。".into()))
        }
        _ => Err(AppError::Validation(
            "源码变化超出当前关联范围，请核对后再保存。".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchanged_file_keeps_explicit_duplicate_line_but_changed_file_never_guesses() {
        let saved = "x\nline\nline\n";
        assert_eq!(
            resume_range(saved, saved, 3, 3, true),
            CheckpointLocation::Located { start: 3, end: 3 }
        );
        assert_eq!(
            resume_range(saved, "y\nline\nline\n", 3, 3, false),
            CheckpointLocation::Ambiguous
        );
        assert_eq!(
            resume_range(saved, "x\nline\nreplaced\n", 3, 3, false),
            CheckpointLocation::Ambiguous
        );
        assert_eq!(
            resume_range(saved, "y\noutline\n", 3, 3, false),
            CheckpointLocation::Changed
        );
        assert_eq!(
            resume_range(saved, "y\nline + 2\n", 3, 3, false),
            CheckpointLocation::Changed
        );
    }

    #[test]
    fn saved_range_preserves_a_local_multiline_edit_and_rejects_split_edits() {
        let before = "start\nfirst\nlast\nend";
        assert_eq!(
            saved_range(before, "start\nfirst\nnew\nlast\nend", 2, 3).unwrap(),
            (2, 4)
        );
        assert!(saved_range(before, "other\nfirst\nnew\nlast\nend", 2, 3).is_err());
        assert!(saved_range(before, "start\nend", 2, 3).is_err());
    }
}
