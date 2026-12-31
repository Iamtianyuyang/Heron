use super::*;

pub(in crate::app::reading_pair::anchors) struct Reveal {
    generation: u64,
    page: usize,
    link: String,
}

/// Retain an explicit navigation only while the reader is still at that
/// position. Resizing a pane can crop a passage that fitted on the last frame.
pub(in crate::app::reading_pair::anchors) struct RevealedFrame {
    request: Reveal,
    viewport: gpui::Size<Pixels>,
    offset: Point<Pixels>,
    zoom: crate::app::pdf::zoom::Zoom,
    scrolled: bool,
}

impl Reveal {
    fn current(&self, app: &HeronApp) -> bool {
        self.generation == app.pdf_generation
            && app.selected_link.as_ref() == Some(&self.link)
            && app
                .document
                .as_ref()
                .and_then(|doc| doc.pdf.as_ref())
                .is_some_and(|pdf| pdf.current_page == self.page)
    }
}

pub(super) fn reveal_offset(
    view: Bounds<Pixels>,
    frame: Bounds<Pixels>,
    offset: Point<Pixels>,
    maximum: Point<Pixels>,
) -> Point<Pixels> {
    let mut target = offset;
    if frame.left() < view.left() || frame.right() > view.right() {
        target.x = (offset.x + view.center().x - frame.center().x).clamp(-maximum.x, px(0.));
    }
    if frame.top() < view.top() || frame.bottom() > view.bottom() {
        target.y = (offset.y + view.center().y - frame.center().y).clamp(-maximum.y, px(0.));
    }
    target
}

impl HeronApp {
    pub(in crate::app) fn paired_pdf_scroll(&self) -> Option<&ScrollHandle> {
        Some(&self.reading_pair.as_ref()?.anchors.scroll)
    }

