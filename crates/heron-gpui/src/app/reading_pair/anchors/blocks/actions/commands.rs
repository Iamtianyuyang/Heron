use super::super::commands::RedirectAccess;
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Item {
    SavePaper,
    Ask,
    Connect,
    Parameter,
    Cancel,
    SaveCode,
    Copy,
    Sticky,
    Note,
    Direction,
    Exit(Option<Side>),
    Cycle {
        current: usize,
        count: usize,
        next: usize,
    },
    Replace,
    Disconnect,
    FrameRewireFrom,
    FrameRewireTo,
    FrameDisconnect,
    Unpair,
    Deselect,
    RemoveCode,
    AddPort,
    NestChild,
    PortConnect,
    PortRewire,
    PortAuto,
    PortDelete,
    StickyEdit,
    StickyDelete,
}

impl Item {
    pub(super) fn dangerous(self) -> bool {
        matches!(
            self,
            Self::Disconnect
                | Self::FrameDisconnect
                | Self::Unpair
                | Self::RemoveCode
                | Self::PortDelete
                | Self::StickyDelete
        )
    }

    pub(super) fn group_danger_last(items: Vec<Self>) -> Vec<Self> {
        let mut safe = Vec::new();
        let mut danger = Vec::new();
        for item in items {
            if item.dangerous() {
                danger.push(item);
            } else {
                safe.push(item);
            }
        }
        safe.extend(danger);
        safe
    }

    pub(super) fn control(self) -> (SharedString, &'static str) {
        let (label, selector) = match self {
            Self::Ask => ("问 AI", "desk-inline-ask"),
            Self::SavePaper => ("保留为块", "desk-paper-block"),
            Self::Connect => ("关联代码", "desk-connect"),
            Self::Parameter => ("绑定参数", "desk-parameter"),
            Self::Cancel => ("取消", "desk-cancel"),
            Self::SaveCode => ("建代码块", "desk-inline-save-code"),
            Self::Copy => ("复制", "desk-inline-copy"),
            Self::Sticky => ("写便签", "desk-inline-sticky"),
            Self::Note => ("批注", "desk-inline-note"),
            Self::Direction => ("出线方向", "desk-inline-direction"),
            Self::Exit(None) => ("自动", "desk-inline-exit-auto"),
            Self::Exit(Some(Side::Top)) => ("上方", "desk-inline-exit-top"),
            Self::Exit(Some(Side::Bottom)) => ("下方", "desk-inline-exit-bottom"),
            Self::Exit(Some(Side::Left)) => ("左侧", "desk-inline-exit-left"),
            Self::Exit(Some(Side::Right)) => ("右侧", "desk-inline-exit-right"),
            Self::Cycle { current, count, .. } => {
                return (
                    format!("切换关联 {current}/{count}").into(),
                    "desk-inline-cycle",
                );
            }
            Self::Replace => ("改接", "desk-inline-replace"),
            Self::Disconnect => ("断开当前线", "desk-inline-disconnect"),
            Self::FrameRewireFrom => ("改接起点", "desk-frame-rewire-from"),
            Self::FrameRewireTo => ("改接终点", "desk-frame-rewire-to"),
            Self::FrameDisconnect => ("断开框间关联", "desk-frame-disconnect"),
            Self::Unpair => ("解除配对", "desk-inline-unpair"),
            Self::Deselect => ("取消选中", "desk-inline-deselect"),
            Self::RemoveCode => ("移除代码块", "desk-inline-remove-code"),
            Self::AddPort => ("添加连线点", "desk-inline-add-port"),
            Self::NestChild => ("在框内新建子框", "desk-inline-nest-child"),
            Self::PortConnect => ("从此连线", "desk-port-connect"),
            Self::PortRewire => ("改接当前线", "desk-port-rewire"),
            Self::PortAuto => ("恢复自动", "desk-port-auto"),
            Self::PortDelete => ("删除连线点", "desk-port-delete"),
            Self::StickyEdit => ("编辑便签", "desk-inline-sticky-edit"),
            Self::StickyDelete => ("删除便签", "desk-inline-sticky-delete"),
        };
        (label.into(), selector)
    }
}

