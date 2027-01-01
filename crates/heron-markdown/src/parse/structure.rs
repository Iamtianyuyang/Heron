use super::*;

pub(super) struct MathSpan {
    pub(super) range: Range<usize>,
    pub(super) content: String,
    pub(super) display: bool,
}

#[derive(Debug, Default)]
pub(super) struct DocumentStructure {
    pub(super) code_ranges: Vec<Range<usize>>,
    pub(super) inline_containers: Vec<Range<usize>>,
}

pub(super) struct ContainerFrame {
    pub(super) candidate: bool,
    pub(super) range: Option<Range<usize>>,
}

pub(super) fn is_inline_container_start(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::Paragraph
            | Tag::Heading { .. }
            | Tag::TableCell
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Item
            | Tag::FootnoteDefinition(_)
    )
}

pub(super) fn is_block_start(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::Paragraph
            | Tag::Heading { .. }
            | Tag::BlockQuote(_)
            | Tag::CodeBlock(_)
            | Tag::HtmlBlock
            | Tag::List(_)
            | Tag::Item
            | Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Table(_)
            | Tag::TableHead
            | Tag::TableRow
            | Tag::TableCell
            | Tag::MetadataBlock(_)
    )
}

pub(super) fn accumulate_inline(frames: &mut [ContainerFrame], range: &Range<usize>) {
    let Some(frame) = frames.last_mut() else {
        return;
    };
    if !frame.candidate {
        return;
    }
    match &mut frame.range {
        Some(existing) => {
            existing.start = existing.start.min(range.start);
            existing.end = existing.end.max(range.end);
        }
        None => frame.range = Some(range.clone()),
    }
}

pub(super) fn analyze_structure(source: &str, options: Options) -> DocumentStructure {
    let mut structure = DocumentStructure::default();
    let mut frames: Vec<ContainerFrame> = Vec::new();
    let mut code_depth = 0usize;
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                let code_block = matches!(tag, Tag::CodeBlock(_));
                if code_block {
                    code_depth += 1;
                    structure.code_ranges.push(range.clone());
                }
                if is_block_start(&tag) {
                    frames.push(ContainerFrame {
                        candidate: is_inline_container_start(&tag),
                        range: None,
                    });
                } else if code_depth > 0 {
                    if let Some(last) = structure.code_ranges.last_mut() {
                        last.end = last.end.max(range.end);
                    }
                } else {
                    accumulate_inline(&mut frames, &range);
                }
            }
            Event::End(end) => {
                if matches!(end, TagEnd::CodeBlock) {
                    if let Some(last) = structure.code_ranges.last_mut() {
                        last.end = last.end.max(range.end);
                    }
                    code_depth = code_depth.saturating_sub(1);
                    frames.pop();
                } else if is_block_end(end) {
                    if let Some(frame) = frames.pop() {
                        if frame.candidate {
                            if let Some(container) = frame.range {
                                structure.inline_containers.push(container);
                            }
                        }
                    }
                } else if code_depth > 0 {
                    if let Some(last) = structure.code_ranges.last_mut() {
                        last.end = last.end.max(range.end);
                    }
                } else {
                    accumulate_inline(&mut frames, &range);
                }
            }
            Event::Code(_) if code_depth == 0 => {
                structure.code_ranges.push(range.clone());
                accumulate_inline(&mut frames, &range);
            }
            _ => {
                if code_depth > 0 {
                    if let Some(last) = structure.code_ranges.last_mut() {
                        last.end = last.end.max(range.end);
                    }
                } else {
                    accumulate_inline(&mut frames, &range);
                }
            }
        }
    }
    sort_and_merge(&mut structure.code_ranges);
    structure.inline_containers.sort_by_key(|range| range.start);
    structure
}

pub(super) fn sort_and_merge(ranges: &mut Vec<Range<usize>>) {
    ranges.sort_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges.drain(..) {
        if let Some(last) = merged.last_mut() {
            if range.start <= last.end {
                last.end = last.end.max(range.end);
                continue;
            }
        }
        merged.push(range);
    }
    *ranges = merged;
}

pub(super) fn choose_math_sentinel(source: &str) -> u8 {
    let bytes = source.as_bytes();
    (1u8..=8)
        .chain(14..=31)
        .find(|candidate| !bytes.contains(candidate))
        .unwrap_or(1)
}
