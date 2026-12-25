use super::*;
use heron_editor::TextEncoding;
use ropey::Rope;

const INTERVAL: Duration = Duration::from_millis(250);

#[derive(Default)]
pub(super) struct Writes {
    timer: Option<gpui::Task<()>>,
    waiting: VecDeque<Change>,
    active: Option<String>,
}

struct Change {
    path: String,
    key: String,
    snapshot: Option<Snapshot>,
    ready: bool,
    error: Option<String>,
}

struct Snapshot {
    base_hash: String,
    encoding: String,
    text: Rope,
}

impl Snapshot {
    fn capture(editor: &EditorDocument) -> Self {
        let encoding = match editor.encoding() {
            TextEncoding::Utf8 { bom: true } => "utf-8-bom",
            other => other.name(),
        };
        let (base_hash, encoding) = editor
            .recovered_source_conflict()
            .unwrap_or((editor.file_hash(), encoding));
        Self {
            base_hash: base_hash.into(),
            encoding: encoding.into(),
            text: editor.snapshot(),
        }
    }

    fn materialize(&self) -> SourceDraft {
        SourceDraft {
            base_hash: self.base_hash.clone(),
            encoding: self.encoding.clone(),
            text: self.text.to_string(),
        }
    }
}

impl Writes {
    pub(super) fn failure(&self) -> Option<(&str, &str)> {
        self.waiting
            .iter()
            .find_map(|change| Some((change.path.as_str(), change.error.as_deref()?)))
    }
}

impl HeronApp {
    pub(in crate::app) fn schedule_source_draft(&mut self, cx: &mut Context<Self>) {
        if self.editor_marked_range.is_some() || !self.editing {
            return;
        }
        let (Some(path), Some(editor)) = (self.recovery_path(), self.editor.as_ref()) else {
            return;
        };
        if editor.recovered_source_conflict().is_some() && !editor.dirty_before_conflict() {
            return;
        }
        let snapshot = editor.dirty().then(|| Snapshot::capture(editor));
        self.queue_backup(path.to_owned(), snapshot, cx);
    }

    pub(super) fn clear_backup(&mut self, path: String, cx: &mut Context<Self>) {
        self.queue_backup(path, None, cx);
    }

    fn queue_backup(&mut self, path: String, snapshot: Option<Snapshot>, cx: &mut Context<Self>) {
        let Some(key) = source_key(&path) else { return };
        let recovery = &mut self.source_recovery;
        let writes = &mut recovery.writes;
        let previous = writes
            .waiting
            .iter()
            .position(|change| change.key == key)
            .and_then(|index| writes.waiting.remove(index));
        let clear = snapshot.is_none();
        if clear {
            recovery.restored.remove(&key);
            if !recovery.stored.contains(&key) && writes.active.as_ref() != Some(&key) {
                return;
            }
        }
        let ready = clear || previous.is_some_and(|change| change.ready && change.error.is_none());
        writes.waiting.push_back(Change {
            path,
            key,
            snapshot,
            ready,
            error: None,
        });
        if ready {
            self.dispatch_backup(cx);
        } else if writes.timer.is_none() {
            let timer = cx.background_executor().timer(INTERVAL);
            writes.timer = Some(cx.spawn(async move |this, cx| {
                timer.await;
                let _ = this.update(cx, |app, cx| {
                    let writes = &mut app.source_recovery.writes;
                    writes.timer = None;
                    for change in &mut writes.waiting {
                        change.ready = true;
                    }
                    app.dispatch_backup(cx);
                });
            }));
        }
    }

    fn dispatch_backup(&mut self, cx: &mut Context<Self>) {
        let writes = &mut self.source_recovery.writes;
        if writes.active.is_some() {
            return;
        }
        let Some(session) = &self.session else { return };
        let Some(index) = writes
            .waiting
            .iter()
            .position(|change| change.ready && change.error.is_none())
        else {
            return;
        };
        let change = writes.waiting.remove(index).expect("ready draft");
        let generation = session.generation();
        let writer = session.prepare_source_draft(&change.path);
        writes.active = Some(change.key.clone());
        let task = cx.background_executor().spawn(async move {
            let result = writer
                .and_then(|writer| writer.run(change.snapshot.as_ref().map(Snapshot::materialize)));
            (change, result)
        });
        cx.spawn(async move |this, cx| {
            let (mut change, result) = task.await;
            let _ = this.update(cx, |app, cx| {
                if app.session.as_ref().map(ProjectSession::generation) != Some(generation) {
                    return;
                }
                let recovery = &mut app.source_recovery;
                let writes = &mut recovery.writes;
                writes.active = None;
                match result {
                    Ok(()) if change.snapshot.is_some() => {
                        recovery.stored.insert(change.key);
                    }
                    Ok(()) => {
                        recovery.stored.remove(&change.key);
                    }
                    Err(error) => {
                        if !writes.waiting.iter().any(|next| next.key == change.key) {
                            change.error = Some(error.to_string());
                            writes.waiting.push_back(change);
                        }
                    }
                }
                app.dispatch_backup(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn retry_backups(&mut self, cx: &mut Context<Self>) {
        for change in &mut self.source_recovery.writes.waiting {
            if change.error.take().is_some() {
                change.ready = true;
            }
        }
        self.dispatch_backup(cx);
        cx.notify();
    }

    pub(in crate::app) fn guard_source_backups(&mut self, cx: &mut Context<Self>) -> bool {
        let writes = &self.source_recovery.writes;
        if writes.active.is_none() && writes.waiting.is_empty() {
            return false;
        }
        self.status = Status {
            tone: Tone::Warn,
            message: if writes.failure().is_some() {
                "本地草稿未同步，请先重试".into()
            } else {
                "正在同步本地草稿，请稍后重试".into()
            },
        };
        cx.notify();
        true
    }
}