impl HeronApp {
    pub(super) fn inline_items(&self, target: Target, stamp: &Stamp) -> Vec<Item> {
        use Item::*;

        let items = match target {
            Target::Draft => vec![SavePaper, Connect, Parameter, Cancel, Ask],
            Target::FrameWire => {
                if stamp.frame_link.is_some() {
                    vec![FrameRewireFrom, FrameRewireTo, FrameDisconnect, Deselect]
                } else {
                    Vec::new()
                }
            }
            Target::Blank => vec![Sticky],
            Target::Direction => vec![
                Exit(None),
                Exit(Some(Side::Top)),
                Exit(Some(Side::Bottom)),
                Exit(Some(Side::Left)),
                Exit(Some(Side::Right)),
            ],
            Target::Selection => {
                let mut items = Vec::new();
                if stamp.draft.is_some() {
                    items.push(Connect);
                } else {
                    if !stamp.dirty && self.editor_error.is_none() {
                        items.push(SaveCode);
                    }
                    items.push(Sticky);
                }
                if stamp.selection.start != stamp.selection.end {
                    items.push(Ask);
                }
                items.push(Copy);
                if stamp.selection.start != stamp.selection.end {
                    items.push(Deselect);
                }
                items
            }
            Target::Code if stamp.code.is_some() => {
                let mut items = vec![Ask, Sticky, AddPort, Deselect];
                if self.selected_code_block_delete_ready() {
                    items.push(RemoveCode);
                }
                items
            }
            Target::Sticky => {
                if stamp.sticky.is_some() {
                    vec![StickyEdit, StickyDelete]
                } else {
                    Vec::new()
                }
            }
            Target::Paper | Target::Code | Target::Wire { .. } => {
                let mut items = Vec::new();
                let selected = if matches!(target, Target::Wire { .. }) {
                    self.page_links()
                        .map(|(_, link, _)| link)
                        .find(|link| stamp.link.as_ref() == Some(&link.id))
                } else {
                    self.page_links().map(|(_, link, _)| link).find(|link| {
                        stamp.link.as_ref() == Some(&link.id) && stamp.region == link.region_id
                    })
                };
                if let Some(link) = selected {
                    let cycle = if matches!(target, Target::Wire { .. }) {
                        self.visible_wire_cycle(link, target.paper())
                            .or_else(|| self.visible_wire_cycle(link, !target.paper()))
                    } else {
                        self.visible_wire_cycle(link, target.paper())
                    };
                    if let Some(cycle) = cycle {
                        items.push(cycle);
                    }
                }
                if !matches!(target, Target::Wire { .. }) {
                    items.push(Sticky);
                }
                if matches!(target, Target::Paper | Target::Code) {
                    items.push(AddPort);
                }
                if target == Target::Paper && stamp.region.is_some() {
                    items.push(NestChild);
                    items.push(Ask);
                }
                if let Some(link) = selected {
                    items.push(Note);
                    if target == Target::Paper && self.parameter_mark(&link.id).is_none() {
                        items.push(Direction);
                    }
                    if self.editable_wire(link) && self.inspector_failure().is_none() {
                        match self.wire_access(&link.id) {
                            RedirectAccess::Editable => items.extend([Replace, Disconnect]),
                            RedirectAccess::SelectOnly => items.push(Disconnect),
                            RedirectAccess::Blocked => {}
                        }
                    } else if self.unpair_request(link).is_some() {
                        items.push(Unpair);
                    }
                } else if target == Target::Paper && stamp.link.is_none() {
                    items.extend([Note, Direction]);
                }
                items.push(Deselect);
                items
            }
            Target::Port { .. } => {
                if stamp
                    .port
                    .as_ref()
                    .is_some_and(|selection| selection.key.port.is_some())
                {
                    let mut items = vec![PortConnect];
                    let bound_once = stamp.link.is_some()
                        || stamp
                            .port
                            .as_ref()
                            .is_some_and(|selection| self.port_bound_links(selection).len() == 1);
                    if bound_once {
                        items.push(PortRewire);
                    }
                    items.extend([PortAuto, PortDelete]);
                    items
                } else {
                    Vec::new()
                }
            }
        };
        Item::group_danger_last(items)
    }

