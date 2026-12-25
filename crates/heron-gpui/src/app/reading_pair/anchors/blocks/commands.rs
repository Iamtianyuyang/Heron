use super::*;
use commit::Action;
use heron_app::BlockTarget;

mod unpair;
pub(super) use unpair::Unpair;

#[allow(clippy::large_enum_variant)] // debt: 变体装箱评估
pub(super) enum Operation {
    Replace(String),
    Transfer(String),
    Unpair(Arc<Unpair>),
    PortConnect(ports::CustomPortSelection, actions::Stamp),
    FrameRewire { id: String, end: FrameEnd },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RedirectAccess {
    Blocked,
    SelectOnly,
    Editable,
}

pub(super) struct PreviewAccess {
    link: String,
    revision: (u64, u64, u64, usize),
    access: RedirectAccess,
}

/// 两条线的代码端是不是同一处：两边都有列号才比列号，否则退到
/// path + start..end + 选中文本（S3 规格 B）。
pub(super) fn same_code_anchor(left: &CodeAnchor, right: &CodeAnchor) -> bool {
    if left.path != right.path || left.start != right.start || left.end != right.end {
        return false;
    }
    match (
        left.start_column,
        left.end_column,
        right.start_column,
        right.end_column,
    ) {
        (Some(left_start), Some(left_end), Some(right_start), Some(right_end)) => {
            left_start == right_start && left_end == right_end
        }
        _ => left.snippet.trim() == right.snippet.trim(),
    }
}

fn columns(code: &CodeAnchor) -> Option<String> {
    let (first, end) = (code.start_column?, code.end_column?);
    (code.start == code.end && end > first).then(|| {
        format!(
            "第 {}–{} 列 · {}",
            first,
            end - 1,
            truncate_text(code.snippet.trim(), 16)
        )
    })
}

fn description(code: &CodeAnchor) -> String {
    if code.start != code.end {
        return format!("L{}–{}", code.start, code.end);
    }
    match columns(code) {
        Some(detail) => format!("L{} · {detail}", code.start),
        None => format!("L{}", code.start),
    }
}

impl HeronApp {
    fn confirmed_link(&self, link: &Link) -> bool {
        link.role == Role::Implements
            && link.review == Review::Confirmed
            && !self.stale_parameter(&link.id)
            && self.editor.as_ref().is_some_and(|editor| {
                !editor.dirty()
                    && self
                        .snapshot_ui
                        .checkpoint_source(&link.id, &link.code.path, editor.file_hash())
                        .is_none()
            })
    }

    fn editable_link(&self, link: &Link) -> bool {
        self.selected_link.as_ref() == Some(&link.id)
            && self.confirmed_link(link)
            && self.located_wire(&link.id)
    }

    pub(in crate::app::reading_pair) fn editable_wire(&self, link: &Link) -> bool {
        self.editable_link(link) && self.parameter_mark(&link.id).is_none()
    }

    pub(super) fn redirect_access(&self, id: &str) -> RedirectAccess {
        if !self.wire_ready() {
            return RedirectAccess::Blocked;
        }
        self.wire_access(id)
    }

    pub(super) fn wire_access(&self, id: &str) -> RedirectAccess {
        if self.paper_box_active() {
            return RedirectAccess::Blocked;
        }
        self.check_wire_access(id, None)
    }

    pub(super) fn preview_port_access(
        &self,
        id: &str,
        cache: &RefCell<Option<PreviewAccess>>,
    ) -> RedirectAccess {
        let Some(anchors) = self.reading_pair.as_ref().map(|pair| &pair.anchors) else {
            return RedirectAccess::Blocked;
        };
        if anchors.blocks.drag.is_none()
            || anchors.blocks.pending.is_some()
            || anchors.blocks.operation.is_some()
            || anchors.draft.is_some()
            || anchors.paper_queue.is_some()
            || anchors.adjustment.is_some()
            || self.margin_write_pending()
        {
            return RedirectAccess::Blocked;
        }
        self.check_wire_access(id, Some(cache))
    }

    fn check_wire_access(
        &self,
        id: &str,
        preview: Option<&RefCell<Option<PreviewAccess>>>,
    ) -> RedirectAccess {
        let (Some(pair), Some(session), Some(document)) =
            (&self.reading_pair, &self.session, &self.document)
        else {
            return RedirectAccess::Blocked;
        };
        if document.pdf.as_ref().is_none_or(|pdf| {
            pair.anchors.cache_key != Some((session.state().registry_revision, pdf.current_page))
        }) || self.editor_error.is_some()
            || self.editor_marked_range.is_some()
            || self.has_parked_source_drafts()
            || self.editing_paper_note()
            || self.research_copy_open()
            || self.pair_menu_open()
        {
            return RedirectAccess::Blocked;
        }
        let Some(editor) = self.editor.as_ref().filter(|editor| !editor.dirty()) else {
            return RedirectAccess::Blocked;
        };
        let revision = (
            session.generation(),
            session.state().registry_revision,
            editor.revision(),
            document
                .pdf
                .as_ref()
                .map(|pdf| pdf.current_page)
                .unwrap_or(usize::MAX),
        );
        if let Some(cache) = preview {
            if let Some(saved) = cache.borrow().as_ref() {
                if saved.revision == revision && saved.link == id {
                    return saved.access;
                }
            }
        }
        let access = self.classify_wire(id, &document.path);
        if let Some(cache) = preview {
            cache.replace(Some(PreviewAccess {
                link: id.to_owned(),
                revision,
                access,
            }));
        }
        access
    }

