use super::*;

mod pdf;

impl HeronApp {
    pub(in crate::app) fn route_draft_paper(
        &mut self,
        path: &str,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        self.open_draft_paper(path, Request::Tree, None, None, cx)
    }

    pub(in crate::app) fn route_draft_region(
        &mut self,
        hit: &RegionSearchHit,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        self.open_draft_paper(&hit.path, Request::Tree, Some(&hit.region_id), window, cx)
    }

    fn draft_paper_origin(&self) -> bool {
        (self.standalone_source() && (self.should_park_source() || self.has_parked_source_drafts()))
            || (self.can_pair_source() && self.has_standalone_draft())
    }

    fn can_leave_for_paper(&mut self, cx: &mut Context<Self>) -> bool {
        if self.guard_paper_navigation(cx)
            || self.guard_dirty_inspector("切换原文")
            || self.guard_dirty_canvas_note("切换原文")
        {
            cx.notify();
            return false;
        }
        if self.should_park_source() && self.source_drafts.0.len() >= LIMIT {
            self.status = Status {
                tone: Tone::Warn,
                message: format!("已有 {LIMIT} 份其他草稿，请先保存当前文件或点「草稿」切回"),
            };
            cx.notify();
            return false;
        }
        true
    }

    fn commit_draft_paper(&mut self, path: &str) {
        self.end_editor_typing_group();
        if self.should_park_source() {
            self.park_source();
        }
        self.reset_document_view(path);
    }

    // None delegates to ordinary navigation. Only an immediate commit permits
    // callers to apply a search location to the new document synchronously.
    pub(super) fn open_draft_paper(
        &mut self,
        path: &str,
        request: Request<'_>,
        region: Option<&str>,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        self.pending_draft_pdf = None;
        if !self.draft_paper_origin() {
            return None;
        }
        let Some(key) = source_key(path) else {
            self.status = Status {
                tone: Tone::Warn,
                message: format!("无效的文件路径：{path}"),
            };
            cx.notify();
            return Some(false);
        };
        let pdf = key.to_ascii_lowercase().ends_with(".pdf");
        if !pdf && !is_markdown_path(&key) {
            return None;
        }
        if self.has_parked_source_draft(path)
            || self
                .reading_pair
                .as_ref()
                .is_some_and(|pair| same_source(&pair.path, path))
        {
            return None;
        }
        if !self.can_leave_for_paper(cx) {
            return Some(false);
        }
        let session = self.session.as_ref()?;
        let result = if pdf {
            self.stage_draft_pdf(path, region, window, cx)
                .map(|_| false)
        } else {
            editor::open_file(session, path).and_then(|(relative, editor)| {
                if !same_source(&relative, path) {
                    return Err(format!("文件路径已变化，未切换到 {path}"));
                }
                if !request.matches_editor(&editor) {
                    self.stale_source_search(false, cx);
                    return Ok(false);
                }
                let mut target = PreparedText::new(relative.clone(), editor);
                target.markdown = Some(
                    MarkdownModel::parse_for_path(target.lines.join("\n"), &relative)
                        .map_err(|error| error.to_string())?,
                );
                self.commit_draft_paper(&relative);
                self.load_document_content(&relative, Some(target), cx);
                self.status = Status {
                    tone: Tone::Info,
                    message: format!("已打开 {relative} · 可从「草稿」切回其他修改"),
                };
                if let Request::Search(hit) = request {
                    self.go_to_document_line(hit.line, cx);
                }
                Ok(true)
            })
        };
        cx.notify();
        Some(result.unwrap_or_else(|message| {
            self.status = Status {
                tone: Tone::Error,
                message,
            };
            false
        }))
    }
}
