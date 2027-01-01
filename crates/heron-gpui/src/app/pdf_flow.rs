//! `app.rs` 拆出的PDF 打开与翻页。

use super::*;

impl HeronApp {
    pub(crate) fn begin_pdf_view(&mut self, path: &str, cx: &mut Context<Self>) {
        let reading = self.saved_reading_position(path);
        let pending_page = reading
            .and_then(|position| position.pdf_page)
            .and_then(|page| page.checked_sub(1))
            .and_then(|index| usize::try_from(index).ok());
        self.document = Some(DocumentState::pdf(path, pending_page));
        self.reveal_current_file(cx);
        self.refresh_markdown_model();
        self.refresh_highlight();
        self.save_current_reading_selection();
    }

    pub(crate) fn install_pdf(
        &mut self,
        path: &str,
        document: PdfDocument,
        pdf_digest: String,
        chapters: sidebar::paper::Chapters,
        cx: &mut Context<Self>,
    ) -> bool {
        let pending_page = self
            .document
            .as_ref()
            .and_then(|current| current.pending_pdf_page);
        let page_count = document.page_count();
        let paired_scroll = self.paired_pdf_scroll().cloned();
        if let Some(current) = &mut self.document {
            current.bytes = document.source_bytes().len() as u64;
            self.sidebar.paper = sidebar::paper::Index::from(chapters);
            current.pdf_digest = Some(pdf_digest);
            let mut pdf = PdfViewerState::new(document);
            if let Some(scroll) = paired_scroll {
                pdf.scroll = scroll;
            }
            pdf.current_page = pending_page.unwrap_or(0).min(page_count.saturating_sub(1));
            pdf.first_page = pdf.current_page;
            current.pdf = Some(pdf);
            current.error = None;
        }
        self.status = Status {
            tone: Tone::Success,
            message: format!("已打开 PDF · {page_count} 页 · {path}"),
        };
        let visible_page = self
            .document
            .as_ref()
            .and_then(|current| current.pdf.as_ref())
            .map(|pdf| pdf.current_page)
            .unwrap_or(0);
        self.ensure_pdf_page(visible_page, cx);
        pending_page.is_none()
    }

