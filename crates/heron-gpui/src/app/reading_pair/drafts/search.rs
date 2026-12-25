use super::*;

impl Request<'_> {
    pub(super) fn matches_editor(self, editor: &EditorDocument) -> bool {
        let Self::Search(hit) = self else { return true };
        let snapshot = editor.snapshot();
        let Some(line) = snapshot.get_line(hit.line.saturating_sub(1) as usize) else {
            return false;
        };
        let end = hit.column.saturating_add(hit.matched.chars().count());
        end <= line.len_chars() && line.slice(hit.column..end) == hit.matched.as_str()
    }
}

impl HeronApp {
    pub(in crate::app) fn source_search_buffers(
        &self,
        mode: SearchMode,
    ) -> impl Fn(&str) -> Option<String> + Send + 'static {
        let mut buffers = HashMap::new();
        let standalone = self.standalone_source();
        if mode == SearchMode::Content
            && (standalone || self.can_pair_source() || self.paired_pdf_open_failed())
            && self.editor_marked_range.is_none()
        {
            let active = self.recovery_path().zip(self.editor.as_ref());
            let parked = self
                .source_drafts
                .0
                .iter()
                .map(|draft| (draft.path.as_str(), &draft.editor));
            for (path, editor) in active.into_iter().chain(parked) {
                if editor.dirty() {
                    if let Some(key) = source_key(path) {
                        buffers.insert(key, editor.snapshot());
                    }
                }
            }
        }
        move |path| {
            if buffers.is_empty() {
                return None;
            }
            let snapshot = if cfg!(windows) {
                buffers.get(&path.to_lowercase())
            } else {
                buffers.get(path)
            };
            snapshot.map(ToString::to_string)
        }
    }

    pub(in crate::app) fn open_content_result(
        &mut self,
        hit: &SearchHit,
        mut window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let request = Request::Search(hit);
        if let Some(window) = window.as_deref_mut() {
            if self.switch_file_with_drafts(&hit.path, request, window, cx) {
                return;
            }
        }
        if self.can_access_source(&hit.path, request)
            && heron_app::has_cbm_source_extension(&hit.path)
        {
            if let Some(window) = window {
                if self.activate_source(&hit.path, request, window, cx) {
                    self.dismiss_pair_drawer(cx);
                }
            } else {
                self.switch_source(&hit.path, request, cx);
            }
            return;
        }
        if self.open_search_target(&hit.path, cx) {
            self.go_to_document_line(hit.line, cx);
        }
    }

    pub(super) fn finish_standalone_search(
        &mut self,
        request: Request<'_>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Request::Search(hit) = request else {
            return;
        };
        if self.source_recovery.available(&hit.path) {
            return;
        }
        if let Some(component) = &self.component {
            let state = component.state.clone();
            let hit = hit.clone();
            cx.defer_in(window, move |app, _, cx| {
                if app.component.as_ref().map(|active| &active.state) == Some(&state) {
                    app.reveal_standalone_match(&hit, cx);
                }
            });
        } else {
            self.reveal_standalone_match(hit, cx);
        }
    }

    fn reveal_standalone_match(&mut self, hit: &SearchHit, cx: &mut Context<Self>) {
        if let Some(editor) = self.editor.as_ref() {
            if Request::Search(hit).matches_editor(editor) {
                self.go_to_document_line(hit.line, cx);
            } else {
                self.stale_source_search(true, cx);
            }
        }
    }

    pub(super) fn conflicted_source_search(&mut self, parked: bool, cx: &mut Context<Self>) {
        self.status = Status {
            tone: Tone::Warn,
            message: if parked {
                "请从「草稿」切回该文件，重新载入后再重新搜索".into()
            } else {
                "请重新载入当前文件后再重新搜索".into()
            },
        };
        cx.notify();
    }

    pub(super) fn stale_source_search(&mut self, recovered: bool, cx: &mut Context<Self>) {
        self.status = Status {
            tone: Tone::Warn,
            message: if recovered {
                "已恢复本地草稿，请重新搜索".into()
            } else {
                "源码已更改，请重新搜索".into()
            },
        };
        cx.notify();
    }
}
