use super::*;

pub(super) struct Parser {
    highlighter: SyntaxHighlighter,
    source: ropey::Rope,
    pub(super) revision: u64,
}

impl Parser {
    pub(super) fn update(
        previous: Option<Self>,
        source: ropey::Rope,
        revision: u64,
        replaced: Option<Range<usize>>,
        language: &'static str,
    ) -> Self {
        let Some(mut parser) = previous else {
            let mut highlighter = SyntaxHighlighter::new(language);
            highlighter.update(None, &Rope::from(source.to_string()), None);
            return Self {
                highlighter,
                source,
                revision,
            };
        };
        if parser.revision == revision {
            return parser;
        }
        let old = &parser.source;
        let rows = replaced.unwrap_or_else(|| changed_lines(old, &source));
        let start = old.line_to_byte(rows.start);
        let old_end = old.line_to_byte(rows.end);
        let new_end = source.line_to_byte(source.len_lines() - (old.len_lines() - rows.end));
        let mut text = parser.highlighter.text().clone();
        let start_position = point_at(&text, start);
        let old_end_position = point_at(&text, old_end);
        text.remove(start..old_end);
        text.insert(start, &source.byte_slice(start..new_end).to_string());
        let edit = InputEdit {
            start_byte: start,
            old_end_byte: old_end,
            new_end_byte: new_end,
            start_position,
            old_end_position,
            new_end_position: point_at(&text, new_end),
        };
        parser.highlighter.update(Some(edit), &text, None);
        parser.source = source;
        parser.revision = revision;
        parser
    }

    pub(super) fn styles(&self, visible: Range<usize>) -> Styles {
        const MARGIN: usize = 8192;
        let text = &self.source;
        let first = text.byte_to_char(visible.start.saturating_sub(MARGIN));
        let last = text.byte_to_char((visible.end + MARGIN).min(text.len_bytes()));
        let bytes = text.char_to_byte(first)..text.char_to_byte(last);
        let colors = self
            .highlighter
            .styles(&bytes, editor_theme().as_ref())
            .into_iter()
            .filter_map(|(range, style)| {
                let mut color = style.color?;
                color.l = color.l.min(0.38);
                Some((range, color))
            })
            .collect();
        Styles {
            revision: self.revision,
            bytes,
            colors,
        }
    }
}

fn point_at(text: &Rope, byte: usize) -> Point {
    let point = text.offset_to_point(byte);
    Point::new(point.row, point.column)
}

fn changed_lines(old: &ropey::Rope, new: &ropey::Rope) -> Range<usize> {
    let prefix = old
        .lines()
        .zip(new.lines())
        .take_while(|(before, after)| before == after)
        .count();
    let suffix = (0..old.len_lines().min(new.len_lines()) - prefix)
        .take_while(|index| {
            old.line(old.len_lines() - index - 1) == new.line(new.len_lines() - index - 1)
        })
        .count();
    prefix..old.len_lines() - suffix
}
