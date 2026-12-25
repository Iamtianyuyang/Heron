use super::{append_rect, NormalizedPoint, PageText, TextMatch, TextRun};
use std::ops::Range;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug)]
pub(super) struct Index {
    by_center_y: Vec<usize>,
    radius: f32,
}

fn selectable(run: &TextRun) -> bool {
    let rect = run.rect;
    rect.width > 0.
        && rect.height > 0.
        && rect.x >= 0.
        && rect.y >= 0.
        && rect.right() <= 1.
        && rect.bottom() <= 1.
        && !run.text.trim().is_empty()
}

impl PageText {
    fn selection_index(&self) -> &Index {
        self.selection_index.get_or_init(|| {
            let mut radius = 0_f32;
            let mut by_center_y = Vec::new();
            for (index, run) in self.runs.iter().enumerate() {
                if selectable(run) {
                    by_center_y.push(index);
                    radius = radius.max(run.rect.height * 0.5);
                }
            }
            let center = |index: &usize| self.runs[*index].rect.center_y();
            by_center_y.sort_unstable_by(|left, right| center(left).total_cmp(&center(right)));
            Index {
                by_center_y,
                radius,
            }
        })
    }

    pub fn has_selectable_text(&self) -> bool {
        !self.selection_index().by_center_y.is_empty()
    }

    pub fn selection_anchor(&self, start: NormalizedPoint) -> Option<usize> {
        self.glyph_at(start, false)
    }

    pub fn selection_range(&self, anchor: usize, end: NormalizedPoint) -> Option<Range<usize>> {
        if !selectable(self.runs.get(anchor)?) {
            return None;
        }
        let last = self.glyph_at(end, true)?;
        Some(anchor.min(last)..anchor.max(last) + 1)
    }

    fn glyph_at(&self, point: NormalizedPoint, nearest: bool) -> Option<usize> {
        if !(0.0..=1.0).contains(&point.x) || !(0.0..=1.0).contains(&point.y) {
            return None;
        }
        let index = self.selection_index();
        let padding = if nearest { 0.006 } else { 0. };
        let radius = index.radius + padding + f32::EPSILON;
        let center = |entry: &usize| self.runs[*entry].rect.center_y();
        let first = index
            .by_center_y
            .partition_point(|entry| center(entry) < point.y - radius);
        let mut best = None;
        let mut distance = f32::INFINITY;
        for &entry in &index.by_center_y[first..] {
            let rect = self.runs[entry].rect;
            if rect.center_y() > point.y + radius {
                break;
            }
            let dx = point.x - point.x.clamp(rect.x, rect.right());
            let dy = point.y - point.y.clamp(rect.y, rect.bottom());
            if dx.abs() > (padding * 2.).min(rect.height)
                || dy.abs() > padding.min(rect.height * 0.5)
            {
                continue;
            }
            let score = dx * dx + dy * dy;
            if score < distance || (score == distance && Some(entry) < best) {
                distance = score;
                best = Some(entry);
            }
        }
        best
    }

    pub fn selection(&self, range: Range<usize>) -> Option<TextMatch> {
        let runs = self.runs.get(range.clone())?;
        if !selectable(runs.first()?) || !selectable(runs.last()?) {
            return None;
        }
        let mut rects = Vec::new();
        for run in runs {
            if run.text.trim().is_empty() {
                continue;
            }
            if !selectable(run) {
                return None;
            }
            let max_gap = (run.rect.height * 1.25).clamp(0.006, 0.025);
            append_rect(&mut rects, run.rect, max_gap);
        }
        Some(TextMatch {
            text: self.text_range(range),
            rects,
        })
    }
}
