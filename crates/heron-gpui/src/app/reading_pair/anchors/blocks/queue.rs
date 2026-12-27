use std::collections::VecDeque;

use super::*;

pub(super) const LIMIT: usize = 8;

pub(in crate::app::reading_pair::anchors) struct PaperQueue {
    project: String,
    session: u64,
    revision: u64,
    document: u64,
    source: String,
    items: VecDeque<Arc<Region>>,
    failure: Option<String>,
}

impl PaperQueue {
    fn owns_head(&self, head: &Arc<Region>) -> bool {
        self.items
            .front()
            .is_some_and(|item| Arc::ptr_eq(item, head))
    }

    pub(in crate::app::reading_pair::anchors) fn failed_head(&self) -> Option<&Arc<Region>> {
        self.failure.as_ref()?;
        self.items.front()
    }

    pub(in crate::app::reading_pair::anchors) fn full(&self) -> bool {
        self.items.len() >= LIMIT
    }

    fn current(&self, app: &HeronApp) -> bool {
        let (Some(session), Some(document), Some(pair), Some(item)) = (
            &app.session,
            &app.document,
            &app.reading_pair,
            self.items.front(),
        ) else {
            return false;
        };
        self.project == session.project_key()
            && self.session == session.generation()
            && self.revision == session.state().registry_revision
            && self.document == app.pdf_generation
            && self.source == pair.path
            && app.center_view == CenterView::Document
            && item.theory.path == document.path
            && item.theory.area.as_ref().is_some_and(|area| {
                document.pdf_digest.as_ref() == Some(&area.digest)
                    && document
                        .pdf
                        .as_ref()
                        .is_some_and(|pdf| pdf.current_page + 1 == area.page as usize)
            })
    }

    pub(in crate::app::reading_pair::anchors) fn previews(
        &self,
    ) -> impl Iterator<Item = (&PageArea, u32)> {
        self.items.iter().enumerate().filter_map(|(index, item)| {
            let failed = index == 0 && self.failure.is_some();
            Some((
                item.theory.area.as_ref()?,
                if failed { tokens::DANGER } else { tokens::WARN },
            ))
        })
    }

    pub(in crate::app::reading_pair::anchors) fn hint(&self) -> String {
        let count = self.items.len();
        match &self.failure {
            Some(message) => format!("{count} 框待存 · {message}"),
            None if self.full() => format!("已有 {count} 框待存 · 请稍后再保留新框"),
            None => format!("{count} 框待存 · 可继续拖框，Enter 保留"),
        }
    }
}

impl HeronApp {
    pub(in crate::app::reading_pair::anchors) fn paper_queue(&self) -> Option<&PaperQueue> {
        self.reading_pair.as_ref()?.anchors.paper_queue.as_ref()
    }

    fn paper_queue_mut(&mut self) -> Option<&mut PaperQueue> {
        self.reading_pair.as_mut()?.anchors.paper_queue.as_mut()
    }

    pub(in crate::app) fn guard_paper_queue(&mut self, cx: &mut Context<Self>) -> bool {
        if self.guard_sticky_write(cx) || self.guard_anchor_write(cx) || self.guard_margin_queue(cx)
        {
            return true;
        }
        let Some(queue) = self.paper_queue() else {
            return false;
        };
        self.status = Status {
            tone: Tone::Warn,
            message: if queue.failure.is_some() {
                "论文块尚未保存，请先重试或放弃红框".into()
            } else if queue.full() {
                queue.hint()
            } else {
                "请等待论文块保存完成，可继续拖框".into()
            },
        };
        cx.notify();
        true
    }

    pub(in crate::app::reading_pair::anchors) fn save_pdf_block(&mut self, cx: &mut Context<Self>) {
        if !self.paper_draft_ready()
            || self.guard_paper_note("保存块", cx)
            || self.research_copy_open()
        {
            return;
        }
        if self
            .paper_queue()
            .is_some_and(|queue| queue.full() || queue.failure.is_some())
        {
            self.guard_paper_queue(cx);
            return;
        }
        let (Some(pair), Some(document)) = (&mut self.reading_pair, &self.document) else {
            return;
        };
        let Some(draft) = pair.anchors.draft else {
            return;
        };
        let region = match draft.region(document, 0) {
            Ok(region) => region,
            Err(message) => {
                self.status = Status {
                    tone: Tone::Warn,
                    message,
                };
                cx.notify();
                return;
            }
        };
        pair.anchors.draft = None;
        self.enqueue_paper_region(region, cx);
    }

    pub(super) fn enqueue_paper_region(&mut self, region: Region, cx: &mut Context<Self>) {
        let (Some(pair), Some(session)) = (&mut self.reading_pair, &self.session) else {
            return;
        };
        let queue = pair.anchors.paper_queue.get_or_insert_with(|| PaperQueue {
            project: session.project_key().to_owned(),
            session: session.generation(),
            revision: session.state().registry_revision,
            document: self.pdf_generation,
            source: pair.path.clone(),
            items: VecDeque::new(),
            failure: None,
        });
        queue.items.push_back(Arc::new(region));
        cx.notify();
        if queue.items.len() == 1 {
            self.verify_paper_head(cx);
        }
    }