    pub(crate) fn open_pdf(&mut self, path: String, cx: &mut Context<Self>) {
        let generation = self.pdf_generation;
        let restoring = self.restoring_reading;
        let full_path = match resolve_project_path(self.session.as_ref(), &path) {
            Ok(resolved) => resolved,
            Err(error) => {
                if let Some(document) = &mut self.document {
                    document.error = Some(error.clone());
                }
                self.status = Status {
                    tone: Tone::Error,
                    message: error,
                };
                cx.notify();
                return;
            }
        };
        let checkpoint = self.checkpoint_for_reopen();
        let task = cx.background_executor().spawn(async move {
            let document = PdfDocument::open(full_path).map_err(|error| error.to_string())?;
            let digest = heron_store::sha256_hex(document.source_bytes());
            let chapters = sidebar::paper::Chapters::pdf(&document);
            let checkpoint =
                checkpoint.map(|context| context.and_then(|context| context.resume_checkpoint()));
            Ok::<_, String>((document, digest, chapters, checkpoint))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if generation != this.pdf_generation
                    || this
                        .document
                        .as_ref()
                        .map(|document| document.path.as_str())
                        != Some(path.as_str())
                {
                    return;
                }
                match result {
                    Ok((document, pdf_digest, chapters, checkpoint)) => {
                        let no_saved_page =
                            this.install_pdf(&path, document, pdf_digest, chapters, cx);
                        if let Some(result) = checkpoint {
                            this.prepare_reopened_checkpoint(result);
                        }
                        let picked = this.pending_pdf_choice.take() == Some(generation);
                        if picked {
                            this.remember_pdf_choice(cx);
                        }
                        if !this.finish_association_pdf(cx) {
                            let remembered = this
                                .session
                                .as_ref()
                                .is_some_and(|session| session.has_reading_choice(&path));
                            if !picked && (restoring || remembered) {
                                // Opening a PDF records a page even before any
                                // choice is made. Only an explicit selection may
                                // restore an unlinked pair ahead of a real wire.
                                if remembered
                                    || this.pending_reading_selection.is_some()
                                    || this.selected_link.is_some()
                                {
                                    this.restore_pdf_choice(cx);
                                }
                                if restoring
                                    && !remembered
                                    && this.reading_pair.is_none()
                                    && !this.has_parked_source_drafts()
                                {
                                    this.restoring_reading = true;
                                    this.open_initial_pair(cx);
                                    this.restoring_reading = false;
                                }
                                if restoring
                                    && this.has_relation_tab()
                                    && this.selected_link.is_some()
                                {
                                    this.set_sidebar_mode(SidebarMode::Relations, cx);
                                }
                            }
                            let navigate = no_saved_page && this.reading_pair.is_none();
                            this.sync_pdf_selection_inner(cx, navigate);
                        }
                        this.save_current_reading_position(true, cx);
                    }
                    Err(error) => {
                        this.cancel_association_pdf();
                        if let Some(document) = &mut this.document {
                            document.error = Some(error.clone());
                        }
                        this.status = Status {
                            tone: Tone::Error,
                            message: error,
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn previous_pdf_page(&mut self, cx: &mut Context<Self>) {
        let page = self.document.as_ref().and_then(|document| {
            document
                .pdf
                .as_ref()
                .and_then(|pdf| pdf.current_page.checked_sub(1))
        });
        if let Some(page) = page {
            self.go_to_pdf_page(page, cx);
        }
    }

    pub(crate) fn next_pdf_page(&mut self, cx: &mut Context<Self>) {
        let page = self.document.as_ref().and_then(|document| {
            document.pdf.as_ref().and_then(|pdf| {
                (pdf.current_page + 1 < pdf.document.page_count()).then_some(pdf.current_page + 1)
            })
        });
        if let Some(page) = page {
            self.go_to_pdf_page(page, cx);
        }
    }

    pub(crate) fn guard_paper_navigation(&mut self, cx: &mut Context<Self>) -> bool {
        if self.tex.expanded() {
            self.status = Status {
                tone: Tone::Info,
                message: "请先关闭手稿、完成推导或退出剪开".into(),
            };
            cx.notify();
            return true;
        }
        if self.guard_component_composition(cx) {
            return true;
        }
        let message = if self.editor_marked_range.is_some() {
            "请先完成输入法选字，再跳转"
        } else if self.guard_paper_box(cx) {
            return true;
        } else if self.editing_paper_note() {
            "请先保存批注，或点取消后再跳转"
        } else {
            return false;
        };
        self.status = Status {
            tone: Tone::Warn,
            message: message.into(),
        };
        cx.notify();
        true
    }

    pub(crate) fn go_to_pdf_page(&mut self, page: usize, cx: &mut Context<Self>) -> bool {
        if self.guard_paper_navigation(cx) {
            return false;
        }
        let paired_scroll = self.paired_pdf_scroll().cloned();
        let Some(document) = &mut self.document else {
            return false;
        };
        let Some(pdf) = &mut document.pdf else {
            return false;
        };
        if page >= pdf.document.page_count() {
            return false;
        }
        let scroll = paired_scroll.as_ref().unwrap_or(&pdf.scroll);
        scroll.set_offset(point(px(0.), px(0.)));
        pdf.first_page = page;
        pdf.scroll_direction = 0;
        pdf.set_pdf_neighbors(&[]);
        if pdf.current_page == page {
            self.save_scroll_position(cx);
            cx.notify();
            return true;
        }
        pdf.current_page = page;
        pdf.error = None;
        self.clear_paper_box();
        self.ensure_pdf_page(page, cx);
        self.sync_pdf_selection_inner(cx, false);
        self.track_source_on_page_jump(page);
        self.save_current_reading_position(false, cx);
        cx.notify();
        true
    }

    pub(crate) fn sync_pdf_selection(&mut self, cx: &mut Context<Self>) {
        if self.restoring_reading {
            self.sync_pdf_selection_inner(cx, false);
            return;
        }
        let Some(doc) = &mut self.document else {
            return;
        };
        let Some(pdf) = &doc.pdf else {
            if doc.pending_pdf_page.is_some()
                && self.session.as_ref().is_some_and(|session| {
                    session.registry().file.regions.iter().any(|region| {
                        Some(&region.id) == self.selected_region.as_ref()
                            && region.theory.area.is_some()
                            && normalize_path(&region.theory.path) == normalize_path(&doc.path)
                    })
                })
            {
                doc.pending_pdf_page = None;
            }
            return;
        };
        let previous = pdf.current_page;
        self.sync_pdf_selection_inner(cx, true);
        if self
            .document
            .as_ref()
            .and_then(|doc| doc.pdf.as_ref())
            .is_some_and(|pdf| pdf.current_page != previous)
        {
            self.save_scroll_position(cx);
        }
    }

    pub(crate) fn sync_pdf_selection_inner(
        &mut self,
        cx: &mut Context<Self>,
        navigate_to_area: bool,
    ) {
        if self
            .document
            .as_ref()
            .and_then(|document| document.pdf.as_ref())
            .is_none()
        {
            return;
        }
        self.pdf_highlight_request = self.pdf_highlight_request.wrapping_add(1);
        let request = self.pdf_highlight_request;
        let generation = self.pdf_generation;
        let path = self.document.as_ref().unwrap().path.clone();
        let selection = (|| {
            if self
                .selected_link
                .as_deref()
                .is_some_and(|id| self.snapshot_ui.checkpoint_paper_stale(id))
            {
                return None;
            }
            let session = self.session.as_ref()?;
            let document = self.document.as_ref()?;
            let pdf = document.pdf.as_ref()?;
            let region_id = self.selected_region.as_deref()?;
            let region = session
                .registry()
                .file
                .regions
                .iter()
                .find(|region| region.id == region_id)?;
            if normalize_path(&region.theory.path) != normalize_path(&document.path) {
                return None;
            }
            if let Some(area) = &region.theory.area {
                if area.page == 0
                    || (self.reading_pair.is_some()
                        && document
                            .pdf_digest
                            .as_ref()
                            .is_none_or(|digest| !area.digest.eq_ignore_ascii_case(digest)))
                {
                    return None;
                }
                return Some(PdfSelection::Area {
                    page: area.page as usize - 1,
                    rect: NormalizedRect {
                        x: area.left as f32 / 1_000_000.,
                        y: area.top as f32 / 1_000_000.,
                        width: area.right.saturating_sub(area.left) as f32 / 1_000_000.,
                        height: area.bottom.saturating_sub(area.top) as f32 / 1_000_000.,
                    },
                });
            }
            let quote = region.theory.start.text.trim();
            (!quote.is_empty()).then(|| PdfSelection::Quote {
                page: pdf.current_page,
                region_id: region.id.clone(),
                quote: quote.to_string(),
                occurrence: region.theory.start.ordinal.saturating_sub(1) as usize,
            })
        })();

        if let Some(pdf) = self
            .document
            .as_mut()
            .and_then(|document| document.pdf.as_mut())
        {
            pdf.linked_page = match &selection {
                Some(PdfSelection::Area { page, .. }) if *page < pdf.document.page_count() => {
                    Some(*page)
                }
                _ => None,
            };
        }
        match selection {
            Some(PdfSelection::Area { page, rect }) => {
                let paired_scroll = self.paired_pdf_scroll().cloned();
                let Some(pdf) = self
                    .document
                    .as_mut()
                    .and_then(|document| document.pdf.as_mut())
                else {
                    return;
                };
                if page >= pdf.document.page_count() {
                    pdf.highlights.clear();
                    pdf.highlight_loading = false;
                    pdf.highlight_error = Some(format!("选区页码 {} 超出 PDF 页数", page + 1));
                    return;
                }
                let visible_page = if navigate_to_area {
                    if page != pdf.current_page {
                        pdf.first_page = page;
                        pdf.scroll_direction = 0;
                        paired_scroll
                            .as_ref()
                            .unwrap_or(&pdf.scroll)
                            .set_offset(point(px(0.), px(0.)));
                        pdf.set_pdf_neighbors(&[]);
                        pdf.error = None;
                    }
                    pdf.current_page = page;
                    page
                } else {
                    pdf.current_page
                };
                pdf.highlight_loading = false;
                pdf.highlight_error = None;
                pdf.highlights = if visible_page == page {
                    vec![rect]
                } else {
                    Vec::new()
                };
                self.ensure_pdf_page(visible_page, cx);
            }
            Some(PdfSelection::Quote {
                page,
                region_id,
                quote,
                occurrence,
            }) => {
                let Some(pdf) = self
                    .document
                    .as_mut()
                    .and_then(|document| document.pdf.as_mut())
                else {
                    return;
                };
                pdf.highlights.clear();
                pdf.highlight_loading = true;
                pdf.highlight_error = None;
                let read_text = pdf.request_page_text(page);
                let task = cx.background_executor().spawn(async move {
                    let text = read_text()?;
                    let located = text.locate_occurrence(&quote, occurrence);
                    Ok::<_, String>((text, located))
                });
                cx.spawn(async move |this, cx| {
                    let result = task.await;
                    let _ = this.update(cx, |this, cx| {
                        let current = generation == this.pdf_generation
                            && request == this.pdf_highlight_request
                            && this.selected_region.as_deref() == Some(region_id.as_str())
                            && this.document.as_ref().is_some_and(|document| {
                                document.path == path
                                    && document
                                        .pdf
                                        .as_ref()
                                        .is_some_and(|pdf| pdf.current_page == page)
                            });
                        if !current {
                            return;
                        }
                        let Some(pdf) = this
                            .document
                            .as_mut()
                            .and_then(|document| document.pdf.as_mut())
                        else {
                            return;
                        };
                        pdf.highlight_loading = false;
                        match result {
                            Ok((text, located)) => {
                                pdf.insert_text(page, text);
                                if let Some(located) = located {
                                    pdf.highlights = located.rects;
                                    pdf.highlight_error = None;
                                } else {
                                    pdf.highlights.clear();
                                    pdf.highlight_error =
                                        Some("未在当前页定位到选区原文".to_string());
                                }
                            }
                            Err(error) => {
                                pdf.highlights.clear();
                                pdf.highlight_error = Some(format!("PDF 文本解析失败：{error}"));
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            None => {
                if let Some(pdf) = self
                    .document
                    .as_mut()
                    .and_then(|document| document.pdf.as_mut())
                {
                    pdf.highlights.clear();
                    pdf.highlight_loading = false;
                    pdf.highlight_error = None;
                }
            }
        }
    }
}
