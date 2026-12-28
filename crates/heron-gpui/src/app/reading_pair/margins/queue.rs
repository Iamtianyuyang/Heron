use super::*;
use heron_app::session::MarginPositionReceipt;
use std::collections::VecDeque;

const LIMIT: usize = 8;
const SAVING: &str = "正在保存批注位置，请稍候";

pub(super) struct MarginQueue {
    session: u64,
    revision: u64,
    document: u64,
    items: VecDeque<Arc<MarginChange>>,
    failure: Option<String>,
}

impl MarginQueue {
    fn owns(&self, head: &Arc<MarginChange>) -> bool {
        self.items
            .front()
            .is_some_and(|item| Arc::ptr_eq(item, head))
    }

    fn current(&self, app: &HeronApp, head: &MarginPosition) -> bool {
        self.document == app.pdf_generation
            && app.session.as_ref().is_some_and(|session| {
                session.generation() == self.session
                    && session.state().registry_revision == self.revision
            })
            && app.document.as_ref().is_some_and(|document| {
                document.path == head.document_path
                    && document
                        .pdf
                        .as_ref()
                        .is_some_and(|pdf| pdf.current_page + 1 == head.page as usize)
            })
    }
}

impl MarginCards {
    pub(super) fn placement<'a>(
        &'a self,
        session: &'a ProjectSession,
        path: &str,
        key: &str,
        page: u32,
    ) -> Option<&'a MarginPosition> {
        if let Some(item) = self.queue.as_ref().and_then(|queue| {
            queue.items.iter().rev().find(|item| {
                let target = item.target();
                target.page == page && target.note_key == key && target.document_path == path
            })
        }) {
            return item.placement();
        }
        session
            .margin_position(path, key)
            .filter(|position| position.page == page && position.inline)
    }

    pub(super) fn origin(&self, card: &Card, page: u32) -> Point<f32> {
        if let Some(drag) = self.drag.as_ref().filter(|drag| drag.matches(card, page)) {
            return drag.preview;
        }
        let mut origin = card.origin;
        if let Some((left, right)) = card.visible {
            if origin.x < right && origin.x + card.width > left {
                origin.x = origin.x.clamp(left, (right - card.width).max(left));
            }
        }
        origin
    }
}

impl HeronApp {
    fn margin_queue(&self) -> Option<&MarginQueue> {
        self.reading_pair.as_ref()?.margins.queue.as_ref()
    }

    fn margin_queue_mut(&mut self) -> Option<&mut MarginQueue> {
        self.reading_pair.as_mut()?.margins.queue.as_mut()
    }

    pub(in crate::app::reading_pair) fn margin_write_pending(&self) -> bool {
        self.margin_queue().is_some()
    }

    pub(super) fn margin_queue_blocked(&self) -> bool {
        self.margin_queue()
            .is_some_and(|queue| queue.failure.is_some() || queue.items.len() >= LIMIT)
    }

    pub(in crate::app::reading_pair) fn guard_margin_queue(
        &mut self,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(queue) = self.margin_queue() else {
            return false;
        };
        self.status = Status {
            tone: Tone::Warn,
            message: if queue.failure.is_some() {
                "批注位置未保存，请重试或放弃未存位置".into()
            } else {
                SAVING.into()
            },
        };
        cx.notify();
        true
    }

    pub(super) fn enqueue_margin_change(&mut self, change: MarginChange, cx: &mut Context<Self>) {
        let (Some(pair), Some(session)) = (&mut self.reading_pair, &self.session) else {
            return;
        };
        let queue = pair.margins.queue.get_or_insert_with(|| MarginQueue {
            session: session.generation(),
            revision: session.state().registry_revision,
            document: self.pdf_generation,
            items: VecDeque::new(),
            failure: None,
        });
        if queue.items.len() >= LIMIT {
            self.guard_margin_queue(cx);
            return;
        }
        // Layout reads the latest queued preference, including a pending Home.
        // Both the hit boxes and the painted card must use its resolved position.
        pair.margins.layout.get_mut().key = None;
        queue.items.push_back(Arc::new(change));
        cx.notify();
        if queue.items.len() == 1 {
            self.write_margin_head(cx);
        }
    }

