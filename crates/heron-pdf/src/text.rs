use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::{
    interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image,
    ImageDrawProps, InterpreterCache, InterpreterSettings, SoftMask, TransformExt,
};
use hayro::hayro_syntax::Pdf;
use hayro::kurbo::{BezPath, Point, Rect, Shape};
use std::sync::OnceLock;

mod selection;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NormalizedPoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NormalizedRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl NormalizedRect {
    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    fn center_y(self) -> f32 {
        self.y + self.height * 0.5
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextRun {
    pub text: String,
    pub rect: NormalizedRect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextMatch {
    pub text: String,
    pub rects: Vec<NormalizedRect>,
}

#[derive(Clone, Debug)]
pub struct PageText {
    runs: Vec<TextRun>,
    metrics: Vec<GlyphMetrics>,
    normalized: String,
    owners: Vec<usize>,
    selection_index: OnceLock<selection::Index>,
}

#[derive(Clone, Copy, Debug)]
struct GlyphMetrics {
    em_x: f32,
    em_y: f32,
    origin_x: f32,
    baseline: f32,
    advance_x: f32,
}

impl PageText {
    #[cfg(test)]
    fn new(runs: Vec<TextRun>) -> Self {
        let metrics = runs
            .iter()
            .map(|run| {
                let em = (run.rect.height.max(0.004) / 0.7).max(0.001);
                GlyphMetrics {
                    em_x: em,
                    em_y: em,
                    origin_x: run.rect.x,
                    baseline: run.rect.bottom(),
                    advance_x: run.rect.width,
                }
            })
            .collect::<Vec<_>>();
        Self::from_metrics(runs, metrics)
    }

    fn from_metrics(runs: Vec<TextRun>, metrics: Vec<GlyphMetrics>) -> Self {
        debug_assert_eq!(runs.len(), metrics.len());
        let mut normalized = String::new();
        let mut owners = Vec::new();
        for (run_index, run) in runs.iter().enumerate() {
            for character in run
                .text
                .chars()
                .filter(|character| !character.is_whitespace())
            {
                for lowercase in character.to_lowercase() {
                    let mut buffer = [0; 4];
                    normalized.push_str(lowercase.encode_utf8(&mut buffer));
                    owners.resize(normalized.len(), run_index);
                }
            }
        }
        Self {
            runs,
            metrics,
            normalized,
            owners,
            selection_index: OnceLock::new(),
        }
    }

    /// Return the median em height near the insertion and a robust right edge
    /// for the page's body text, in normalized page coordinates.
    pub fn body_metrics_at(&self, y: f32) -> Option<(f32, f32)> {
        let mut letters = Vec::new();
        let mut nearby = Vec::new();
        let mut edges = Vec::new();
        for (run, glyph) in self.runs.iter().zip(&self.metrics) {
            if !(0.005..=0.045).contains(&glyph.em_y) || !run.text.chars().any(char::is_alphabetic)
            {
                continue;
            }
            letters.push(glyph.em_y);
            if (glyph.baseline - y).abs() < 0.075 {
                nearby.push(glyph.em_y);
            }
            if (0.7..=0.97).contains(&run.rect.right()) {
                edges.push(run.rect.right());
            }
        }
        let candidates = if nearby.len() >= 32 {
            &mut nearby
        } else {
            &mut letters
        };
        if candidates.len() < 8 {
            return None;
        }
        let middle = candidates.len() / 2;
        let height = *candidates.select_nth_unstable_by(middle, f32::total_cmp).1;
        let right = if edges.len() >= 32 {
            let rank = edges.len() * 98 / 100;
            *edges.select_nth_unstable_by(rank, f32::total_cmp).1
        } else {
            0.825
        };
        Some((height, right))
    }

    pub fn runs(&self) -> &[TextRun] {
        &self.runs
    }

    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    pub fn text(&self) -> String {
        self.text_range(0..self.runs.len())
    }

    pub fn text_in_rect(&self, rect: NormalizedRect) -> Option<String> {
        let mut first = None;
        let mut end = 0;
        let mut gap = false;
        for (index, run) in self.runs.iter().enumerate() {
            if run.text.trim().is_empty() {
                continue;
            }
            let center_x = run.rect.x + run.rect.width * 0.5;
            let center_y = run.rect.center_y();
            if (rect.x..=rect.right()).contains(&center_x)
                && (rect.y..=rect.bottom()).contains(&center_y)
            {
                if gap {
                    return None;
                }
                first.get_or_insert(index);
                end = index + 1;
            } else if first.is_some() {
                gap = true;
            }
        }
        Some(self.text_range(first?..end))
    }

    /// Visual rows whose glyph centers lie inside the selected rectangle.
    /// Unlike a quote anchor these need not be consecutive in PDF stream order
    /// (e.g. two columns may be interleaved). Never fill gaps with outside text.
    pub fn lines_in_rect(&self, rect: NormalizedRect) -> Vec<TextMatch> {
        self.visual_rows(rect)
            .into_iter()
            .filter_map(|indices| {
                let text = self.text_indices(indices.iter().copied(), false);
                if text.trim().is_empty() {
                    return None;
                }
                let rects = indices.iter().map(|&i| self.runs[i].rect).collect();
                Some(TextMatch { text, rects })
            })
            .collect()
    }

    /// Resolve byte spans on the same visual lines used for MCP citations.
    /// A PDF ligature cannot be split into invented partial glyph bounds.
    pub fn symbols_in_rect(
        &self,
        rect: NormalizedRect,
        requests: &[(usize, std::ops::Range<usize>)],
    ) -> Vec<Option<TextMatch>> {
        let mut rows = Vec::new();
        for indices in self.visual_rows(rect) {
            let mut spans = Vec::new();
            let text = self.render_indices(indices.into_iter(), false, |start, end, index| {
                spans.push((start, end, self.runs[index].rect));
            });
            if !text.trim().is_empty() {
                rows.push((text, spans));
            }
        }
        requests
            .iter()
            .map(|(row, span)| {
                let (text, runs) = rows.get(*row)?;
                let quote = text.trim().get(span.clone())?;
                let padding = text.len() - text.trim_start().len();
                let first = span.start + padding;
                let last = span.end + padding;
                let i = runs.iter().position(|r| r.0 == first)?;
                let j = runs.iter().position(|r| r.1 == last)?;
                let rects = runs.get(i..=j)?.iter().map(|r| r.2).collect();
                Some(TextMatch {
                    text: quote.to_string(),
                    rects,
                })
            })
            .collect()
    }

    fn visual_rows(&self, rect: NormalizedRect) -> Vec<Vec<usize>> {
        let mut indices = self
            .runs
            .iter()
            .enumerate()
            .filter_map(|(i, run)| {
                let r = run.rect;
                ((rect.x..=rect.right()).contains(&(r.x + r.width * 0.5))
                    && (rect.y..=rect.bottom()).contains(&r.center_y())
                    && !run.text.is_empty())
                .then_some(i)
            })
            .collect::<Vec<_>>();
        let y = |i: &usize| {
            let glyph = &self.metrics[*i];
            let rect = self.runs[*i].rect;
            let center = rect.center_y();
            // Some math fonts stack two short bars at the same x to
            // stretch a delimiter. Assign both halves to the same row.
            if self.runs[*i].text == "∥" {
                let other = [i.checked_sub(1), Some(i + 1)]
                    .into_iter()
                    .flatten()
                    .filter_map(|j| self.runs.get(j))
                    .find(|run| {
                        run.text == "∥"
                            && (run.rect.x - rect.x).abs() < glyph.em_x * 0.05
                            && (run.rect.center_y() - center).abs() <= rect.height
                    });
                if let Some(other) = other {
                    return (center + other.rect.center_y()) * 0.5 + glyph.em_y * 0.24;
                }
            }
            if rect.height > glyph.em_y * 0.95
                || (glyph.baseline - center).abs() > glyph.em_y * 0.65
            {
                // A radical, integral or tall delimiter can be drawn from
                // the row above. Use the ink center to find its host row.
                center + glyph.em_y * 0.24
            } else {
                glyph.baseline
            }
        };
        indices.sort_by(|a, b| y(a).total_cmp(&y(b)));
        let mut rows = Vec::new();
        let mut remaining = indices.as_mut_slice();
        while let Some(&first) = remaining.first() {
            // The tops of lowercase letters, capitals and punctuation differ
            // considerably. Assemble by baseline, attaching small scripts to
            // the main line, instead of sorting by the tops of glyphs.
            let mut count = 1;
            let mut main = first;
            for &next in &remaining[1..] {
                let em = self.metrics[main]
                    .em_y
                    .max(self.metrics[next].em_y)
                    .clamp(0.001, 0.08);
                if y(&next) - y(&main) > em * 0.58 {
                    break;
                }
                if self.metrics[next].em_y > self.metrics[main].em_y {
                    main = next;
                }
                count += 1;
            }
            let (line, rest) = remaining.split_at_mut(count);
            remaining = rest;
            // Keep local PDF drawing order for stacked terms. Sorting the
            // numerator and denominator by x alone interleaves their glyphs.
            // Unrelated fragments drawn out of order still need visual order.
            line.sort_unstable();
            if line.windows(2).any(|pair| {
                let [a, b] = [pair[0], pair[1]];
                let em = self.metrics[a].em_x.max(self.metrics[b].em_x).max(0.001);
                let jump = self.runs[a].rect.x - self.runs[b].rect.x;
                jump > 4. * em
                    || (jump > 0.2 * em && (y(&a) - y(&b)).abs() < self.metrics[a].em_y * 0.4)
            }) {
                line.sort_by(|a, b| self.runs[*a].rect.x.total_cmp(&self.runs[*b].rect.x));
            }
            rows.push(line.to_vec());
        }
        rows
    }

    fn text_range(&self, range: std::ops::Range<usize>) -> String {
        self.text_indices(range, true)
    }

    fn text_indices(&self, range: impl Iterator<Item = usize>, detect_breaks: bool) -> String {
        self.render_indices(range, detect_breaks, |_, _, _| {})
    }

    fn render_indices(
        &self,
        range: impl Iterator<Item = usize>,
        detect_breaks: bool,
        mut record: impl FnMut(usize, usize, usize),
    ) -> String {
        let mut output = String::new();
        let mut previous: Option<usize> = None;
        let mut pending_space = false;
        for index in range {
            let run = &self.runs[index];
            if run.text.chars().all(char::is_whitespace) {
                if !output.is_empty() {
                    pending_space = true;
                }
                continue;
            }
            if let Some(previous_index) = previous {
                let previous_run = &self.runs[previous_index];
                let previous_metrics = self.metrics[previous_index];
                let current_metrics = self.metrics[index];
                let em_x = previous_metrics.em_x.max(current_metrics.em_x).max(0.001);
                let em_y = previous_metrics.em_y.max(current_metrics.em_y).max(0.001);
                let line_delta = (run.rect.center_y() - previous_run.rect.center_y()).abs();
                let x_reset = run.rect.x + em_x * 0.25 < previous_run.rect.x;
                if !detect_breaks
                    && run.text == "∥"
                    && previous_run.text == run.text
                    && (run.rect.x - previous_run.rect.x).abs() < em_x * 0.05
                {
                    // A stretched delimiter can consist of stacked identical
                    // pieces. Keep both rectangles, but just one character.
                    continue;
                }
                if !detect_breaks && x_reset && line_delta > em_y * 0.55 {
                    // Keep distinct levels separated without inventing an
                    // operator that is absent from the PDF text layer.
                    pending_space = true;
                }
                if detect_breaks
                    && (line_delta > em_y * 0.78 || (line_delta > em_y * 0.45 && x_reset))
                {
                    output.push('\n');
                } else {
                    let gap = if previous_metrics.advance_x > 0.0 {
                        current_metrics.origin_x
                            - (previous_metrics.origin_x + previous_metrics.advance_x)
                    } else {
                        run.rect.x - previous_run.rect.right()
                    };
                    if (pending_space || gap > em_x * 0.16)
                        && !output.ends_with([' ', '\n'])
                        && !run.text.starts_with(char::is_whitespace)
                    {
                        output.push(' ');
                    }
                }
            }
            pending_space = false;
            record(output.len(), output.len() + run.text.len(), index);
            output.push_str(&run.text);
            previous = Some(index);
        }
        output
    }

    pub fn locate(&self, quote: &str) -> Option<TextMatch> {
        self.locate_occurrence(quote, 0)
    }

    pub fn locate_occurrence(&self, quote: &str, occurrence: usize) -> Option<TextMatch> {
        let needle = normalize_quote(quote);
        if needle.is_empty() {
            return None;
        }
        let (start, matched) = self.normalized.match_indices(&needle).nth(occurrence)?;
        let end = start + matched.len();
        let first = *self.owners.get(start)?;
        let last = *self.owners.get(end.checked_sub(1)?)?;
        let runs = self.runs.get(first..=last)?;
        let mut rects = Vec::new();
        for run in runs {
            append_rect(&mut rects, run.rect, f32::INFINITY);
        }
        Some(TextMatch {
            text: runs.iter().map(|run| run.text.as_str()).collect(),
            rects,
        })
    }
}

fn normalize_quote(quote: &str) -> String {
    quote
        .chars()
        .filter(|character| !character.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

fn same_line(left: NormalizedRect, right: NormalizedRect) -> bool {
    let threshold = left.height.max(right.height).max(0.004) * 0.65;
    (left.center_y() - right.center_y()).abs() <= threshold
}

fn append_rect(rects: &mut Vec<NormalizedRect>, next: NormalizedRect, max_gap: f32) {
    if let Some(current) = rects.last_mut() {
        let gap = (next.x - current.right()).max(current.x - next.right());
        if gap <= max_gap && same_line(*current, next) {
            let right = current.right().max(next.right());
            let bottom = current.bottom().max(next.bottom());
            current.x = current.x.min(next.x);
            current.y = current.y.min(next.y);
            current.width = right - current.x;
            current.height = bottom - current.y;
            return;
        }
    }
    rects.push(next);
}

struct Collector {
    runs: Vec<TextRun>,
    metrics: Vec<GlyphMetrics>,
    page_width: f32,
    page_height: f32,
}

impl<'a> Device<'a> for Collector {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}

    fn push_clip_path(&mut self, _: &ClipPath) {}

    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }

    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}

    fn pop_clip(&mut self) {}

    fn pop_transparency_group(&mut self) {}

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        for glyph in run.glyphs() {
            self.collect_glyph(glyph, props.transform * glyph.transform());
        }
    }
}

impl Collector {
    fn collect_glyph(&mut self, glyph: &Glyph<'_>, transform: hayro::kurbo::Affine) {
        let text = match glyph.as_unicode() {
            Some(BfString::Char(character)) => character.to_string(),
            Some(BfString::String(text)) => text,
            None => return,
        };
        let text = normalize_ligatures(&text);
        if text.is_empty() {
            return;
        }
        let origin = transform * Point::new(0.0, 0.0);
        let x_axis = transform * Point::new(1.0, 0.0) - origin;
        let y_axis = transform * Point::new(0.0, 1.0) - origin;
        let em_x = (x_axis.length() as f32 * 1000.0 / self.page_width).max(0.001);
        let em_y = (y_axis.length() as f32 * 1000.0 / self.page_height).max(0.001);
        let advance_x = match glyph {
            Glyph::Outline(outline) => outline.advance_width(),
            Glyph::Type3(type3) => type3.advance_width(),
        }
        .map(|width| (width as f64 * x_axis.length() / self.page_width as f64) as f32)
        .unwrap_or(0.0);
        let bounds = if text.chars().all(char::is_whitespace) {
            let point = transform.translation();
            Rect::new(point.x, point.y, point.x + 1.0, point.y + 1.0)
        } else {
            match glyph {
                Glyph::Outline(outline) => {
                    let bounds = outline.outline().bounding_box();
                    let corners = [
                        transform * Point::new(bounds.x0, bounds.y0),
                        transform * Point::new(bounds.x1, bounds.y0),
                        transform * Point::new(bounds.x1, bounds.y1),
                        transform * Point::new(bounds.x0, bounds.y1),
                    ];
                    let mut min = corners[0];
                    let mut max = corners[0];
                    for corner in &corners[1..] {
                        min.x = min.x.min(corner.x);
                        min.y = min.y.min(corner.y);
                        max.x = max.x.max(corner.x);
                        max.y = max.y.max(corner.y);
                    }
                    Rect::new(min.x, min.y, max.x, max.y)
                }
                Glyph::Type3(_) => {
                    let point = transform.translation();
                    Rect::new(point.x, point.y - 1.0, point.x + 1.0, point.y)
                }
            }
        };
        if ![bounds.x0, bounds.y0, bounds.x1, bounds.y1]
            .iter()
            .all(|value| value.is_finite())
        {
            return;
        }
        let x = (bounds.x0 as f32 / self.page_width).clamp(0.0, 1.0);
        let y = (bounds.y0 as f32 / self.page_height).clamp(0.0, 1.0);
        let right = (bounds.x1 as f32 / self.page_width).clamp(x, 1.0);
        let bottom = (bounds.y1 as f32 / self.page_height).clamp(y, 1.0);
        self.runs.push(TextRun {
            text: if text.chars().all(char::is_whitespace) {
                " ".to_string()
            } else {
                text
            },
            rect: NormalizedRect {
                x,
                y,
                width: right - x,
                height: bottom - y,
            },
        });
        self.metrics.push(GlyphMetrics {
            em_x,
            em_y,
            origin_x: (origin.x as f32 / self.page_width).clamp(0.0, 1.0),
            baseline: (origin.y as f32 / self.page_height).clamp(0.0, 1.0),
            advance_x,
        });
    }
}

fn normalize_ligatures(text: &str) -> String {
    if !text
        .chars()
        .any(|character| ('\u{FB00}'..='\u{FB06}').contains(&character))
    {
        return text.to_string();
    }
    let mut normalized = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\u{FB00}' => normalized.push_str("ff"),
            '\u{FB01}' => normalized.push_str("fi"),
            '\u{FB02}' => normalized.push_str("fl"),
            '\u{FB03}' => normalized.push_str("ffi"),
            '\u{FB04}' => normalized.push_str("ffl"),
            '\u{FB05}' => normalized.push_str("st"),
            '\u{FB06}' => normalized.push_str("st"),
            _ => normalized.push(character),
        }
    }
    normalized
}

