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
    fn cut_position(&self, start: u32, end: u32, part: f32) -> u32 {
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
    fn on_current_page(&self, anchor: &StickyAnchor) -> bool {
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
    fn insert_card(
        &self,
        hit: Hit,
        editing: bool,
        formula: &heron_markdown::MathFormula,
        mut style: super::formula::PaperType,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Record::Formula {
            text,
            mode,
            targets,
        } = &hit.record
        else {
            return div().into_any_element();
        };
        let id = hit.id.clone();
        let font = style.font;
        let visible = style.visible;
        let folded = !editing && self.tex.folded.contains(&id);
        let reading = !editing && !folded;
        let compact = reading && self.tex.show_tools.as_ref() != Some(&id);
        let margin_tools = compact && *mode == Mode::Rendered && targets.is_empty();
        if margin_tools {
            style.available -= px(40.);
        }
        let mut header = row().px(px(0.)).py(px(0.)).flex_wrap();
        for (i, t) in targets.iter().enumerate() {
            let target = t.clone();
            let label = if t.live(self) {
                t.label()
            } else {
                format!("待核对 {}", t.label())
            };
            header = header.child(tool(
                format!("tex-jump-{id}-{i}"),
                label,
                true,
                cx,
                move |a, w, cx| a.jump_target(&target, w, cx),
            ));
            if editing {
                header = header.child(tool(
                    format!("tex-unlink-{id}-{i}"),
                    "×",
                    false,
                    cx,
                    move |a, _, cx| {
                        if let Some(d) = a.tex.insert.as_mut().filter(|d| i < d.targets.len()) {
                            d.targets.remove(i);
                            cx.notify()
                        }
                    },
                ));
            }
        }
        header = header.child(div().flex_1());
        if !folded && !compact {
            for (m, label) in [
                (Mode::Source, "LaTeX"),
                (Mode::Rendered, "渲染"),
                (Mode::Both, "两者"),
            ] {
                let current = hit.clone();
                header = header.child(tool(
                    format!("tex-mode-{id}-{m:?}"),
                    label,
                    *mode == m,
                    cx,
                    move |a, _, cx| {
                        if !editing && a.tex.insert.is_some() {
                            a.tex_message("请先完成当前编辑", Tone::Warn, cx);
                            return;
                        }
                        if editing {
                            if let Some(d) = a.tex.insert.as_mut() {
                                d.mode = m;
                                cx.notify()
                            }
                        } else if let Record::Formula { text, targets, .. } = &current.record {
                            let Some(s) = &a.session else { return };
                            let body = Record::Formula {
                                text: text.clone(),
                                mode: m,
                                targets: targets.clone(),
                            }
                            .body();
                            a.write_tex(
                                StickyChange::Edit {
                                    id: current.id.clone(),
                                    body,
                                },
                                s.sticky_stamp(),
                                false,
                                cx,
                            )
                        }
                    },
                ))
            }
        }
        if !editing && (!compact || *mode != Mode::Rendered) {
            let target = hit.clone();
            header = header.child(insert_option_tool(
                format!("tex-edit-{id}"),
                "编辑",
                "编辑插入内容",
                compact,
                cx,
                move |a, w, cx| a.begin_insert(target.anchor.clone(), Some(target.clone()), w, cx),
            ));
        }
        if !editing && !compact {
            let key = id.clone();
            let fold = id.clone();
            header = header
                .child(tool(
                    format!("tex-move-{id}"),
                    "移动",
                    false,
                    cx,
                    move |a, _, cx| {
                        if a.tex.insert.is_none() {
                            a.tex.cutting = true;
                            a.tex.moving = Some(key.clone());
                            a.tex_message("点击新的插入位置", Tone::Info, cx)
                        }
                    },
                ))
                .child(tool(
                    format!("tex-fold-{id}"),
                    if folded { "展开" } else { "收起" },
                    false,
                    cx,
                    move |a, _, cx| {
                        if !a.tex.folded.remove(&fold) {
                            a.tex.folded.insert(fold.clone());
                        }
                        cx.notify()
                    },
                ))
        }
        if reading {
            // A saved insert reads quietly: the card body stays untouched and
            // only the way back into editing plus one entry sits on the header.
            let key = id.clone();
            let label = if !compact {
                "完成"
            } else if *mode == Mode::Rendered {
                "···"
            } else {
                "更多"
            };
            header = header.child(insert_option_tool(
                format!("tex-options-{id}"),
                label,
                if compact {
                    "插入内容的更多操作"
                } else {
                    "收起插入操作"
                },
                compact,
                cx,
                move |a, _, cx| {
                    a.tex.show_tools = compact.then(|| key.clone());
                    cx.notify()
                },
            ));
        }
        let mut card = div()
            .relative()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .px(px(14.))
            .py(px(6.))
            .gap(px(tokens::GRID))
            .bg(rgb(PANEL))
            .when(!compact, |b| b.border_y_1().border_color(rgb(tokens::LINE)))
            // The compact source toolbar gains its 1px rules when it expands;
            // reserving invisible edges keeps the paper from shifting a pixel.
            .when(compact && *mode != Mode::Rendered, |b| {
                b.border_y_1().border_color(rgb(PANEL))
            })
            .text_size(px(tokens::CAPTION))
            .when(margin_tools, |b| b.min_h(px(38.)).px(px(34.)))
            .child(if margin_tools {
                header.absolute().right(px(4.) + visible.right).top(px(5.))
            } else {
                visible.fit(header)
            })
            .when(!editing || !self.insert_needs_confirmation(cx), |b| {
                b.child(self.tex_port(targets.clone(), tokens::ACCENT, cx))
            });
        if !folded {
            if *mode != Mode::Rendered {
                if let Some(d) = self.tex.insert.as_ref().filter(|_| editing) {
                    let width =
                        (f32::from(style.available - visible.left - visible.right) - 20.).max(1.);
                    let line = tokens::paper_leading(font);
                    let rows = text
                        .lines()
                        .map(|s| {
                            ((s.chars()
                                .map(|c| if c.is_ascii() { 1 } else { 2 })
                                .sum::<usize>() as f32
                                * font
                                * 0.62)
                                / width)
                                .ceil()
                                .max(1.)
                        })
                        .sum::<f32>();
                    card = card.child(
                        visible
                            .fit(div())
                            .debug_selector(|| "tex-source-editor".into())
                            .h(px((rows * line + 26.).clamp(74., 320.)))
                            .bg(rgb(tokens::CODE_RAIL))
                            .rounded(px(tokens::GRID))
                            .overflow_hidden()
                            .child(d.field.view("插入 LaTeX", font, line)),
                    )
                } else {
                    card = card.child(
                        visible
                            .fit(div())
                            .debug_selector(|| "tex-source-text".into())
                            .font_family(code_font())
                            .text_size(px(font))
                            .line_height(px(tokens::paper_leading(font)))
                            .child(text.clone()),
                    )
                }
            }
            if *mode != Mode::Source {
                card = card.child(super::formula::preview(
                    (text, formula),
                    style,
                    &id,
                    self.tex.actual_size.get(&id).cloned(),
                    window,
                    cx,
                ))
            }
        }
        if editing {
            let changed = self.insert_needs_confirmation(cx);
            card = card.child(
                visible
                    .fit(row())
                    .px(px(0.))
                    .flex_wrap()
                    .when(self.reading_pair.is_some(), |r| {
                        r.child(tool(
                            "tex-bind",
                            "关联代码",
                            self.tex.pair.is_some(),
                            cx,
                            |a, _, cx| {
                                a.tex.pair = if a.tex.pair.is_some() {
                                    None
                                } else {
                                    Some(Binding::Formula)
                                };
                                cx.notify()
                            },
                        ))
                    })
                    .child(div().flex_1())
                    .child(tool("tex-cancel", "取消", false, cx, |a, w, cx| {
                        if !a.tex.saving {
                            a.tex.insert = None;
                            a.tex.pair = None;
                            w.focus(&a.root_focus, cx);
                            cx.notify()
                        }
                    }))
                    .child(tool(
                        "tex-store",
                        if self.tex.saving {
                            "保存中…"
                        } else if changed {
                            "确认原关联并保存"
                        } else {
                            "保存"
                        },
                        true,
                        cx,
                        |a, _, cx| a.save_insert(cx),
                    )),
            )
        }
        if self.tex.reveal.as_deref() == Some(&id) {
            let entity = cx.entity();
            card = card.child(
                gpui::canvas(
                    move |bounds, w, _| {
                        let entity = entity.clone();
                        w.on_next_frame(move |_, cx| {
                            entity.update(cx, |a, cx| {
                                if a.tex.reveal.as_deref() != Some(&id) {
                                    return;
                                }
                                a.tex.reveal = None;
                                let scroll = &a.tex.scroll;
                                let offset = scroll.offset().y + scroll.bounds().top()
                                    - bounds.top()
                                    + px(50.);
                                scroll.set_offset(point(scroll.offset().x, offset.min(px(0.))));
                                cx.notify()
                            })
                        })
                    },
                    |_, _, _, _| (),
                )
                .absolute()
                .size_full(),
            )
        }
        if editing && hit.id.is_empty() && self.tool_effects.cut.is_some() {
            let start = self.tool_effects.cut;
            let skin = self.tool_library[0].pack.clone();
            card = card.child(
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        let p = crate::app::tool_motion::progress(start, 420., window, cx);
                        if p < 1. {
                            crate::app::tool_motion::scissors(
                                window,
                                point(
                                    bounds.left()
                                        + px(28.)
                                        + (bounds.size.width - px(56.)).max(px(0.)) * 0.60 * p,
                                    bounds.top() + px(11.),
                                ),
                                p,
                                skin.as_ref(),
                            );
                        }
                    },
                )
                .absolute()
                .size_full(),
            );
        }
        card.into_any_element()
    }
    fn paper_slice(
        &self,
        image: &Arc<RenderImage>,
        aspect: f32,
        start: u32,
        end: u32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let span = (end - start) as f32;
        let mut content = div()
            .absolute()
            .left(px(0.))
            .w_full()
            .top(relative(-(start as f32) / span))
            .h(relative(UNITS / span))
            .child(
                img(image.clone())
                    .absolute()
                    .size_full()
                    .object_fit(gpui::ObjectFit::Fill),
            )
            .child(self.pdf_annotation_layer(cx));
        for (area, key, color) in self.page_frames() {
            if area.bottom <= start || area.top >= end {
                continue;
            }
            let all = self
                .session
                .as_ref()
                .is_some_and(|session| session.stroke_mode() == heron_app::StrokeMode::All);
            let targets = self
                .page_wire_links()
                .filter(|(_, _, l, _)| l.region_id.as_deref() == Some(key))
                .filter(|(_, _, l, _)| self.ordinary_page_wire(&l.id))
                .filter_map(|((region, index), _, l, _)| {
                    let hit = heron_app::session::associations::Hit::at(
                        self.session.as_ref()?,
                        region,
                        index,
                    );
                    if self
                        .reading_pair
                        .as_ref()
                        .is_some_and(|p| p.path != l.code.path)
                    {
                        // Off-file links only name their destination; the empty
                        // hash keeps this Target from claiming a code match.
                        return all.then(|| {
                            (
                                Target {
                                    path: l.code.path.clone(),
                                    hash: String::new(),
                                    first: l.code.start.saturating_sub(1) as usize,
                                    last: l.code.end.saturating_sub(1) as usize,
                                },
                                hit,
                            )
                        });
                    }
                    let (first, last) = self.verified_source_lines(l)?;
                    Some((
                        Target {
                            path: l.code.path.clone(),
                            hash: self.editor.as_ref()?.file_hash().to_owned(),
                            first: first.saturating_sub(1) as usize,
                            last: last.saturating_sub(1) as usize,
                        },
                        hit,
                    ))
                })
                .collect();
            let key = key.to_owned();
            content = content.child(
                div()
                    .absolute()
                    .left(relative(area.left as f32 / UNITS))
                    .top(relative(area.top as f32 / UNITS))
                    .w(relative((area.right - area.left) as f32 / UNITS))
                    .h(relative((area.bottom - area.top) as f32 / UNITS))
                    .border_1()
                    .border_color(rgb(color))
                    .bg(rgba((color << 8) | 0x12))
                    .child(self.tex_page_ports(targets, color, cx))
                    .when(!self.tex.cutting, |b| {
                        b.cursor_pointer().on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |a, _, _, cx| a.select_region(&key, cx)),
                        )
                    }),
            )
        }
        let mut slice = div()
            .relative()
            .flex_none()
            .w_full()
            .aspect_ratio(aspect * UNITS / span)
            .overflow_hidden()
            .bg(rgb(PANEL))
            .child(content);
        if self.tex.cutting {
            let measure = Rc::new(Cell::new(None::<Bounds<Pixels>>));
            let click = measure.clone();
            let press = measure.clone();
            slice = slice
                .cursor(gpui::CursorStyle::Crosshair)
                .child(
                    gpui::canvas(
                        move |bounds, _, _| measure.set(Some(bounds)),
                        |_, _, _, _| (),
                    )
                    .absolute()
                    .size_full(),
                )
                .on_mouse_move(cx.listener(move |a, e: &gpui::MouseMoveEvent, _, cx| {
                    if let Some(b) = click.get() {
                        let y =
                            a.cut_position(start, end, (e.position.y - b.top()) / b.size.height);
                        if a.tex.guide != Some(y) {
                            a.tex.guide = Some(y);
                            cx.notify()
                        }
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |a, e: &gpui::MouseDownEvent, w, cx| {
                        if let Some(b) = press.get() {
                            let y = a.cut_position(
                                start,
                                end,
                                (e.position.y - b.top()) / b.size.height,
                            );
                            if let Some(anchor) = a.page_anchor(y) {
                                a.begin_insert(anchor, None, w, cx)
                            }
                        }
                    }),
                );
            if let Some(y) = self.tex.guide.filter(|y| *y >= start && *y <= end) {
                // A quiet preview rule only: the cutting animation stays at the
                // real cut, so hovering never shows a second pair of scissors.
                let ink = rgba((ACCENT << 8) | 0x59);
                slice = slice.child(
                    div()
                        .absolute()
                        .left(px(0.))
                        .top(relative((y - start) as f32 / span))
                        .w_full()
                        .h(px(1.))
                        .bg(ink)
                        .child(
                            div()
                                .absolute()
                                .left(px(0.))
                                .top(px(-2.))
                                .w(px(1.))
                                .h(px(5.))
                                .bg(ink),
                        )
                        .child(
                            div()
                                .absolute()
                                .right(px(0.))
                                .top(px(-2.))
                                .w(px(1.))
                                .h(px(5.))
                                .bg(ink),
                        ),
                )
            }
        }
        slice.into_any_element()
    }
    pub(in crate::app) fn tex_paper(
        &self,
        pdf: &PdfViewerState,
        image: &Arc<RenderImage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.tex.hidden && !self.tex.cutting {
            return None;
        }
        let draft = self
            .tex
            .insert
            .as_ref()
            .filter(|d| self.on_current_page(&d.anchor));
        let mut items = self
            .records()
            .filter(|h| {
                matches!(&h.record, Record::Formula { .. })
                    && self.sticky_matches(&h.anchor)
                    && draft.and_then(|d| d.id.as_ref()) != Some(&h.id)
            })
            .map(|h| (h, false))
            .collect::<Vec<_>>();
        if let Some(d) = draft {
            items.push((
                Hit {
                    id: d.id.clone().unwrap_or_default(),
                    anchor: d.anchor.clone(),
                    record: Record::Formula {
                        text: d.field.text(cx),
                        mode: d.mode,
                        targets: d.targets.clone(),
                    },
                },
                true,
            ))
        }
        if !self.tex.cutting && !items.iter().any(|(h, _)| self.on_current_page(&h.anchor)) {
            return None;
        }
        items.sort_by(|(a, _), (b, _)| {
            let key = |h: &Hit| match &h.anchor {
                StickyAnchor::Paper { page, y_ppm, .. } => (*page, *y_ppm),
                _ => unreachable!(),
            };
            key(a).cmp(&key(b)).then(a.id.cmp(&b.id))
        });
        let mut cache = self.tex.paper_math.borrow_mut();
        let inputs = items
            .iter()
            .map(|(hit, _)| match &hit.record {
                Record::Formula { text, .. } => text.as_str(),
                _ => unreachable!(),
            })
            .collect::<Vec<_>>();
        let formulas = cache.parse(&inputs);
        let info = pdf.document.pages()[pdf.current_page];
        let aspect = info.width / info.height;
        let factor = self.pdf_zoom.factor();
        let mut stack = div()
            .relative()
            .debug_selector(|| "tex-page-stack".into())
            .w(relative(factor))
            .max_w(px(zoom::FIT_LIMIT * factor))
            .mx_auto()
            .flex()
            .flex_col()
            .bg(rgb(PANEL))
            .child(self.pdf_width_probe(cx));
        // Measure the viewport, not the zoomed paper. Changing zoom must not
        // feed the scaled width back into the next layout pass.
        let scroll = self.tex.scroll.clone();
        let entity = cx.entity();
        let probe = gpui::canvas(
            move |b, w, _| {
                let pane = b.size.width;
                let old = scroll.bounds().size.width;
                if old > px(0.) && pane > px(0.) && old != pane {
                    scroll.set_offset(zoom::reflow_offset(old, pane, scroll.offset(), factor));
                }
                if (pane - old).abs() > px(0.5) {
                    let entity = entity.clone();
                    w.on_next_frame(move |_, cx| {
                        entity.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            |_, _, _, _| (),
        )
        .absolute()
        .size_full();
        let mut start = 0;
        // On the first frame the insert scroller has not been laid out.
        // Reuse the original paper viewport until its replacement is measured.
        let pane = self.reading_pair.as_ref().map_or_else(
            || {
                let measured = self.tex.scroll.bounds().size.width;
                if measured > px(0.) {
                    measured
                } else {
                    pdf.scroll.bounds().size.width
                }
            },
            |p| p.paper_pane_width(),
        );
        let page_width = f32::from(zoom::width(pane, factor)).max(1.);
        let clipped = (px(page_width + 2. * zoom::INSET) - pane).max(px(0.));
        let left = (-self.tex.scroll.offset().x).clamp(px(0.), clipped);
        let visible = super::formula::VisiblePaper {
            left,
            right: clipped - left,
        };
        for ((hit, editing), formula) in items.into_iter().zip(formulas) {
            if !self.on_current_page(&hit.anchor) {
                continue;
            }
            let y = position(&hit.anchor);
            if y > start {
                stack = stack.child(self.paper_slice(image, aspect, start, y, cx))
            }
            let (em, right) = pdf
                .texts
                .get(&pdf.current_page)
                .and_then(|text| text.body_metrics_at(y as f32 / UNITS))
                .unwrap_or((10. / info.height, 0.825));
            let style = super::formula::PaperType {
                visible,
                font: tokens::paper_font(em, page_width / aspect),
                measure: page_width * (2. * right - 1.),
                // Card padding and a small rounding allowance at fractional DPI.
                available: px((page_width - 32.).max(100.)),
            };
            stack = stack.child(self.insert_card(hit, editing, formula, style, window, cx));
            start = y;
        }
        if start < 1_000_000 {
            stack = stack.child(self.paper_slice(image, aspect, start, 1_000_000, cx))
        }
        Some(
            div()
                .relative()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .child(probe)
                .child(
                    div()
                        .id("tex-paper")
                        .debug_selector(|| "tex-paper".into())
                        .track_scroll(&self.tex.scroll)
                        .size_full()
                        .bg(rgb(tokens::PAPER_DESK))
                        .overflow_scroll()
                        .p(px(zoom::INSET))
                        .on_scroll(cx.listener(|app, event: &gpui::ScrollEvent, window, cx| {
                            if event.modifiers.control {
                                app.on_pdf_scroll(event, window, cx);
                            } else if event.delta.pixel_delta(window.line_height()).x != px(0.) {
                                cx.notify();
                            }
                        }))
                        .child(stack),
                )
                .into_any_element(),
        )
    }
}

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