    pub(super) fn run_inline_action(
        &mut self,
        menu: &Arc<Menu>,
        item: Item,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .inline_actions()
            .is_some_and(|current| Arc::ptr_eq(menu, current))
        {
            return;
        }
        self.close_inline_actions(window, cx);
        if !menu.current(self) || !self.inline_items(menu.target, &menu.stamp).contains(&item) {
            return;
        }
        match item {
            Item::Ask => self.open_selection_assistant(cx),
            Item::SavePaper => self.save_pdf_block(cx),
            Item::Connect => self.connect_paper_box(cx),
            Item::Parameter => self.begin_parameter(cx),
            Item::Cancel => {
                self.cancel_paper_box(cx);
            }
            Item::SaveCode => self.save_code_block(cx),
            Item::Copy => {
                let selection = menu.stamp.selection;
                if selection.start != selection.end {
                    self.copy_editor(cx);
                } else if let Some(line) = self
                    .editor
                    .as_ref()
                    .and_then(|editor| editor.line_text(selection.start.line))
                {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(line));
                }
            }
            Item::Sticky => {
                let position = if menu.frame.contains(&menu.position)
                    || (!menu.target.paper()
                        && menu.position.x >= menu.stamp.viewport.left() + px(EDITOR_GUTTER_WIDTH))
                {
                    menu.position
                } else {
                    menu.frame.center()
                };
                self.open_sticky_at(position, window, cx);
            }
            Item::Note => self.edit_selected_paper_note(window, cx),
            Item::Direction => self.show_inline_actions(
                Target::Direction,
                menu.frame,
                menu.position,
                menu.context,
                cx,
            ),
            Item::Exit(side) => {
                if let Some(id) = &menu.stamp.region {
                    if let Some(side) = side {
                        self.desk.paper_exits.insert(id.clone(), side);
                    } else {
                        self.desk.paper_exits.remove(id);
                    }
                    cx.notify();
                }
            }
            Item::Cycle { next, .. } => {
                let Some(id) = self
                    .session
                    .as_ref()
                    .and_then(|session| session.registry().file.links.get(next))
                    .map(|link| link.id.clone())
                else {
                    return;
                };
                if self.select_link_in_memory(&id, cx) {
                    self.queue_current_reading_selection(cx);
                    self.show_inline_actions(
                        menu.target,
                        menu.frame,
                        menu.position,
                        menu.context,
                        cx,
                    );
                }
            }
            Item::Replace | Item::Disconnect => {
                self.choose_wire_command(item == Item::Replace, window, cx)
            }
            Item::FrameRewireFrom | Item::FrameRewireTo => {
                let Some(id) = menu.stamp.frame_link.clone() else {
                    return;
                };
                let end = if item == Item::FrameRewireFrom {
                    FrameEnd::From
                } else {
                    FrameEnd::To
                };
                if let Some(blocks) = self
                    .reading_pair
                    .as_mut()
                    .map(|pair| &mut pair.anchors.blocks)
                {
                    blocks.operation =
                        Some(super::super::commands::Operation::FrameRewire { id, end });
                }
                self.status = Status {
                    tone: Tone::Info,
                    message: "改接框间关联 · 点击另一个框或圆点 · Esc 取消".into(),
                };
                cx.notify();
            }
            Item::FrameDisconnect => {
                if let Some(id) = menu.stamp.frame_link.clone() {
                    self.remove_frame_link_action(&id, cx);
                }
            }
            Item::Unpair => {
                let request = self
                    .page_links()
                    .find_map(|(_, link, _)| self.unpair_request(link));
                if let Some(request) = request {
                    self.choose_unpair(&request, window, cx);
                }
            }
            Item::Deselect => self.deselect_inline(menu, window, cx),
            Item::RemoveCode => {
                if let Some(id) = &menu.stamp.code {
                    self.remove_desk_code_block(id, cx);
                }
            }
            Item::AddPort => {
                let paper = menu.target == Target::Paper;
                let endpoint_id = if paper {
                    menu.stamp.region.clone()
                } else {
                    menu.stamp.code.clone().or_else(|| menu.stamp.link.clone())
                };
                let bounds = endpoint_id.as_deref().and_then(|id| {
                    if paper {
                        let layout = self.reading_pair.as_ref()?.anchors.layout.get()?;
                        self.page_frames()
                            .find_map(|(area, region, _)| (region == id).then(|| layout.area(area)))
                    } else {
                        let file = &self.session.as_ref()?.registry().file;
                        let anchor = file
                            .code_blocks
                            .iter()
                            .find(|block| block.id == id)
                            .map(|block| &block.code)
                            .or_else(|| {
                                file.links
                                    .iter()
                                    .find(|link| link.id == id)
                                    .map(|link| &link.code)
                            })?;
                        self.visible_code_bounds(anchor)
                    }
                });
                if let (Some(endpoint_id), Some(bounds)) = (endpoint_id, bounds) {
                    self.add_custom_port_at(endpoint_id, paper, bounds, menu.position, cx);
                }
            }
            Item::NestChild => self.begin_nested_draft(cx),
            Item::PortConnect => {
                if let Some(selection) = menu.stamp.port.clone() {
                    self.start_custom_port_connect(selection, menu.stamp.clone(), cx);
                }
            }
            Item::PortRewire => {
                if let Some(selection) = menu.stamp.port.clone() {
                    self.rewire_to_port(&selection, cx);
                }
            }
            Item::PortAuto => {
                if let Some(selection) = menu.stamp.port.clone() {
                    self.restore_port_auto(&selection, cx);
                }
            }
            Item::PortDelete => {
                if let Some(selection) = menu.stamp.port.clone() {
                    self.remove_custom_port(&selection, cx);
                }
            }
            Item::StickyEdit => {
                if let Some(sticky) = &menu.stamp.sticky {
                    sticky.edit(self, window, cx);
                }
            }
            Item::StickyDelete => {
                if let Some(sticky) = &menu.stamp.sticky {
                    sticky.delete(self, window, cx);
                }
            }
        }
    }

    fn visible_wire_cycle(&self, selected: &Link, paper: bool) -> Option<Item> {
        let anchors = &self.reading_pair.as_ref()?.anchors;
        if paper {
            selected.region_id.as_deref()?;
        }
        let file = &self.session.as_ref()?.registry().file;
        if anchors.blocks.shared_count_link(file, selected, paper) < 2 {
            return None;
        }
        let selected_key = ports::link_port_key(file, selected, paper);
        let layout = anchors.layout.get()?;
        let editor = self.editor.as_ref().filter(|editor| !editor.dirty())?;
        let mut visible = Vec::new();
        let mut active = None;
        for (index, area, link, _) in self.indexed_page_links() {
            if ports::link_port_key(file, link, paper) != selected_key
                || !layout.area(area).intersects(&layout.visible)
                || self.snapshot_ui.checkpoint_blocks(&link.id)
                || self.stale_parameter(&link.id)
                || self.parameter_mark(&link.id).is_some()
                || self.showing_copy_edit(&link.id)
                || self
                    .snapshot_ui
                    .checkpoint_source(&link.id, &link.code.path, editor.file_hash())
                    .is_some()
                || self.visible_code_bounds(&link.code).is_none()
                || !self.cached_code_match(&link.id, &link.code)
            {
                continue;
            }
            if link.id == selected.id {
                active = Some(visible.len());
            }
            visible.push(index);
        }
        let current = active? + 1;
        let count = visible.len();
        (count > 1).then(|| Item::Cycle {
            current,
            count,
            next: visible[current % count],
        })
    }

    pub(in crate::app) fn clear_block_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let had_selection = self.selected_region.is_some()
            || self.selected_link.is_some()
            || self.selected_frame_link.is_some()
            || self.selected_code_id().is_some();
        if !had_selection {
            return false;
        }
        if self.guard_paper_queue(cx)
            || self.guard_parked_source_drafts(cx)
            || self.guard_dirty_inspector("取消选中")
            || self.guard_dirty_canvas_note("取消选中")
        {
            return false;
        }
        self.select_code_block(None);
        self.selected_region = None;
        self.selected_link = None;
        self.selected_frame_link = None;
        self.refresh_highlight();
        self.refresh_excerpt();
        self.sync_pdf_selection(cx);
        self.queue_current_reading_selection(cx);
        true
    }

    fn deselect_inline(&mut self, menu: &Menu, window: &mut Window, cx: &mut Context<Self>) {
        if menu.target == Target::Selection {
            if let Some(editor) = &mut self.editor {
                let _ = editor.set_selection(TextRange::cursor(menu.stamp.selection.end));
                self.editor_anchor = None;
                window.notify_text_selection_changed(&self.editor_focus);
            }
        } else {
            self.clear_block_selection(cx);
        }
        cx.notify();
    }
}
