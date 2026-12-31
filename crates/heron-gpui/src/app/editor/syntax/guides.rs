#![doc = "Heron adaptation of Longbridge GPUI Kit v1.0.0, crates/base/src/input/editor/indent_guides.rs: fixed four-column guides, bounded rope inspection and native row painting. See docs/third-party/gpui-kit/LICENSE-APACHE."]

use super::*;

const WIDTH: usize = 4;
const CONTEXT_SCAN_LINES: usize = 200;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) struct Guides {
    count: usize,
    active: Option<usize>,
}

impl Guides {
    pub(in crate::app) fn visible(
        editor: &EditorDocument,
        lines: Range<usize>,
        cursor: usize,
    ) -> Vec<Self> {
        if lines.is_empty() || !Syntax::enabled(editor) {
            return Vec::new();
        }
        let snapshot = editor.snapshot();
        let indent = |row| {
            let mut depth = 0;
            for ch in snapshot.line(row).chars().take(512) {
                match ch {
                    '\t' => depth += WIDTH - depth % WIDTH,
                    ' ' => depth += 1,
                    '\n' | '\r' => break,
                    _ => return Some(depth),
                }
            }
            None
        };
        let above = (lines.start.saturating_sub(CONTEXT_SCAN_LINES)..lines.start)
            .rev()
            .find_map(indent);
        let below =
            (lines.end..editor.len_lines().min(lines.end + CONTEXT_SCAN_LINES)).find_map(indent);
        let rows: Vec<_> = lines.clone().map(indent).collect();
        row_guides(&rows, above, below, cursor.checked_sub(lines.start))
    }

    pub(in crate::app) fn paint(
        self,
        origin: gpui::Point<Pixels>,
        space: Pixels,
        pitch: Pixels,
        window: &mut Window,
    ) {
        let scale = window.scale_factor();
        let width = crate::app::design::tokens::snap_to_pixel(px(1.), scale);
        for index in 0..self.count {
            let active = self.active == Some(index);
            let color = if active {
                crate::app::design::tokens::DISABLED
            } else {
                BORDER
            };
            let x = crate::app::design::tokens::snap_to_pixel(
                origin.x + space * (index * WIDTH) as f32,
                scale,
            );
            window.paint_quad(fill(
                Bounds::new(point(x, origin.y), size(width, pitch)),
                rgb(color),
            ));
        }
    }
}

fn row_guides(
    rows: &[Option<usize>],
    above: Option<usize>,
    below: Option<usize>,
    cursor: Option<usize>,
) -> Vec<Guides> {
    let mut previous = Vec::with_capacity(rows.len());
    let mut last = above.unwrap_or(0);
    for row in rows {
        if let Some(indent) = row {
            last = *indent;
        }
        previous.push(last);
    }
    let mut effective = vec![0; rows.len()];
    let mut next = below.unwrap_or(0);
    for (index, row) in rows.iter().enumerate().rev() {
        effective[index] = match row {
            Some(indent) => {
                next = *indent;
                *indent
            }
            None => (previous[index].min(next) + WIDTH).min(previous[index].max(next)),
        };
    }
    let mut guides: Vec<_> = effective
        .iter()
        .map(|indent| Guides {
            count: indent.div_ceil(WIDTH),
            active: None,
        })
        .collect();
    if let Some((level, range)) =
        cursor.and_then(|cursor| active_block(rows, &guides, &effective, above, below, cursor))
    {
        for guide in &mut guides[range] {
            guide.active = Some(level);
        }
    }
    guides
}

fn active_block(
    rows: &[Option<usize>],
    guides: &[Guides],
    effective: &[usize],
    above: Option<usize>,
    below: Option<usize>,
    cursor: usize,
) -> Option<(usize, Range<usize>)> {
    let indent = *effective.get(cursor)?;
    let is_blank = rows.get(cursor)?.is_none();
    let next = rows[cursor + 1..]
        .iter()
        .find_map(|row| *row)
        .or(below)
        .unwrap_or(0);
    let previous = rows[..cursor]
        .iter()
        .rev()
        .find_map(|row| *row)
        .or(above)
        .unwrap_or(0);
    let covers = |row: usize, level: usize| guides[row].count > level;
    if !is_blank && next > indent {
        let level = indent.div_ceil(WIDTH);
        let end = (cursor + 1..rows.len())
            .find(|&row| !covers(row, level))
            .unwrap_or(rows.len());
        return (end > cursor + 1).then_some((level, cursor + 1..end));
    }
    if !is_blank && previous > indent {
        let level = indent.div_ceil(WIDTH);
        let start = (0..cursor)
            .rev()
            .find(|&row| !covers(row, level))
            .map_or(0, |row| row + 1);
        return (start < cursor).then_some((level, start..cursor));
    }
    let level = guides[cursor].count.checked_sub(1)?;
    let start = (0..cursor)
        .rev()
        .find(|&row| !covers(row, level))
        .map_or(0, |row| row + 1);
    let end = (cursor..rows.len())
        .find(|&row| !covers(row, level))
        .unwrap_or(rows.len());
    Some((level, start..end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_rows_continue_context_and_active_blocks() {
        let guides = row_guides(&[None, Some(8), None], Some(8), Some(4), Some(1));
        assert_eq!(
            guides.iter().map(|row| row.count).collect::<Vec<_>>(),
            [2, 2, 2]
        );
        assert!(guides.iter().all(|row| row.active == Some(1)));
        let rows = [Some(0), None, Some(4), None, Some(0)];
        for cursor in [0, 2, 4] {
            let guides = row_guides(&rows, None, None, Some(cursor));
            assert_eq!(
                guides.iter().map(|row| row.active).collect::<Vec<_>>(),
                [None, Some(0), Some(0), Some(0), None]
            );
        }
    }
}
