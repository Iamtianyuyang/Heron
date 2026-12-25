use super::*;
use gpui::FocusHandle;
use heron_app::{CheckpointResume, ResearchCheckpoint, ResearchCopyPlan, ResearchCopyReceipt};

mod checkpoint;
mod difference;
#[cfg(test)]
mod tests;
mod view;

#[derive(Default)]
pub(super) struct ResearchCopyUi {
    baseline: Option<String>,
    identity_error: Option<String>,
    dialog: Option<Dialog>,
    request: u64,
    checkpoint: checkpoint::CheckpointState,
}

struct Dialog {
    stage: Stage,
    previous: FocusHandle,
    cancel: FocusHandle,
    confirm: FocusHandle,
}

enum Stage {
    Loading,
    CheckingCheckpoint(u64),
    Preview(Box<ResearchCopyPlan>),
    Creating,
    Editing {
        error: Option<String>,
        saving: bool,
    },
    Difference {
        path: String,
        rows: Vec<SnapshotPairRow>,
        truncated: bool,
        identical: bool,
    },
    Failed(String),
}

enum Outcome {
    Display(Stage),
    Created(ResearchCopyReceipt),
    Saved(ResearchCheckpoint),
    Resumed(CheckpointResume),
}

impl HeronApp {
    pub(in crate::app) fn load_research_copy_identity(&mut self) {
        let Some(session) = &self.session else { return };
        let research = &mut self.snapshot_ui.research;
        match session.research_copy_baseline() {
            Ok(baseline) => research.baseline = baseline,
            Err(error) => research.identity_error = Some(error.to_string()),
        }
        if research.baseline.is_some() {
            match session.has_research_checkpoint() {
                Ok(available) => research.checkpoint.available = available,
                Err(error) => research.identity_error = Some(error.to_string()),
            }
        }
    }

    pub(in crate::app) fn research_copy_open(&self) -> bool {
        self.snapshot_ui.research.dialog.is_some()
    }

    pub(in crate::app) fn can_preview_copy_edit(&self) -> bool {
        let research = &self.snapshot_ui.research;
        research.baseline.is_some() && research.identity_error.is_none()
    }

