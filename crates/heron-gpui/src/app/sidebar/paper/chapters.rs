use super::*;

pub(super) struct Chapter {
    pub(super) title: String,
    pub(super) depth: usize,
    pub(super) location: Option<usize>,
}

#[derive(Default)]
pub(in crate::app) struct Chapters {
    pub(super) rows: Vec<Chapter>,
    pub(super) warning: Option<&'static str>,
    locations: Vec<(usize, usize)>,
}

impl Chapters {
    fn new(rows: Vec<Chapter>, warning: Option<&'static str>) -> Self {
        let mut locations: Vec<_> = rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| Some((row.location?, index)))
            .collect();
        locations.sort_unstable();
        locations.dedup_by_key(|entry| entry.0);
        Self {
            rows,
            warning,
            locations,
        }
    }

    pub(super) fn at(&self, location: usize) -> Option<usize> {
        let end = self.locations.partition_point(|entry| entry.0 <= location);
        Some(self.locations[end.checked_sub(1)?].1)
    }

    pub(in crate::app) fn pdf(document: &PdfDocument) -> Self {
        match document.outline() {
            Ok(outline) => Self::bookmarks(outline, document.page_count()),
            Err(_) => Self::new(Vec::new(), Some("无法读取书签，仍可按页浏览")),
        }
    }

    pub(super) fn bookmarks(outline: heron_pdf::PdfOutline, pages: usize) -> Self {
        let rows = outline
            .entries
            .into_iter()
            .map(|entry| Chapter {
                title: entry.title,
                depth: entry.depth,
                location: entry
                    .page_index
                    .filter(|page| *page < pages)
                    .map(|page| page + 1),
            })
            .collect();
        Self::new(rows, outline.truncated.then_some("仅显示部分书签"))
    }

    pub(super) fn markdown(model: &MarkdownModel, ranges: &[(usize, usize)]) -> Self {
        let rows = model
            .headings()
            .iter()
            .filter_map(|heading| {
                let block = model
                    .blocks()
                    .partition_point(|block| block.range.end <= heading.range.start);
                Some(Chapter {
                    title: heading.text.clone(),
                    depth: usize::from(heading.level.number() - 1),
                    location: Some(ranges.get(block)?.0),
                })
            })
            .collect();
        Self::new(rows, None)
    }
}