    fn classify_wire(&self, id: &str, path: &str) -> RedirectAccess {
        let Some((_, link, _)) = self.page_links().find(|(_, link, _)| {
            link.id == id
                && path == link.theory.path
                && self.confirmed_link(link)
                && !self.snapshot_ui.checkpoint_blocks(id)
                && self.parameter_mark(id).is_none()
                && self.cached_code_match(id, &link.code)
        }) else {
            return RedirectAccess::Blocked;
        };
        if self.wire_has_content(link) {
            RedirectAccess::SelectOnly
        } else {
            RedirectAccess::Editable
        }
    }

    #[allow(dead_code)]
    pub(in crate::app) fn selected_wire_has_content(&self) -> bool {
        self.page_links()
            .find(|(_, link, _)| self.selected_link.as_deref() == Some(link.id.as_str()))
            .is_some_and(|(_, link, _)| self.wire_has_content(link))
    }

    /// 端点 id → 代码锚点：代码块看块本身，跨区连线看它自己记录的锚点。
    pub(super) fn endpoint_code_anchor(&self, id: &str) -> Option<&CodeAnchor> {
        let file = &self.session.as_ref()?.registry().file;
        file.code_blocks
            .iter()
            .find(|block| block.id == id)
            .map(|block| &block.code)
            .or_else(|| {
                file.links
                    .iter()
                    .find(|link| link.id == id)
                    .map(|link| &link.code)
            })
    }

    /// 连线的创建时间：连线和框间关联两本账都要查。
    pub(super) fn wire_created_at(&self, id: &str) -> Option<&str> {
        let file = &self.session.as_ref()?.registry().file;
        file.links
            .iter()
            .find(|link| link.id == id)
            .map(|link| link.created_at.as_str())
            .or_else(|| {
                file.frame_links
                    .iter()
                    .find(|link| link.id == id)
                    .map(|link| link.created_at.as_str())
            })
    }

    fn wire_has_content(&self, link: &Link) -> bool {
        if !link.note.is_empty() {
            return true;
        }
        let Some(session) = &self.session else {
            return true;
        };
        let position = format!("link-note:{}", link.id);
        let pdf_position = format!("pdf-{position}");
        session
            .margin_positions()
            .iter()
            .any(|item| item.note_key == position || item.note_key == pdf_position)
            || session
                .registry()
                .file
                .evidence
                .iter()
                .any(|item| item.link_id.as_ref() == Some(&link.id))
    }

    pub(in crate::app::reading_pair) fn choose_wire_command(
        &mut self,
        replace: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.paper_box_active()
            || self.research_copy_open()
            || self.editing_paper_note()
            || self.pair_menu_open()
        {
            return;
        }
        let Some((id, protected)) = self
            .page_links()
            .find(|(_, link, _)| self.editable_wire(link))
            .map(|(_, link, _)| (link.id.clone(), self.wire_has_content(link)))
        else {
            return;
        };
        self.close_inline_actions(window, cx);
        window.focus(&self.root_focus, cx);
        if protected && replace {
            self.status = Status {
                tone: Tone::Warn,
                message: "这条线有批注、位置或证据，请先保留到原文并断开".into(),
            };
        } else if !replace && !protected {
            self.start_block_change(Action::Disconnect(&id, false), cx);
        } else if let Some(pair) = &mut self.reading_pair {
            pair.anchors.blocks.operation = Some(if replace {
                Operation::Replace(id)
            } else {
                Operation::Transfer(id)
            });
        }
        cx.notify();
    }

    fn transfer_and_disconnect(&mut self, request: Option<&Arc<Unpair>>, cx: &mut Context<Self>) {
        let Some(blocks) = self
            .reading_pair
            .as_mut()
            .map(|pair| &mut pair.anchors.blocks)
        else {
            return;
        };
        match (&blocks.operation, request) {
            (Some(Operation::Unpair(current)), Some(pending)) if Arc::ptr_eq(current, pending) => {
                blocks.operation = None;
                self.start_block_change(Action::Unpair(pending.clone(), true), cx);
            }
            (Some(Operation::Transfer(id)), None) => {
                let id = id.clone();
                blocks.operation = None;
                if self.selected_link.as_ref() == Some(&id) {
                    self.start_block_change(Action::Disconnect(&id, true), cx);
                }
            }
            _ => return,
        }
        cx.notify();
    }

