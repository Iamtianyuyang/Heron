use super::*;

#[derive(PartialEq, Eq)]
pub(in crate::app) struct CloseDraft {
    generation: u64,
    active_path: String,
    active_revision: u64,
    pub(super) path: String,
    revision: u64,
    count: usize,
}

impl HeronApp {
    fn blocked_by_standalone_draft(&self, cx: &Context<Self>) -> bool {
        self.standalone_source()
            && self.has_parked_source_drafts()
            && !self.editor.as_ref().is_some_and(EditorDocument::dirty)
            && self.editor_error.is_none()
            && self.editor_marked_range.is_none()
            && !self
                .component
                .as_ref()
                .is_some_and(|component| component.state.read(cx).is_composing())
            && !self.window_close_confirming
            && !self.window_close_waiting
            && self.window_close_error.is_none()
    }

    pub(in crate::app) fn guard_window_buffers(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.guard_project_buffers(cx) {
            return false;
        }
        if !self.blocked_by_standalone_draft(cx) {
            return true;
        }
        let (Some(session), Some(document), Some(editor), Some(draft)) = (
            &self.session,
            &self.document,
            &self.editor,
            self.source_drafts.0.front(),
        ) else {
            return true;
        };
        let count = self.source_drafts.0.len();
        self.status = Status {
            tone: Tone::CloseDraft(Arc::new(CloseDraft {
                generation: session.generation(),
                active_path: document.path.clone(),
                active_revision: editor.revision(),
                path: draft.path.clone(),
                revision: draft.editor.revision(),
                count,
            })),
            message: format!("还有 {count} 份未保存草稿，点击「查看」逐个处理"),
        };
        true
    }

    pub(in crate::app) fn close_draft(&self, cx: &Context<Self>) -> Option<&Arc<CloseDraft>> {
        let Tone::CloseDraft(request) = &self.status.tone else {
            return None;
        };
        let draft = self.source_drafts.0.front()?;
        (self.blocked_by_standalone_draft(cx)
            && self.session.as_ref()?.generation() == request.generation
            && self.document.as_ref()?.path == request.active_path
            && self.editor.as_ref()?.revision() == request.active_revision
            && draft.path == request.path
            && draft.editor.revision() == request.revision
            && self.source_drafts.0.len() == request.count)
            .then_some(request)
    }

    pub(in crate::app) fn expire_close_draft(&mut self, cx: &Context<Self>) {
        if matches!(self.status.tone, Tone::CloseDraft(_)) && self.close_draft(cx).is_none() {
            self.status = Status {
                tone: Tone::Info,
                message: "就绪".into(),
            };
        }
    }

    pub(in crate::app) fn activate_close_draft(
        &mut self,
        request: &Arc<CloseDraft>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .close_draft(cx)
            .is_some_and(|pending| Arc::ptr_eq(pending, request))
        {
            self.activate_parked_draft(&request.path, window, cx);
        }
    }
}
