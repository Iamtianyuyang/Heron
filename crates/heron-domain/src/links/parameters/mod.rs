use super::CodeAnchor;
use std::ops::Range;

impl CodeAnchor {
    pub fn single_line_columns(&self, line_utf16: usize) -> Option<Range<usize>> {
        if self.start == 0 || self.start != self.end || self.snippet.trim().is_empty() {
            return None;
        }
        let start = self.start_column?.checked_sub(1)? as usize;
        let end = match self.end_column? {
            1 => line_utf16,
            column => column.checked_sub(1)? as usize,
        };
        (start < end && end <= line_utf16).then_some(start..end)
    }

    pub fn is_inline_anchor(&self, line_utf16: usize) -> bool {
        self.single_line_columns(line_utf16).is_some_and(|range| {
            range.start > 0
                || range.end < line_utf16
                || self.symbol.as_deref() == Some(&self.snippet)
        })
    }

    pub fn overlaps(&self, other: &Self) -> bool {
        if self.path != other.path || self.end < other.start || other.end < self.start {
            return false;
        }
        let start = self.start.max(other.start);
        let end = self.end.min(other.end);
        if start < end {
            return true;
        }
        let (left_start, left_end) = self.columns_on_line(start);
        let (right_start, right_end) = other.columns_on_line(start);
        left_start < right_end && right_start < left_end
    }

    fn columns_on_line(&self, line: u32) -> (u32, u32) {
        let start = if line == self.start {
            self.start_column.unwrap_or(1)
        } else {
            1
        };
        let end = if line == self.end {
            match self.end_column {
                None | Some(1) => u32::MAX,
                Some(column) => column,
            }
        } else {
            u32::MAX
        };
        (start, end)
    }
}
