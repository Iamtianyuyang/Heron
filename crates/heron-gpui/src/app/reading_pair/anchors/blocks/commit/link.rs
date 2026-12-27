use super::*;
use heron_app::session::{PaperBlockReceipt, PaperBlockWrite};

impl HeronApp {
    pub(super) fn start_link_write(
        &mut self,
        snapshot: Snapshot,
        write: PaperBlockWrite,
        cx: &mut Context<Self>,
    ) {
        let Some(pair) = &mut self.reading_pair else {
            return;
        };
        pair.anchors.blocks.pending = Some(Pending::Saving(snapshot.change.clone()));
        let task = cx.background_executor().spawn(async move { write.run() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| app.finish_link_write(snapshot, result, cx));
        })
        .detach();
    }

    fn finish_link_write(
        &mut self,
        snapshot: Snapshot,
        result: Result<PaperBlockReceipt, heron_app::AppError>,
        cx: &mut Context<Self>,
    ) {
        let current = snapshot.current(self);
        let result = result.and_then(|receipt| {
            self.session
                .as_mut()
                .ok_or_else(|| heron_app::AppError::Validation("关联已保存，项目已关闭。".into()))?
                .finish_pdf_block_write(receipt)
        });
        cx.notify();
        let Some(pair) = self.reading_pair.as_mut().filter(|pair| {
            matches!(&pair.anchors.blocks.pending,
                Some(Pending::Saving(owner)) if Arc::ptr_eq(owner, &snapshot.change))
        }) else {
            return;
        };
        pair.anchors.blocks.pending = None;
        if let Err(error) = result {
            self.status = Status {
                tone: Tone::Warn,
                message: error.to_string(),
            };
            return;
        }
        let pending = match &*snapshot.change {
            Change::Quick(pending) => {
                if pending.matches_draft(pair.anchors.draft) {
                    pair.anchors.draft = None;
                }
                pending
            }
            Change::Link(pending, exit) => {
                if let Some((region, side)) = exit {
                    self.desk.paper_exits.insert(region.clone(), *side);
                }
                pending
            }
            _ => return,
        };
        // A review can save one subrange while the original larger draft
        // remains available for other steps. Normal navigation is guarded.
        if !current || pair.anchors.draft.is_some() {
            self.status = Status {
                tone: Tone::Success,
                message: "已保存关联，保留当前选区".into(),
            };
            return;
        }
        if !self.select_link_in_memory(&pending.id, cx) {
            return;
        }
        self.queue_current_reading_selection(cx);
        if matches!(*snapshot.change, Change::Link(..)) {
            snapshot.guide(self, &pending.id, cx);
            self.status = Status {
                tone: Tone::Success,
                message: "已连接 · 点击论文块切换关联".into(),
            };
            return;
        }
        self.prepare_paper_anchors();
        if self.parameter_mark(&pending.id).is_some() {
            self.follow_parameter_in_epoch(&pending.id, true, Some(snapshot.motion_epoch), cx);
            return;
        }
        self.request_source_alignment();
        self.status = Status {
            tone: Tone::Success,
            message: "已关联论文与源码 · 点击论文框定位代码".into(),
        };
    }
}