    pub(in crate::app) fn picking_parameter(&self) -> bool {
        self.reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.draft)
            .is_some_and(|draft| draft.parameter && !draft.dragging)
    }

    pub(in crate::app::reading_pair::anchors) fn begin_parameter(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if !self.paper_draft_ready() || self.guard_paper_queue(cx) {
            return;
        }
        if self.editor_error.is_some() || self.editor.as_ref().is_none_or(EditorDocument::dirty) {
            self.status = Status {
                tone: Tone::Warn,
                message: "请先保存源码，再绑定参数".into(),
            };
        } else if let Some(draft) = self
            .reading_pair
            .as_mut()
            .and_then(|pair| pair.anchors.draft.as_mut())
        {
            draft.parameter = true;
            self.status = Status {
                tone: Tone::Info,
                message: "点一下变量名完成配对 · Esc 取消".into(),
            };
        }
        cx.notify();
    }

    fn identifier_under(&self, pointer: Point<Pixels>) -> Option<TextRange> {
        if self.editor_error.is_some() {
            return None;
        }
        let editor = self.editor.as_ref()?;
        let viewport = self.editor_scroll.bounds();
        let offset =
            pointer.y - viewport.top() + self.editor_scroll_offset - px(EDITOR_TOP_PADDING);
        if !viewport.contains(&pointer) || offset < px(0.) || editor.dirty() {
            return None;
        }
        let index = (offset / px(self.editor_wrap.row_height())).floor() as usize;
        let (_, layout) = self
            .editor_visible_layouts
            .iter()
            .find(|(row, _)| *row == index)?;
        let row = self.editor_wrap.row(index);
        let horizontal = pointer.x - viewport.left() - px(EDITOR_GUTTER_WIDTH) - row.indent;
        if horizontal < px(0.) {
            return None;
        }
        let byte = layout.index_for_x(horizontal)?;
        let position = Position {
            line: row.start.line,
            column: row.start.column + byte_index_to_column(&layout.text, byte),
        };
        editor.identifier_at(position)
    }

    pub(in crate::app) fn pick_parameter(
        &mut self,
        pointer: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(range) = self.identifier_under(pointer) else {
            self.status = Status {
                tone: Tone::Warn,
                message: "请点在变量名上 · Esc 取消".into(),
            };
            cx.notify();
            return;
        };
        self.connect_parameter(range, cx);
    }

    pub(super) fn follow_badge(&mut self, id: &str, to_code: bool, cx: &mut Context<Self>) {
        if self.paper_box_active() || self.editing_paper_note() || self.research_copy_open() {
            return;
        }
        if to_code {
            let remote = (|| {
                let session = self.session.as_ref()?;
                let pair = self.reading_pair.as_ref()?;
                let index = &pair.anchors.parameters;
                let i = *index.by_id.get(id)?;
                let link = session.registry().file.links.get(i)?;
                let (region, target) = index.remote(link.region_id.as_deref()?)?;
                if i != target || link.id != id || self.paper_label(link).is_none() {
                    return None;
                }
                heron_app::session::associations::Hit::at(session, region, i)
            })();
            if let Some(hit) = remote {
                self.navigate_association(hit, None, cx);
                return;
            }
        }
        self.follow_parameter(id, to_code, cx);
    }

    pub(in crate::app::reading_pair) fn follow_parameter(
        &mut self,
        id: &str,
        to_code: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        self.follow_parameter_in_epoch(id, to_code, None, cx)
    }

    pub(in crate::app::reading_pair::anchors) fn follow_parameter_in_epoch(
        &mut self,
        id: &str,
        to_code: bool,
        receipt_epoch: Option<u64>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.prepare_paper_anchors();
        let Some(label) = self.reading_label(id) else {
            if !self.stale_parameter(id) {
                return false;
            }
            self.status = Status {
                tone: Tone::Warn,
                message: "参数位置待核对，请检查源码".into(),
            };
            cx.notify();
            return true;
        };
        if self.editing_paper_note()
            || self.paper_box_active()
            || self.editor_marked_range.is_some()
        {
            return true;
        }
        if self.selected_link.as_deref() != Some(id) || !to_code {
            self.select_link(id, cx);
            if self.selected_link.as_deref() != Some(id) {
                return true;
            }
            self.prepare_paper_anchors();
        }
        let inline = self.parameter_mark(id);
        let Some(link) = self
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.parameters.by_id.get(id))
            .and_then(|&index| self.session.as_ref()?.registry().file.links.get(index))
            .filter(|link| link.id == id)
        else {
            return true;
        };
        let (first, last) = (link.code.start, link.code.end);
        let range = inline.map(|mark| mark.range).unwrap_or_else(|| {
            TextRange::cursor(Position {
                line: first.saturating_sub(1) as usize,
                column: 0,
            })
        });
        self.end_editor_typing_group();
        let Some(editor) = &mut self.editor else {
            return true;
        };
        if editor.set_selection(range).is_err() {
            return true;
        }
        self.editor_anchor = inline.map(|_| range.start);
        if let Some(pair) = &mut self.reading_pair {
            let anchors = &mut pair.anchors;
            anchors.alignment.set(alignment::Alignment::Inactive);
            anchors.reveal.set(None);
            anchors.revealed.set(None);
            if receipt_epoch.is_none_or(|epoch| epoch == anchors.motion.epoch) {
                anchors.cue = (!cx.reduce_motion())
                    .then(|| (id.to_owned(), cx.background_executor().now(), to_code));
            }
        }
        if to_code {
            let row = self.editor_wrap.row_for(range.start);
            let top = px(EDITOR_TOP_PADDING + row as f32 * self.editor_wrap.row_height())
                + self.editor_scroll.offset().y;
            if top < px(0.)
                || top + px(self.editor_wrap.row_height()) > self.editor_scroll.bounds().size.height
            {
                self.ensure_editor_line_visible(range.start.line);
                self.request_source_alignment();
            }
        } else {
            self.request_paper_reveal();
            self.save_current_reading_position(false, cx);
        }
        self.status = Status {
            tone: Tone::Success,
            message: if inline.is_some() {
                format!(
                    "参数 {} · 第 {} 行，第 {} 列",
                    label.number,
                    first,
                    range.start.column + 1
                )
            } else if first == last {
                format!("对应 {} · 第 {} 行", label.number, first)
            } else {
                format!("对应 {} · 第 {}–{} 行", label.number, first, last)
            },
        };
        cx.notify();
        true
    }

    pub(in crate::app::reading_pair) fn request_paper_reveal(&self) {
        let Some(pair) = &self.reading_pair else {
            return;
        };
        let pdf = self.document.as_ref().and_then(|doc| doc.pdf.as_ref());
        let request = pdf
            .zip(self.selected_link.as_ref())
            .map(|(pdf, link)| Reveal {
                generation: self.pdf_generation,
                page: pdf.current_page,
                link: link.clone(),
            });
        pair.anchors.revealed.set(None);
        pair.anchors.reveal.set(request);
    }

    pub(in crate::app::reading_pair::anchors) fn discard_stale_reveal(&self) {
        let Some(pair) = &self.reading_pair else {
            return;
        };
        if let Some(request) = pair.anchors.reveal.take() {
            if request.current(self) {
                pair.anchors.reveal.set(Some(request));
            }
        }
    }

    pub(in crate::app::reading_pair::anchors) fn reveal_selected_frame(
        &self,
        layout: PageLayout,
        window: &mut Window,
    ) {
        let Some(pair) = &self.reading_pair else {
            return;
        };
        let anchors = &pair.anchors;
        let scroll = &anchors.scroll;
        let viewport = scroll.bounds().size;
        let request = if let Some(request) = anchors.reveal.take() {
            request
        } else if let Some(previous) = anchors.revealed.take() {
            if !previous.request.current(self)
                || previous.zoom != self.pdf_zoom
                || self.paper_box_active()
                || self.editor.as_ref().is_some_and(EditorDocument::dirty)
            {
                return;
            }
            if previous.viewport == viewport {
                // On resize the split has already scaled the offset. At a
                // fixed size an offset change belongs to the reader instead.
                if previous.offset == scroll.offset() {
                    if previous.scrolled {
                        self.track_source_on_page_jump(previous.request.page);
                    }
                    anchors.revealed.set(Some(RevealedFrame {
                        scrolled: false,
                        ..previous
                    }));
                }
                return;
            }
            previous.request
        } else {
            return;
        };
        if !request.current(self) {
            return;
        }
        let Some((area, _, _)) = self
            .page_links()
            .find(|(_, link, _)| link.id == request.link)
        else {
            return;
        };
        let frame = layout.area(area);
        let target = reveal_offset(scroll.bounds(), frame, scroll.offset(), scroll.max_offset());
        let scrolled = target != scroll.offset();
        anchors.revealed.set(Some(RevealedFrame {
            request,
            viewport,
            offset: target,
            zoom: self.pdf_zoom,
            scrolled,
        }));
        if scrolled {
            scroll.set_offset(target);
            window.request_animation_frame();
        }
    }
}