pub(crate) fn extract(pdf: &Pdf, index: usize) -> PageText {
    let page = &pdf.pages()[index];
    let (page_width, page_height) = page.render_dimensions();
    let initial = page.initial_transform(true).to_kurbo();
    let cache = InterpreterCache::new();
    let mut context = Context::new(
        initial,
        Rect::new(0.0, 0.0, page_width as f64, page_height as f64),
        &cache,
        page.xref(),
        InterpreterSettings::default(),
    );
    let mut collector = Collector {
        runs: Vec::new(),
        metrics: Vec::new(),
        page_width,
        page_height,
    };
    interpret_page(page, &mut context, &mut collector);
    PageText::from_metrics(collector.runs, collector.metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, x: f32, y: f32) -> TextRun {
        run_with_width(text, x, y, 0.03)
    }

    fn run_with_width(text: &str, x: f32, y: f32, width: f32) -> TextRun {
        TextRun {
            text: text.to_string(),
            rect: NormalizedRect {
                x,
                y,
                width,
                height: 0.02,
            },
        }
    }

    #[test]
    fn body_em_uses_nearby_text_then_falls_back_to_page() {
        let mut runs = vec![run("a", 0.1, 0.3); 40];
        runs.extend(vec![run("b", 0.1, 0.8); 90]);
        let mut page = PageText::new(runs);
        for (i, m) in page.metrics.iter_mut().enumerate() {
            m.em_y = match i {
                0..=5 => 0.026,
                6..=39 => 0.012,
                _ => 0.015,
            };
        }
        assert_eq!(page.body_metrics_at(0.3), Some((0.012, 0.825)));
        assert_eq!(page.body_metrics_at(0.5), Some((0.015, 0.825)));
        assert_eq!(PageText::new(vec![]).body_metrics_at(0.5), None);
    }

    #[test]
    fn selection_rows_never_bridge_an_interleaved_column_or_expand_the_box() {
        let page = PageText::new(vec![
            run("two", 0.15, 0.2),
            run("hidden", 0.65, 0.1),
            run("part", 0.22, 0.1),
            run("elsewhere", 0.01, 0.13),
            run("one", 0.15, 0.1),
            run("outside", 0.15, 0.30),
        ]);
        let rect = NormalizedRect {
            x: 0.1,
            y: 0.08,
            width: 0.25,
            height: 0.18,
        };
        assert!(page.text_in_rect(rect).is_none());
        let rows = page.lines_in_rect(rect);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].text, "one part");
        assert_eq!(rows[1].text, "two");
        assert!(rows
            .iter()
            .flat_map(|row| &row.rects)
            .all(|run| run.x <= rect.right()));
        assert!(page.lines_in_rect(NormalizedRect::default()).is_empty());
    }

    #[test]
    fn pdf_area_extracts_only_contiguous_glyphs_preserving_layout() {
        let page = PageText::new(vec![
            run("outside", 0.01, 0.1),
            run("Flash", 0.1, 0.1),
            run("Attention", 0.17, 0.1),
            run("next", 0.1, 0.2),
            run("outside", 0.7, 0.2),
            run("column", 0.1, 0.3),
        ]);
        let rect = NormalizedRect {
            x: 0.09,
            y: 0.09,
            width: 0.15,
            height: 0.15,
        };
        assert_eq!(
            page.text_in_rect(rect).as_deref(),
            Some("Flash Attention\nnext")
        );
        assert!(page
            .text_in_rect(NormalizedRect {
                height: 0.25,
                ..rect
            })
            .is_none());
        assert!(page
            .text_in_rect(NormalizedRect { x: 0.45, ..rect })
            .is_none());
    }

    #[test]
    fn quote_location_ignores_whitespace_and_merges_lines() {
        let page = PageText::new(vec![
            run("Flash", 0.1, 0.1),
            run(" ", 0.13, 0.1),
            run("Attention", 0.14, 0.1),
            run("fast", 0.1, 0.2),
        ]);
        let found = page.locate("flash attention").expect("title");
        assert_eq!(found.rects.len(), 1);
        assert!(found.text.contains("Attention"));
        assert!(page.locate_occurrence("attention", 1).is_none());
        assert!(page.locate("   ").is_none());
    }

    #[test]
    fn text_reconstructs_word_spacing_and_line_breaks() {
        let page = PageText::new(vec![
            run_with_width("F", 0.1, 0.1, 0.01),
            run_with_width("lash", 0.108, 0.1, 0.04),
            run_with_width("Attention", 0.17, 0.1, 0.06),
            run_with_width("next", 0.1, 0.2, 0.04),
        ]);
        assert_eq!(page.text(), "Flash Attention\nnext");
    }

    #[test]
    fn text_drops_whitespace_before_a_line_break() {
        let page = PageText::new(vec![
            run("word", 0.1, 0.1),
            run(" ", 0.14, 0.1),
            run("next", 0.1, 0.2),
        ]);
        assert_eq!(page.text(), "word\nnext");
    }

    #[test]
    fn normalizes_common_presentation_form_ligatures() {
        assert_eq!(
            normalize_ligatures("\u{FB00}\u{FB01}\u{FB02}\u{FB03}\u{FB04}\u{FB05}\u{FB06}"),
            "fffiflffifflstst"
        );
    }

    #[test]
    fn numbered_review_resolves_exact_glyphs_not_spaces_or_partial_ligatures() {
        let page = PageText::new(vec![
            run_with_width("α", 0.1, 0.1, 0.01),
            run_with_width("ij", 0.11, 0.1, 0.02),
            run_with_width("β", 0.2, 0.1, 0.01),
        ]);
        let area = NormalizedRect {
            x: 0.,
            y: 0.,
            width: 1.,
            height: 1.,
        };
        let text = &page.lines_in_rect(area)[0].text;
        let begin = text.find('β').unwrap();
        let spans = page.symbols_in_rect(
            area,
            &[(0, 0..4), (0, begin..begin + 2), (0, 0..3), (1, 0..1)],
        );
        assert_eq!(spans[0].as_ref().unwrap().rects.len(), 2);
        assert_eq!(spans[1].as_ref().unwrap().text, "β");
        assert_eq!(spans[1].as_ref().unwrap().rects[0].x, 0.2);
        assert!(spans[2].is_none() && spans[3].is_none());
    }
}
