use super::*;
use heron_app::{BlockEdit, BlockTarget};

mod link;

pub(super) enum Pending {
    Verifying(Arc<Change>),
    Saving(Arc<Change>),
}

struct Snapshot {
    generation: u64,
    page: usize,
    path: String,
    source: String,
    motion_epoch: u64,
    from_paper: bool,
    change: Arc<Change>,
}

impl Snapshot {
    fn guide(&self, app: &mut HeronApp, id: &str, cx: &gpui::App) {
        if !cx.reduce_motion() && app.selected_link.as_deref() == Some(id) {
            if let Some(pair) = &mut app.reading_pair {
                pair.anchors.motion.confirm_link(
                    self.motion_epoch,
                    id,
                    self.from_paper,
                    cx.background_executor().now(),
                );
            }
        }
    }

    fn current(&self, app: &HeronApp) -> bool {
        self.generation == app.pdf_generation
            && app
                .reading_pair
                .as_ref()
                .is_some_and(|pair| pair.path == self.path)
            && app.center_view == CenterView::Document
            && app
                .document
                .as_ref()
                .and_then(|doc| doc.pdf.as_ref())
                .is_some_and(|pdf| pdf.current_page == self.page)
            && app.editor_error.is_none()
            && app
                .editor
                .as_ref()
                .is_some_and(|editor| !editor.dirty() && editor.file_hash() == self.source)
            && match &*self.change {
                Change::Quick(pending) | Change::Link(pending, _) => pending.is_current(app),
                Change::Unpair(request, _) => request.is_current(app),
                Change::Disconnect(id, _) | Change::Rewire(id) => {
                    app.selected_link.as_ref() == Some(id)
                }
                Change::Code(_) => true,
            }
    }
}

pub(super) enum Change {
    Quick(records::PendingLink),
    Code(String),
    Link(records::PendingLink, Option<(String, Side)>),
    Rewire(String),
    Disconnect(String, String),
    Unpair(Arc<commands::Unpair>, String),
}

pub(super) enum Action<'a> {
    Quick(Option<TextRange>),
    Reviewed(Option<&'a Region>, &'a Link),
    Code,
    Connect(
        &'a str,
        &'a str,
        bool,
        Option<Side>,
        Option<String>,
        Option<String>,
    ),
    Rewire(&'a str, BlockTarget<'a>, Option<String>, Option<String>),
    Disconnect(&'a str, bool),
    Unpair(Arc<commands::Unpair>, bool),
}

pub(super) fn next_tone(file: &LinksFile) -> u8 {
    let mut counts = [0usize; PALETTE.len()];
    for color in file
        .regions
        .iter()
        .filter_map(|region| region.color)
        .chain(file.code_blocks.iter().map(|block| block.color))
    {
        counts[color as usize % PALETTE.len()] += 1;
    }
    counts
        .iter()
        .enumerate()
        .min_by_key(|(_, count)| *count)
        .map_or(0, |(index, _)| index as u8)
}

impl HeronApp {
    pub(in crate::app::reading_pair::anchors) fn connect_paper_box(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        self.start_block_change(Action::Quick(None), cx);
    }

    pub(in crate::app::reading_pair::anchors) fn connect_parameter(
        &mut self,
        range: TextRange,
        cx: &mut Context<Self>,
    ) {
        self.start_block_change(Action::Quick(Some(range)), cx);
    }

    pub(in crate::app::reading_pair) fn save_code_block(&mut self, cx: &mut Context<Self>) {
        self.start_block_change(Action::Code, cx);
    }

    pub(super) fn verify_block(
        mut edit: BlockEdit,
        cx: &mut Context<Self>,
    ) -> gpui::Task<Result<BlockEdit, heron_app::AppError>> {
        cx.background_executor()
            .spawn(async move { edit.verify().map(|_| edit) })
    }

    #[cfg(test)]
    pub(super) fn connect_blocks(&mut self, region: &str, code: &str, cx: &mut Context<Self>) {
        self.start_block_change(Action::Connect(region, code, true, None, None, None), cx);
    }

