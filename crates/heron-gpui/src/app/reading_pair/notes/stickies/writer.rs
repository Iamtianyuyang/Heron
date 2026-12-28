use super::*;

pub(super) enum Pending {
    Body { serial: u64, text: String },
    PositionOrDelete,
}

impl HeronApp {
    pub(in crate::app) fn sticky_pending(&self) -> bool {
        self.tex.saving || self.stickies.pending.is_some()
    }

    pub(in crate::app) fn guard_sticky_write(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.sticky_pending() {
            return false;
        }
        self.status = Status {
            tone: Tone::Info,
            message: "正在保存便签，请稍候".into(),
        };
        cx.notify();
        true
    }

    pub(in crate::app) fn sticky_error(
        &mut self,
        message: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        let message = message.into();
        if let Some(edit) = self
            .canvas
            .note_edit
            .as_mut()
            .filter(|edit| matches!(edit.target, CanvasNoteTarget::Sticky { .. }))
        {
            edit.error = Some(message.clone());
        }
        self.status = Status {
            tone: Tone::Error,
            message,
        };
        cx.notify();
    }

    pub(in crate::app) fn save_sticky(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.canvas.note_marked_range.is_some()
            || self.guard_paper_queue(cx)
            || self.guard_file_composition(cx)
        {
            return;
        }
        let Some(draft) = self.stickies.edit.as_ref() else {
            return;
        };
        let Some(edit) = self.canvas.note_edit.as_ref() else {
            return;
        };
        let CanvasNoteTarget::Sticky { id, serial } = &edit.target else {
            return;
        };
        if edit.text.trim().is_empty() {
            return self.sticky_error("请输入便签正文，删除请用检视器", cx);
        }
        if !self.sticky_matches(&draft.anchor) || !draft.version.current(self) {
            return self.sticky_error("原位置已变化，草稿已保留，请核对", cx);
        }
        let body = edit.text.clone();
        let change = if let Some(id) = id {
            if !edit.is_dirty() {
                self.finish_canvas_note_edit(Some(window), cx);
                return;
            }
            StickyChange::Edit {
                id: id.clone(),
                body: body.clone(),
            }
        } else {
            StickyChange::Create {
                body: body.clone(),
                anchor: draft.anchor.clone(),
            }
        };
        let pending = Pending::Body {
            serial: *serial,
            text: body,
        };
        self.queue_sticky(draft.version.clone(), change, pending, window, cx);
    }

    pub(super) fn change_sticky(
        &mut self,
        version: Rc<Version>,
        change: StickyChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.sticky_blocked(cx) {
            self.queue_sticky(version, change, Pending::PositionOrDelete, window, cx);
        }
    }

    fn queue_sticky(
        &mut self,
        version: Rc<Version>,
        change: StickyChange,
        pending: Pending,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !version.current(self) {
            return self.sticky_error("便签版本已变化，请重新选择", cx);
        }
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let moved_target = match &change {
            StickyChange::Move { id, anchor } => Some((id.clone(), anchor.clone())),
            _ => None,
        };
        let write = match session.prepare_sticky_change(&version.stamp, change) {
            Ok(write) => write,
            Err(error) => return self.sticky_error(error.to_string(), cx),
        };
        self.stickies.armed = None;
        if let Some((id, anchor)) = moved_target {
            self.stickies.optimistic = Some((id, anchor));
        }
        let pending = Rc::new(pending);
        self.stickies.pending = Some(pending.clone());
        self.status = Status {
            tone: Tone::Info,
            message: "正在保存便签".into(),
        };
        cx.notify();
        let task = cx.background_executor().spawn(async move { write.run() });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |app, window, cx| {
                if !app
                    .stickies
                    .pending
                    .as_ref()
                    .is_some_and(|active| Rc::ptr_eq(active, &pending))
                {
                    return;
                }
                app.stickies.pending = None;
                app.stickies.optimistic = None;
                let Some(session) = app.session.as_mut() else {
                    return;
                };
                match result.and_then(|receipt| session.finish_sticky_write(receipt)) {
                    Ok(id) => app.finish_sticky(id, &pending, window, cx),
                    Err(error) => app.sticky_error(error.to_string(), cx),
                }
            });
        })
        .detach();
    }

    fn finish_sticky(
        &mut self,
        id: String,
        pending: &Pending,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.refresh_sticky_history(&id);
        self.status = Status {
            tone: Tone::Success,
            message: "便签变更已保存".into(),
        };
        cx.notify();
        let Pending::Body { serial, text } = pending else {
            return;
        };
        let version = self
            .stickies
            .edit
            .as_ref()
            .filter(|draft| draft.version.same_view(self))
            .and_then(|_| Version::read(self));
        let Some(edit) = self.canvas.note_edit.as_mut() else {
            return;
        };
        if !matches!(&edit.target, CanvasNoteTarget::Sticky { serial: active, .. } if active == serial)
        {
            return;
        }
        if edit.text == *text && self.canvas.note_marked_range.is_none() {
            let focused = self.canvas_focus.is_focused(window);
            self.finish_canvas_note_edit(focused.then_some(window), cx);
            return;
        }
        edit.target = CanvasNoteTarget::Sticky {
            id: Some(id),
            serial: *serial,
        };
        edit.original = text.clone();
        if let (Some(draft), Some(version)) = (&mut self.stickies.edit, version) {
            draft.version = version;
        }
        self.status = Status {
            tone: Tone::Info,
            message: "已保存上一版，当前修改待保存".into(),
        };
    }
}
