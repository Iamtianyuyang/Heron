use super::*;

const CONFLICT: &str = "磁盘文件已更改，已保留本地草稿。请复制需要的内容或重新载入。";

impl HeronApp {
    pub(in crate::app) fn read_source_backup(
        &mut self,
        path: &str,
        cx: &mut Context<Self>,
    ) -> Result<Option<SourceDraft>, ()> {
        let recovery = &mut self.source_recovery;
        let key = source_key(path).ok_or(())?;
        if !recovery.available(path)
            && (recovery.index_error.is_none() || recovery.checked_without_index.contains(&key))
        {
            return Ok(None);
        }
        let session = self.session.as_ref().ok_or(())?;
        match session.source_draft(path) {
            Ok(draft) => {
                if recovery.index_error.is_some() {
                    recovery.checked_without_index.insert(key.clone());
                }
                if draft.is_some() {
                    recovery.stored.insert(key);
                    if !recovery.available(path) {
                        recovery.available.push_back(path.into());
                    }
                } else {
                    recovery.available.retain(|item| !same_source(item, path));
                }
                if recovery
                    .read_error
                    .as_ref()
                    .is_some_and(|(file, _)| same_source(file, path))
                {
                    recovery.read_error = None;
                }
                Ok(draft)
            }
            Err(error) => {
                recovery.read_error = Some((path.into(), error.to_string()));
                cx.notify();
                Err(())
            }
        }
    }

    pub(in crate::app) fn enter_source_editor(
        &mut self,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(path) = self.recovery_path().map(str::to_owned) else {
            return self.start_component(line, window, cx);
        };
        let draft = match self.read_source_backup(&path, cx) {
            Ok(draft) => draft,
            Err(()) => {
                self.editing = false;
                return true;
            }
        };
        let compatible = draft.as_ref().is_none_or(|draft| {
            !draft
                .text
                .contains(['\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'])
                && normalize_line_endings(&draft.text, self.editor_crlf) == draft.text
        });
        let component = compatible && self.start_component(line, window, cx);
        if let Some(draft) = draft {
            self.apply_source_backup(&path, draft, Some(window), cx);
        }
        component
    }

    pub(in crate::app::reading_pair::drafts) fn apply_source_backup(
        &mut self,
        path: &str,
        draft: SourceDraft,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        let Some(key) = source_key(path) else { return };
        self.source_recovery
            .available
            .retain(|item| !same_source(item, path));
        if editor.snapshot() == draft.text.as_str() {
            self.clear_backup(path.into(), cx);
            return;
        }
        let conflict = editor.file_hash() != draft.base_hash;
        if let (Some(component), Some(window)) = (&self.component, window) {
            component.state.update(cx, |state, cx| {
                let end = state.text().len();
                state.set_selections(vec![(0..end, false)], cx);
                state.replace(draft.text.replace("\r\n", "\n"), window, cx);
                state.set_selections(vec![(0..0, false)], cx);
            });
        } else if let Err(error) = editor.replace_utf16(0..editor.len_utf16(), &draft.text) {
            self.source_recovery.available.push_front(path.into());
            self.editor_error = Some(format!("无法恢复草稿：{error}"));
            self.editing = false;
            cx.notify();
            return;
        } else {
            let _ = editor.set_selection(TextRange::default());
            self.editor_anchor = None;
        }
        if conflict {
            editor.guard_recovered_source(draft.base_hash, draft.encoding);
            self.editor_error = Some(CONFLICT.into());
        }
        self.source_recovery.restored.insert(key);
        self.status = Status {
            tone: if conflict { Tone::Warn } else { Tone::Info },
            message: if conflict {
                CONFLICT.into()
            } else {
                format!("已恢复本地草稿 · {path}")
            },
        };
        cx.notify();
    }
}