    fn plan_block_change(&self, action: Action) -> Result<(BlockEdit, Change), String> {
        let session = self.session.as_ref().ok_or("项目已关闭")?;
        let file = &session.registry().file;
        let editor = self
            .editor
            .as_ref()
            .filter(|editor| !editor.dirty() && self.editor_error.is_none())
            .ok_or("请先保存源码")?;
        match action {
            Action::Reviewed(region, link) => {
                let draft = self.reading_pair.as_ref().and_then(|p| p.anchors.draft);
                let pending = records::PendingLink::new(self, editor, link.id.clone(), draft);
                match region {
                    Some(region) => {
                        session.plan_region_link(region.clone(), link.clone(), editor.file_hash())
                    }
                    None => session.plan_source_link(link.clone(), editor.file_hash()),
                }
                .map(|edit| (edit, Change::Link(pending, None)))
                .map_err(|error| error.to_string())
            }
            Action::Quick(parameter) => self
                .plan_paper_box(parameter, editor)
                .map(|(edit, pending)| (edit, Change::Quick(pending))),
            Action::Rewire(id, target, paper_port, code_port) => session
                .plan_rewire_with_ports(
                    id,
                    target,
                    records::new_id("code_gpui")?,
                    paper_port,
                    code_port,
                    editor.file_hash(),
                )
                .map(|edit| (edit, Change::Rewire(id.to_string())))
                .map_err(|error| error.to_string()),
            Action::Unpair(request, keep) => {
                if !request.is_current(self) {
                    return Err("配对已变化，请重新选择参数编号".into());
                }
                let region = self.selected_region.clone().ok_or("请选择参数编号")?;
                session
                    .plan_unpair(
                        &request.selection.id,
                        records::new_id("code_gpui")?,
                        keep,
                        editor.file_hash(),
                    )
                    .map(|edit| (edit, Change::Unpair(request, region)))
                    .map_err(|error| error.to_string())
            }
            Action::Disconnect(id, keep) => {
                let region = self.selected_region.clone().ok_or("请选择要断开的连线")?;
                session
                    .plan_disconnect(id, records::new_id("code_gpui")?, keep, editor.file_hash())
                    .map(|edit| (edit, Change::Disconnect(id.to_string(), region)))
                    .map_err(|error| error.to_string())
            }
            Action::Connect(region, code, _, side, paper_port, code_port) => {
                let id = records::new_id("lnk_wire")?;
                session
                    .plan_block_link_with_ports(
                        region,
                        code,
                        id.clone(),
                        paper_port,
                        code_port,
                        editor.file_hash(),
                    )
                    .map(|edit| {
                        let pending = records::PendingLink::new(self, editor, id, None);
                        let exit = side.map(|side| (region.to_owned(), side));
                        (edit, Change::Link(pending, exit))
                    })
                    .map_err(|error| error.to_string())
            }
            Action::Code => {
                let block = CodeBlock {
                    id: records::new_id("code_gpui")?,
                    color: next_tone(file),
                    code: self
                        .active_code_anchor()
                        .ok_or("请在非空行放置光标或选中代码")?,
                };
                let change = Change::Code(block.id.clone());
                session
                    .plan_code_block(block, editor.file_hash())
                    .map(|edit| (edit, change))
                    .map_err(|error| error.to_string())
            }
        }
    }

    pub(super) fn start_block_change(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.guard_paper_note("保存块", cx)
            || self.guard_paper_queue(cx)
            || (self.picking_parameter() && !matches!(action, Action::Quick(Some(_))))
            || self.research_copy_open()
        {
            return;
        }
        let Some(pair) = &self.reading_pair else {
            return;
        };
        if pair.anchors.blocks.busy() || pair.anchors.adjustment.is_some() {
            return;
        }
        let from_paper = matches!(
            &action,
            Action::Connect(_, _, true, _, _, _) | Action::Rewire(_, BlockTarget::Code(_), _, _)
        );
        let (edit, change) = match self.plan_block_change(action) {
            Ok(plan) => plan,
            Err(message) => {
                self.status = Status {
                    tone: Tone::Warn,
                    message,
                };
                cx.notify();
                return;
            }
        };
        let Some(document) = &self.document else {
            return;
        };
        let Some(pdf) = &document.pdf else { return };
        let Some(editor) = &self.editor else { return };
        let snapshot = Snapshot {
            motion_epoch: pair.anchors.motion.epoch,
            from_paper,
            page: pdf.current_page,
            generation: self.pdf_generation,
            path: pair.path.clone(),
            source: editor.file_hash().to_owned(),
            change: Arc::new(change),
        };
        if let Some(pair) = &mut self.reading_pair {
            pair.anchors.blocks.pending = Some(Pending::Verifying(snapshot.change.clone()));
        }
        cx.notify();
        let task = Self::verify_block(edit, cx);
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                let Some(pair) = &mut app.reading_pair else {
                    return;
                };
                if !matches!(&pair.anchors.blocks.pending,
                    Some(Pending::Verifying(current)) if Arc::ptr_eq(current, &snapshot.change))
                {
                    return;
                }
                pair.anchors.blocks.pending = None;
                cx.notify();
                if !snapshot.current(app) {
                    app.status = Status {
                        tone: Tone::Warn,
                        message: "对照已变化，请重新操作".to_string(),
                    };
                    return;
                }
                let Some(session) = &mut app.session else {
                    return;
                };
                if matches!(*snapshot.change, Change::Quick(_) | Change::Link(..)) {
                    match result.and_then(|edit| session.prepare_pdf_block_write(edit)) {
                        Ok(write) => app.start_link_write(snapshot, write, cx),
                        Err(error) => {
                            app.status = Status {
                                tone: Tone::Warn,
                                message: error.to_string(),
                            };
                        }
                    }
                    return;
                }
                if let Err(error) = result.and_then(|edit| session.commit_block_edit(edit)) {
                    app.status = Status {
                        tone: Tone::Warn,
                        message: error.to_string(),
                    };
                    return;
                }
                if let Change::Disconnect(id, _) = &*snapshot.change {
                    app.begin_wire_retract(id, cx);
                }
                let message = match &*snapshot.change {
                    Change::Quick(_) | Change::Link(..) => {
                        unreachable!("links use the paper writer")
                    }
                    Change::Code(id) => {
                        app.select_code_block(Some(id.clone()));
                        if app.page_frames().next().is_some() {
                            "已建立代码块 · 将行号旁的圆点拖到论文框的圆点上"
                        } else {
                            "已建立代码块 · 在左侧框选原文，点击「保留为块」"
                        }
                    }
                    Change::Rewire(id) => {
                        app.select_link(id, cx);
                        snapshot.guide(app, id, cx);
                        "已改接 · 原来的块仍保留"
                    }
                    Change::Disconnect(_, region) | Change::Unpair(_, region) => {
                        app.sync_canvas_positions();
                        app.select_region(region, cx);
                        if matches!(*snapshot.change, Change::Unpair(..)) {
                            "已解除配对 · 两端的块仍保留"
                        } else {
                            "已断开 · 两端的块仍保留"
                        }
                    }
                };
                app.status = Status {
                    tone: Tone::Success,
                    message: message.to_owned(),
                };
            });
        })
        .detach();
    }
}