    pub(in crate::app::reading_pair::anchors) fn wire_command_prompt(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let operation = self
            .reading_pair
            .as_ref()?
            .anchors
            .blocks
            .operation
            .as_ref()?;
        let cancel = toolbar_button(
            "取消",
            "desk-wire-cancel",
            |app, cx| {
                app.cancel_paper_box(cx);
            },
            cx,
        );
        let row = div().flex().items_center().gap_1().min_w(px(0.));
        let row = match operation {
            Operation::Replace(id) => {
                let (_, link, _) = self.page_links().find(|(_, link, _)| &link.id == id)?;
                row.child(cancel)
                    .child(div().min_w(px(0.)).truncate().child(format!(
                        "改接 {} · 点论文块换原文，点代码块换源码 · Esc 取消",
                        description(&link.code)
                    )))
            }
            Operation::PortConnect(_, _) => row.child(cancel).child(
                div()
                    .min_w(px(0.))
                    .truncate()
                    .child("从此连线 · 点对侧框或圆点完成 · Esc 取消"),
            ),
            Operation::FrameRewire { .. } => row.child(cancel).child(
                div()
                    .min_w(px(0.))
                    .truncate()
                    .child("改接框间关联 · 点击另一个框或圆点 · Esc 取消"),
            ),
            Operation::Transfer(_) | Operation::Unpair(_) => {
                let pending = match operation {
                    Operation::Unpair(request) => Some(request.clone()),
                    _ => None,
                };
                let label = if pending.is_some() {
                    "保留到原文并解除配对"
                } else {
                    "保留到原文并断开"
                };
                row.child(toolbar_button(
                    label,
                    "desk-wire-transfer",
                    move |app, cx| app.transfer_and_disconnect(pending.as_ref(), cx),
                    cx,
                ))
                .child(cancel)
                .child(
                    div()
                        .min_w(px(0.))
                        .truncate()
                        .child("把批注、位置和证据转存到原文块，保留两端"),
                )
            }
        };
        Some(row.into_any_element())
    }

    pub(in crate::app::reading_pair::anchors) fn frame_rewire_pending(
        &self,
    ) -> Option<(String, FrameEnd)> {
        let blocks = &self.reading_pair.as_ref()?.anchors.blocks;
        match blocks.operation.as_ref()? {
            Operation::FrameRewire { id, end }
                if self.selected_frame_link.as_deref() == Some(id) =>
            {
                Some((id.clone(), *end))
            }
            _ => None,
        }
    }

    pub(in crate::app::reading_pair::anchors) fn clear_frame_rewire_pending(&mut self) {
        if let Some(blocks) = self
            .reading_pair
            .as_mut()
            .map(|pair| &mut pair.anchors.blocks)
        {
            if matches!(blocks.operation, Some(Operation::FrameRewire { .. })) {
                blocks.operation = None;
            }
        }
    }

    pub(super) fn replacing_wire(&self) -> Option<&str> {
        match self
            .reading_pair
            .as_ref()?
            .anchors
            .blocks
            .operation
            .as_ref()?
        {
            Operation::Replace(id) if self.selected_link.as_ref() == Some(id) => Some(id),
            _ => None,
        }
    }

    pub(super) fn replace_wire_endpoint(
        &mut self,
        endpoint: &ports::Endpoint,
        key: &ports::PortKey,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.replacing_wire().map(str::to_owned) else {
            return;
        };
        self.clear_paper_box();
        self.rewire_endpoint(&id, endpoint, key, cx);
    }

    pub(super) fn rewire_endpoint(
        &mut self,
        id: &str,
        endpoint: &ports::Endpoint,
        key: &ports::PortKey,
        cx: &mut Context<Self>,
    ) {
        let Some(link) = self.session.as_ref().and_then(|session| {
            session
                .registry()
                .file
                .links
                .iter()
                .find(|link| link.id == id)
                .cloned()
        }) else {
            return;
        };
        let same_frame = self.session.as_ref().is_some_and(|session| {
            ports::link_port_key(&session.registry().file, &link, key.paper()).frame == key.frame
        });
        let access = self.wire_access(id);
        if access == RedirectAccess::Blocked || (!same_frame && access != RedirectAccess::Editable)
        {
            self.status = Status {
                tone: Tone::Warn,
                message: "无法改接 · 请检查草稿、参数配对或研究断点".into(),
            };
            cx.notify();
            return;
        }
        let (paper_port, code_port) = self
            .session
            .as_ref()
            .and_then(|session| session.registry().file.port_binding(id))
            .map_or((None, None), |binding| {
                (binding.paper_port.clone(), binding.code_port.clone())
            });
        if same_frame {
            let (paper_port, code_port) = if key.paper() {
                (key.port.clone(), code_port)
            } else {
                (paper_port, key.port.clone())
            };
            if let Some(pair) = &mut self.reading_pair {
                pair.anchors.blocks.operation = None;
            }
            self.set_link_port_binding(id, paper_port, code_port, "已改接连线点 · 可撤销", cx);
            return;
        }
        let (paper_port, code_port) = if key.paper() {
            (key.port.clone(), code_port)
        } else {
            (paper_port, key.port.clone())
        };
        let target = if endpoint.paper {
            BlockTarget::Paper(&endpoint.id)
        } else {
            BlockTarget::Code(&endpoint.id)
        };
        if let Some(pair) = &mut self.reading_pair {
            pair.anchors.blocks.operation = None;
        }
        self.start_block_change(Action::Rewire(id, target, paper_port, code_port), cx);
    }
}