    fn write_margin_head(&mut self, cx: &mut Context<Self>) {
        let Some(queue) = self.margin_queue() else {
            return;
        };
        let Some(head) = queue.items.front().cloned() else {
            return;
        };
        if !queue.current(self, head.target()) {
            self.pause_margin_queue("项目或页面已变化，请核对后重新拖动".into(), cx);
            return;
        }
        let Some(session) = &self.session else { return };
        let write = match session.prepare_margin_change((*head).clone()) {
            Ok(write) => write,
            Err(error) => {
                self.pause_margin_queue(error.to_string(), cx);
                return;
            }
        };
        let task = cx.background_executor().spawn(async move { write.run() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| app.finish_margin_head(&head, result, cx));
        })
        .detach();
    }

    fn pause_margin_queue(&mut self, message: String, cx: &mut Context<Self>) {
        if let Some(queue) = self.margin_queue_mut() {
            queue.failure = Some(message);
            cx.notify();
        }
    }

    fn finish_margin_head(
        &mut self,
        head: &Arc<MarginChange>,
        result: Result<MarginPositionReceipt, heron_app::AppError>,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = &mut self.session else {
            return;
        };
        let result = result.and_then(|receipt| session.finish_margin_position_write(receipt));
        if result.is_ok() {
            let target = head.target();
            self.sync_canvas_position(&target.document_path, &target.note_key);
        }
        cx.notify();
        let Some(queue) = self.margin_queue_mut().filter(|queue| queue.owns(head)) else {
            return;
        };
        match result {
            Ok(state) => queue.revision = state.registry_revision,
            Err(error) => {
                self.pause_margin_queue(error.to_string(), cx);
                return;
            }
        }
        queue.items.pop_front();
        if !queue.items.is_empty() {
            self.write_margin_head(cx);
            return;
        }
        if let Some(pair) = &mut self.reading_pair {
            pair.margins.queue = None;
        }
        if self.status.message == SAVING {
            self.status = Status {
                tone: Tone::Success,
                message: "批注位置已保存".into(),
            };
        }
    }

    fn resolve_margin_failure(
        &mut self,
        head: &Arc<MarginChange>,
        retry: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(queue) = self.margin_queue_mut().filter(|queue| queue.owns(head)) else {
            return;
        };
        if queue.failure.take().is_none() {
            return;
        }
        if retry {
            self.status = Status {
                tone: Tone::Info,
                message: SAVING.into(),
            };
            self.write_margin_head(cx);
        } else if let Some(pair) = &mut self.reading_pair {
            pair.margins.queue = None;
            pair.margins.layout.get_mut().key = None;
            self.status = Status {
                tone: Tone::Info,
                message: "已放弃未保存的批注位置".into(),
            };
        }
        cx.notify();
    }

    pub(in crate::app::reading_pair) fn margin_queue_controls(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let queue = self.margin_queue()?;
        let count = queue.items.len();
        let row = div()
            .flex()
            .items_center()
            .gap(px(tokens::GRID))
            .min_w(px(0.))
            .text_size(px(tokens::CAPTION))
            .text_color(rgb(tokens::MUTED))
            .font_features(self.numerals.features());
        if let Some(message) = &queue.failure {
            let retry = queue.items.front()?.clone();
            let discard = retry.clone();
            return Some(
                row.child(toolbar_button(
                    "重试",
                    "desk-margin-retry",
                    move |app, cx| {
                        app.resolve_margin_failure(&retry, true, cx);
                    },
                    cx,
                ))
                .child(toolbar_button(
                    "放弃未存位置",
                    "desk-margin-discard",
                    move |app, cx| {
                        app.resolve_margin_failure(&discard, false, cx);
                    },
                    cx,
                ))
                .child(
                    div()
                        .truncate()
                        .min_w(px(0.))
                        .text_color(rgb(tokens::DANGER))
                        .child(format!("{count} 个位置未保存 · {message}")),
                )
                .into_any_element(),
            );
        }
        let hint = if count >= LIMIT {
            "请稍候再拖动"
        } else {
            "可继续拖动"
        };
        Some(
            row.child(
                div()
                    .min_w(px(0.))
                    .truncate()
                    .child(format!("正在保存 {count} 个批注位置 · {hint}")),
            )
            .into_any_element(),
        )
    }
}