    fn pause_paper_queue(&mut self, message: String, cx: &mut Context<Self>) {
        if let Some(queue) = self.paper_queue_mut() {
            queue.failure = Some(message.clone());
            self.status = Status {
                tone: Tone::Warn,
                message,
            };
            cx.notify();
        }
    }

    fn verify_paper_head(&mut self, cx: &mut Context<Self>) {
        const STALE: &str = "项目、论文或版本已变化，未写入";
        let Some(queue) = self.paper_queue() else {
            return;
        };
        if !queue.current(self) {
            self.pause_paper_queue(STALE.into(), cx);
            return;
        }
        let (Some(session), Some(head)) = (&self.session, queue.items.front().cloned()) else {
            return;
        };
        let mut region = (*head).clone();
        region.color = Some(commit::next_tone(&session.registry().file));
        let edit = match session.plan_pdf_block(region) {
            Ok(edit) => edit,
            Err(error) => {
                self.pause_paper_queue(error.to_string(), cx);
                return;
            }
        };
        let task = Self::verify_block(edit, cx);
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let Ok(Some(write)) = this.update(cx, |app, cx| {
                let queue = app.paper_queue().filter(|queue| queue.owns_head(&head))?;
                if !queue.current(app) {
                    app.pause_paper_queue(STALE.into(), cx);
                    return None;
                }
                let session = app.session.as_ref()?;
                match result.and_then(|edit| session.prepare_pdf_block_write(edit)) {
                    Ok(write) => Some(cx.background_executor().spawn(async move { write.run() })),
                    Err(error) => {
                        app.pause_paper_queue(error.to_string(), cx);
                        None
                    }
                }
            }) else {
                return;
            };
            let result = write.await;
            let _ = this.update(cx, |app, cx| app.finish_paper_head(&head, result, cx));
        })
        .detach();
    }

    fn finish_paper_head(
        &mut self,
        head: &Arc<Region>,
        result: Result<heron_app::session::PaperBlockReceipt, heron_app::AppError>,
        cx: &mut Context<Self>,
    ) {
        let current = self.paper_queue().is_some_and(|queue| queue.current(self));
        let result = result.and_then(|receipt| {
            self.session
                .as_mut()
                .ok_or_else(|| {
                    heron_app::AppError::Validation("论文块已保存，项目已关闭。".into())
                })?
                .finish_pdf_block_write(receipt)
        });
        cx.notify();
        let Some(queue) = self.paper_queue_mut().filter(|queue| queue.owns_head(head)) else {
            self.status = Status {
                tone: Tone::Warn,
                message: match result {
                    Ok(_) => "论文块已保存，当前视图已切换。".into(),
                    Err(error) => error.to_string(),
                },
            };
            return;
        };
        let state = match result {
            Ok(state) => state,
            Err(error) => {
                self.pause_paper_queue(error.to_string(), cx);
                return;
            }
        };
        queue.items.pop_front();
        queue.revision = state.registry_revision;
        if !queue.items.is_empty() {
            self.verify_paper_head(cx);
            return;
        }
        let pair = self.reading_pair.as_mut().unwrap();
        pair.anchors.paper_queue = None;
        self.status = Status {
            tone: Tone::Success,
            message: if self
                .session
                .as_ref()
                .is_some_and(|session| session.registry().file.code_blocks.is_empty())
            {
                "已保留论文块 · 选中右侧代码，点击「建代码块」".into()
            } else {
                "已保留论文块 · 将框边的圆点拖到代码块的圆点上".into()
            },
        };
        if current && pair.anchors.draft.is_none() && self.select_region_in_memory(&head.id, cx) {
            self.queue_current_reading_selection(cx);
        }
    }

    pub(in crate::app::reading_pair::anchors) fn retry_paper_block(
        &mut self,
        head: &Arc<Region>,
        cx: &mut Context<Self>,
    ) {
        let Some(queue) = self.paper_queue_mut() else {
            return;
        };
        if queue
            .failed_head()
            .is_some_and(|item| Arc::ptr_eq(head, item))
        {
            queue.failure = None;
            self.verify_paper_head(cx);
            cx.notify();
        }
    }

    pub(in crate::app::reading_pair::anchors) fn discard_paper_block(
        &mut self,
        head: &Arc<Region>,
        cx: &mut Context<Self>,
    ) {
        let Some(pair) = &mut self.reading_pair else {
            return;
        };
        let Some(queue) = &mut pair.anchors.paper_queue else {
            return;
        };
        if queue
            .failed_head()
            .is_none_or(|item| !Arc::ptr_eq(head, item))
        {
            return;
        }
        queue.items.pop_front();
        if queue.items.is_empty() {
            pair.anchors.paper_queue = None;
        } else {
            queue.failure = Some("点击重试继续保存".into());
        }
        self.status = Status {
            tone: Tone::Info,
            message: "已放弃一个未保存的论文框".into(),
        };
        cx.notify();
    }
}
