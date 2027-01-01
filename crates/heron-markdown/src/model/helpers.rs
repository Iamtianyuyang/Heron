use super::*;

pub(super) fn merge_ranges(start: Range<usize>, child: Option<Range<usize>>) -> Range<usize> {
    match child {
        Some(child) => Range {
            start: start.start.min(child.start),
            end: start.end.max(child.end),
        },
        None => start,
    }
}

pub(super) fn paragraph_or_display_math(spans: Vec<InlineSpan>, range: Range<usize>) -> Block {
    let visible = spans
        .iter()
        .filter(|span| !matches!(&span.kind, InlineSpanKind::Text(text) if text.trim().is_empty()))
        .collect::<Vec<_>>();
    if visible.len() == 1 {
        if let InlineSpanKind::Math(formula) = &visible[0].kind {
            if formula.display {
                return Block {
                    kind: BlockKind::MathBlock {
                        formula: formula.clone(),
                    },
                    range,
                };
            }
        }
    }
    Block {
        kind: BlockKind::Paragraph { inlines: spans },
        range,
    }
}

#[derive(Default)]
pub(super) struct HeadingSlugger {
    pub(super) occurrences: HashMap<String, u32>,
}

impl HeadingSlugger {
    pub(super) fn slug(&mut self, text: &str) -> String {
        let base = slugify_heading(text);
        if base.is_empty() {
            return base;
        }
        let mut result = base.clone();
        while self.occurrences.contains_key(&result) {
            let count = self.occurrences.get(&base).copied().unwrap_or(0) + 1;
            self.occurrences.insert(base.clone(), count);
            result = format!("{base}-{count}");
        }
        self.occurrences.insert(result.clone(), 0);
        result
    }

    pub(super) fn reserve(&mut self, id: &str) {
        self.occurrences.entry(id.to_string()).or_insert(0);
    }
}

pub fn slugify_heading(text: &str) -> String {
    let mut slug = String::new();
    for character in text.trim().to_lowercase().chars() {
        if character.is_alphanumeric() || matches!(character, '_' | '-') {
            slug.push(character);
        } else if character.is_whitespace() {
            slug.push('-');
        }
    }
    slug
}
