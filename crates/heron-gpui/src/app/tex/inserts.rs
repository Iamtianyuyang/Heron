use super::*;
use crate::app::pdf::zoom;
use std::{cell::Cell, rc::Rc};

const UNITS: f32 = 1_000_000.;
fn cut_y(start: u32, end: u32, part: f32) -> u32 {
    (start + ((end - start) as f32 * part.clamp(0., 1.)).round() as u32).clamp(1, 999_999)
}
// The text layer can have overlapping line boxes, or omit the bottom of a
// descender. Check the actual rows across the paper, including other columns.
fn clean_seam(image: &RenderImage, start: u32, end: u32, raw: u32) -> Option<u32> {
    let size = image.size(0);
    let stride = size.width.0 as usize * 4;
    let height = size.height.0 as usize;
    let bytes = image.as_bytes(0)?;
    if stride == 0 || height == 0 {
        return None;
    }
    let row = |y: u32| y as f32 / UNITS * height as f32;
    let target = row(raw);
    let first = row(start.max(raw.saturating_sub(16_000))).ceil() as usize;
    let last = row(end.min(raw + 16_000)).floor() as usize;
    let mut best = None;
    let mut distance = f32::INFINITY;
    let mut gap = first;
    // Require white space on both sides of the seam. In a wide blank
    // area preserve the click rather than pulling it towards the midpoint.
    let pad = (height as f32 * 0.001).ceil().max(1.);
    for y in first..=last {
        if y < last
            && bytes
                .get(y * stride..(y + 1) * stride)?
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[3] < 40 || p[..3].iter().all(|&v| v >= 230))
        {
            continue;
        }
        if y - gap >= 2 {
            let inset = pad.min((y - gap) as f32 * 0.5);
            let seam = target.clamp(gap as f32 + inset, y as f32 - inset);
            if (target - seam).abs() < distance {
                distance = (target - seam).abs();
                best = Some((seam / height as f32 * UNITS).round() as u32);
            }
        }
        gap = y + 1;
    }
    best.filter(|&y| y > start && y < end)
}
fn position(anchor: &StickyAnchor) -> u32 {
    match anchor {
        StickyAnchor::Paper { y_ppm, .. } => *y_ppm,
        _ => 0,
    }
}
impl HeronApp {
    pub(super) fn cut_position(&self, start: u32, end: u32, part: f32) -> u32 {
        let raw = cut_y(start, end, part);
        let Some(pdf) = self.document.as_ref().and_then(|d| d.pdf.as_ref()) else {
            return raw;
        };
        pdf.pages
            .get(&pdf.current_page)
            .and_then(|image| clean_seam(image, start, end, raw))
            .unwrap_or(raw)
    }
    pub(super) fn page_anchor(&self, y: u32) -> Option<StickyAnchor> {
        let doc = self.document.as_ref()?;
        let pdf = doc.pdf.as_ref()?;
        Some(StickyAnchor::Paper {
            path: doc.path.clone(),
            digest: doc.pdf_digest.clone()?,
            page: pdf.current_page as u32 + 1,
            page_count: pdf.document.page_count() as u32,
            x_ppm: 500000,
            y_ppm: y,
        })
    }
    pub(super) fn on_current_page(&self, anchor: &StickyAnchor) -> bool {
        self.page_anchor(position(anchor)).as_ref() == Some(anchor)
    }
    pub(super) fn has_inserts(&self) -> bool {
        self.records().any(|h| self.on_current_page(&h.anchor))
    }
    pub(in crate::app) fn insert_paper_scroll(&self) -> Option<&ScrollHandle> {
        let editing = self
            .tex
            .insert
            .as_ref()
            .is_some_and(|d| self.on_current_page(&d.anchor));
        (self.tex.cutting || (!self.tex.hidden && (editing || self.has_inserts())))
            .then_some(&self.tex.scroll)
    }
    pub(super) fn toggle_cut(&mut self, cx: &mut Context<Self>) {
        if self.tex.insert.is_some() || self.tex.saving || self.guard_paper_note("剪开", cx) {
            self.tex_message("请先完成当前编辑或批注", Tone::Warn, cx);
            return;
        }
        if self.page_anchor(0).is_none() {
            self.tex_message("PDF 尚未就绪", Tone::Warn, cx);
            return;
        }
        self.tex.moving = None;
        self.tex.guide = None;
        if self.insert_paper_scroll().is_none() {
            if let Some(pdf) = self.document.as_ref().and_then(|d| d.pdf.as_ref()) {
                let paper = self.paired_pdf_scroll().unwrap_or(&pdf.scroll);
                self.tex.scroll.set_offset(paper.offset());
            }
        }
        self.tex.cutting = !self.tex.cutting;
        self.tex.hidden = false;
        self.tex_message(
            if self.tex.cutting {
                "点击论文行间空隙插入 LaTeX · Esc 取消"
            } else {
                "已取消剪开"
            },
            Tone::Info,
            cx,
        )
    }
    pub(super) fn begin_insert(
        &mut self,
        anchor: StickyAnchor,
        hit: Option<Hit>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tex.saving || self.tex.insert.is_some() || !self.on_current_page(&anchor) {
            return;
        }
        let Some(s) = self.session.as_ref() else {
            return;
        };
        let stamp = s.sticky_stamp();
        if let Some(id) = self.tex.moving.take() {
            self.write_tex(StickyChange::Move { id, anchor }, stamp, false, cx);
            return;
        }
        let (id, original, mode, targets) = match hit {
            Some(Hit {
                id,
                record:
                    Record::Formula {
                        text,
                        mode,
                        targets,
                    },
                ..
            }) => (
                Some(id),
                text,
                if mode == Mode::Rendered {
                    Mode::Both
                } else {
                    mode
                },
                targets,
            ),
            _ => (None, String::new(), Mode::Both, vec![]),
        };
        self.tex.actual_size.remove("");
        let field = Field::new(original.clone(), false, w, cx);
        field.focus(w, cx);
        self.tool_effects.cut =
            (id.is_none() && self.tex.cutting && !cx.reduce_motion()).then(std::time::Instant::now);
        self.tex.cutting = false;
        self.tex.reveal = Some(id.clone().unwrap_or_default());
        self.tex.insert = Some(Insert {
            field,
            id,
            original,
            mode,
            targets,
            anchor,
            stamp,
        });
        self.tex_message("输入 LaTeX，可关联右侧代码", Tone::Info, cx)
    }
    pub(super) fn insert_needs_confirmation(&self, cx: &gpui::App) -> bool {
        self.tex.insert.as_ref().is_some_and(|d| {
            !d.targets.is_empty() && !d.original.is_empty() && d.original != d.field.text(cx)
        })
    }
    pub(super) fn save_insert(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &self.tex.insert else { return };
        if d.field.state.read(cx).is_composing() {
            return;
        }
        let text = d.field.text(cx);
        if text.trim().is_empty() {
            self.tex_message("请先输入 LaTeX", Tone::Warn, cx);
            return;
        }
        if !self.on_current_page(&d.anchor) {
            self.tex_message("请回到插入位置核对", Tone::Warn, cx);
            return;
        }
        let record = Record::Formula {
            text,
            mode: d.mode,
            targets: d.targets.clone(),
        };
        let body = record.body();
        let change = if let Some(id) = &d.id {
            StickyChange::Edit {
                id: id.clone(),
                body,
            }
        } else {
            StickyChange::Create {
                body,
                anchor: d.anchor.clone(),
            }
        };
        self.write_tex(change, d.stamp.clone(), true, cx)
    }
}

mod card;
mod page;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cut_clears_descenders_in_both_columns_without_crossing_other_inserts() {
        let mut pixels = vec![255; 4 * 10 * 1000];
        for (column, rows) in [(1, 485..500), (9, 489..503), (1, 507..520)] {
            for y in rows {
                let i = 4 * (10 * y + column);
                pixels[i..i + 3].fill(0);
            }
        }
        let buffer = image::RgbaImage::from_raw(10, 1000, pixels).unwrap();
        let page = RenderImage::new([image::Frame::new(buffer)]);
        let y = clean_seam(&page, 0, 1_000_000, 499_000).unwrap();
        assert!((504_000..507_000).contains(&y));
        assert_eq!(clean_seam(&page, 0, 1_000_000, 250_000), Some(250_000));
        assert_eq!(clean_seam(&page, 489_000, 502_000, 499_000), None);
        assert_eq!(cut_y(489_000, 509_000, 0.5), 499_000);
    }
}