    fn begin_research_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.research_copy_open() || self.snapshot_ui.busy() || self.project_prompt_open {
            return false;
        }
        if self.paper_box_active() || self.editing_paper_note() {
            self.status = Status {
                tone: Tone::Warn,
                message: "请先完成或取消当前框选或批注".to_string(),
            };
            cx.notify();
            return false;
        }
        if self.guard_source_draft(cx)
            || self.guard_dirty_inspector("查看研究副本")
            || self.guard_dirty_writing("查看研究副本")
        {
            cx.notify();
            return false;
        }
        let original = self.snapshot_ui.research.baseline.is_none();
        if original && self.guard_active_experiment("创建研究副本") {
            cx.notify();
            return false;
        }
        let Some(session) = &self.session else {
            return false;
        };
        if self.reading_pair.is_none() && !self.snapshot_ui.research.checkpoint.available {
            return false;
        }
        if original {
            if let Err(error) = session.agent_context().ensure_can_close() {
                self.status = Status {
                    tone: Tone::Warn,
                    message: error.to_string(),
                };
                cx.notify();
                return false;
            }
        }
        let dialog = Dialog {
            stage: Stage::Loading,
            previous: window
                .focused(cx)
                .unwrap_or_else(|| self.root_focus.clone()),
            cancel: cx.focus_handle(),
            confirm: cx.focus_handle(),
        };
        window.focus(&dialog.cancel, cx);
        self.snapshot_ui.research.dialog = Some(dialog);
        true
    }

    fn open_research_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reading_pair.is_none() || !self.begin_research_dialog(window, cx) {
            return;
        }
        let baseline = self.snapshot_ui.research.baseline.clone();
        let (Some(session), Some(pair)) = (&self.session, &self.reading_pair) else {
            return;
        };
        if let Some(error) = self.snapshot_ui.research.identity_error.clone() {
            self.fail_research_copy(error, cx);
        } else if let Some(id) = baseline {
            let path = pair.path.clone();
            let root = session.root().to_path_buf();
            let data = session.data_dir().to_path_buf();
            let generation = session.generation();
            self.run_copy_task(window, cx, move || {
                let context = SnapshotContext::new(&root, &data, generation)?;
                let snapshot = context.read_snapshot_text(generation, &id, &path)?;
                let current = heron_app::read_text_file(&root, &path)?.text;
                Ok(Outcome::Display(difference::changed_lines(SnapshotPair {
                    path,
                    current,
                    snapshot,
                })))
            });
        } else {
            match session.research_copy_context() {
                Ok(context) => self.run_copy_task(window, cx, move || {
                    let plan = context.preview()?;
                    Ok(Outcome::Display(Stage::Preview(Box::new(plan))))
                }),
                Err(error) => self.fail_research_copy(error.to_string(), cx),
            }
        }
    }

    fn confirm_research_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(session), Some(dialog)) = (&self.session, &mut self.snapshot_ui.research.dialog)
        else {
            return;
        };
        if !matches!(dialog.stage, Stage::Preview(_)) {
            return;
        }
        let Stage::Preview(plan) = std::mem::replace(&mut dialog.stage, Stage::Creating) else {
            return;
        };
        window.focus(&self.root_focus, cx);
        match session.research_copy_context() {
            Ok(context) => self.run_copy_task(window, cx, move || {
                context.create(&plan).map(Outcome::Created)
            }),
            Err(error) => self.fail_research_copy(error.to_string(), cx),
        }
    }

    fn run_copy_task(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        action: impl FnOnce() -> Result<Outcome, heron_app::AppError> + Send + 'static,
    ) {
        let generation = self.snapshot_generation;
        let request = self.snapshot_ui.research.request.wrapping_add(1);
        self.snapshot_ui.research.request = request;
        let task = cx
            .background_executor()
            .spawn(async move { action().map_err(|error| error.to_string()) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |app, window, cx| {
                if generation != app.snapshot_generation
                    || request != app.snapshot_ui.research.request
                {
                    return;
                }
                let Some(dialog) = &mut app.snapshot_ui.research.dialog else {
                    return;
                };
                if matches!(dialog.stage, Stage::CheckingCheckpoint(pdf) if pdf != app.pdf_generation)
                {
                    if dialog.cancel.is_focused(window) {
                        window.focus(&app.root_focus, cx);
                    }
                    app.snapshot_ui.research.dialog = None;
                    cx.notify();
                    return;
                }
                match result {
                    Ok(Outcome::Display(stage)) => dialog.stage = stage,
                    Ok(Outcome::Saved(checkpoint)) => {
                        app.finish_checkpoint_save(checkpoint, window, cx)
                    }
                    Ok(Outcome::Resumed(resume)) => {
                        app.finish_checkpoint_resume(resume, window, cx)
                    }
                    Ok(Outcome::Created(receipt)) => {
                        app.snapshot_ui.research.dialog = None;
                        app.load_project(receipt.root.clone(), cx);
                        if app.snapshot_generation == generation {
                            app.status = Status {
                                tone: Tone::Warn,
                                message: format!(
                                    "副本已创建在 {}，但未切换：{}",
                                    receipt.root.display(),
                                    app.status.message
                                ),
                            };
                        }
                    }
                    Err(error) => {
                        if matches!(dialog.stage, Stage::Editing { .. }) {
                            app.checkpoint_save_error(error, window, cx);
                        } else {
                            window.focus(&dialog.cancel, cx);
                            app.fail_research_copy(error, cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn fail_research_copy(&mut self, error: String, cx: &mut Context<Self>) {
        if let Some(dialog) = &mut self.snapshot_ui.research.dialog {
            dialog.stage = Stage::Failed(error);
        }
        cx.notify();
    }

    pub(in crate::app) fn dismiss_research_copy(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editing_checkpoint() {
            self.cancel_checkpoint(false, window, cx);
            return;
        }
        let research = &mut self.snapshot_ui.research;
        if matches!(
            research.dialog.as_ref().map(|dialog| &dialog.stage),
            Some(Stage::Creating)
        ) {
            return;
        }
        if let Some(dialog) = research.dialog.take() {
            window.focus(&dialog.previous, cx);
            cx.notify();
        }
    }
}
