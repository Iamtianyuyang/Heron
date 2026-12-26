use super::*;
use crate::app::reading_pair::notes::stickies::StickyContext;

mod commands;
#[cfg(test)]
mod tests;
mod view;

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Draft,
    Paper,
    Direction,
    Blank,
    Selection,
    Code,
    Port { paper: bool },
    Wire { paper: bool },
    FrameWire,
    Sticky,
}

impl Target {
    fn paper(self) -> bool {
        matches!(
            self,
            Self::Draft
                | Self::Paper
                | Self::Direction
                | Self::Blank
                | Self::Port { paper: true }
                | Self::Wire { paper: true }
                | Self::FrameWire
        )
    }

    fn uses_editor_focus(self) -> bool {
        matches!(
            self,
            Self::Selection | Self::Code | Self::Wire { paper: false }
        )
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct Stamp {
    session: u64,
    registry: u64,
    paper: u64,
    page: usize,
    source: String,
    revision: u64,
    dirty: bool,
    selection: TextRange,
    draft: Option<Draft>,
    region: Option<String>,
    link: Option<String>,
    frame_link: Option<String>,
    code: Option<String>,
    source_link: Option<String>,
    port: Option<ports::CustomPortSelection>,
    viewport: Bounds<Pixels>,
    offset: Point<Pixels>,
    sticky: Option<StickyContext>,
}

impl Stamp {
    pub(super) fn port(app: &HeronApp, paper: bool) -> Option<Self> {
        Self::read(app, Target::Port { paper })
    }

    pub(super) fn port_current(&self, app: &HeronApp, paper: bool) -> bool {
        Self::read_inner(app, Target::Port { paper }, true).as_ref() == Some(self)
    }

    fn read(app: &HeronApp, target: Target) -> Option<Self> {
        Self::read_inner(app, target, false)
    }

    fn read_inner(app: &HeronApp, target: Target, allow_busy: bool) -> Option<Self> {
        let session = app.session.as_ref()?;
        let pdf = app.document.as_ref()?.pdf.as_ref()?;
        let blocks_busy = app
            .reading_pair
            .as_ref()
            .is_some_and(|pair| pair.anchors.blocks.busy());
        if app.center_view != CenterView::Document
            || app.search_open
            || app.project_prompt_open
            || app.shell_menu_open()
            || app.editing_paper_note()
            || app.research_copy_open()
            || app.pair_menu_open()
            || app.choosing_stroke()
            || app.confirming_file_reload()
            || app.editor_marked_range.is_some()
            || app.picking_parameter()
            || app.paper_gesture_active()
            || (!allow_busy && blocks_busy)
            || app
                .reading_pair
                .as_ref()
                .is_some_and(|pair| pair.anchors.adjustment.is_some())
        {
            return None;
        }
        let pair = app.reading_pair.as_ref();
        let editor = app.editor.as_ref();
        if target == Target::Sticky {
            let sticky = app.selected_sticky_context()?;
            return Some(Self {
                session: session.generation(),
                registry: session.state().registry_revision,
                paper: app.pdf_generation,
                page: pdf.current_page,
                source: pair.map(|pair| pair.path.clone()).unwrap_or_default(),
                revision: editor.map(EditorDocument::revision).unwrap_or(0),
                dirty: editor.is_some_and(EditorDocument::dirty),
                selection: editor
                    .map(EditorDocument::selection)
                    .unwrap_or_else(|| TextRange::cursor(Position::default())),
                draft: None,
                region: None,
                link: None,
                frame_link: None,
                code: None,
                source_link: None,
                port: None,
                viewport: sticky.viewport(),
                offset: point(px(0.), px(0.)),
                sticky: Some(sticky),
            });
        }
        let pair = pair?;
        let editor = editor?;
        let (viewport, offset) = if matches!(target, Target::Wire { .. }) {
            let layout = pair.anchors.layout.get()?;
            let editor = app.editor_scroll.bounds();
            let viewport = Bounds::from_corners(
                point(
                    layout.visible.left().min(editor.left()),
                    layout.visible.top().min(editor.top()),
                ),
                point(
                    layout.visible.right().max(editor.right()),
                    layout.visible.bottom().max(editor.bottom()),
                ),
            );
            (viewport, point(px(0.), px(0.)))
        } else if target.paper() {
            let layout = pair.anchors.layout.get()?;
            (layout.visible, layout.page.origin)
        } else {
            (app.editor_scroll.bounds(), app.editor_scroll.offset())
        };
        Some(Self {
            session: session.generation(),
            registry: session.state().registry_revision,
            paper: app.pdf_generation,
            page: pdf.current_page,
            source: pair.path.clone(),
            revision: editor.revision(),
            dirty: editor.dirty(),
            selection: editor.selection(),
            draft: pair.anchors.draft,
            region: app.selected_region.clone(),
            link: app.selected_link.clone(),
            frame_link: app.selected_frame_link.clone(),
            code: pair.anchors.blocks.selected_code.clone(),
            source_link: app.selected_source_code_link_id().map(str::to_owned),
            port: matches!(target, Target::Port { .. })
                .then(|| pair.anchors.blocks.selected_custom_port.clone())
                .flatten(),
            viewport,
            offset,
            sticky: None,
        })
    }
}

pub(super) struct Menu {
    target: Target,
    stamp: Stamp,
    frame: Bounds<Pixels>,
    position: Point<Pixels>,
    context: bool,
    items: Vec<commands::Item>,
    focuses: Vec<FocusHandle>,
    color_focuses: Vec<FocusHandle>,
    return_focus: FocusHandle,
}

pub(super) const COLOR_CHOICE_COUNT: usize = 9;

impl Menu {
    fn current(&self, app: &HeronApp) -> bool {
        if self.target == Target::FrameWire {
            // 改线色会推进 registry_revision：忽略它，只按选中与文档身份判断卡片是否仍在目标上。
            let Some(mut current) = Stamp::read(app, self.target) else {
                return false;
            };
            current.registry = self.stamp.registry;
            return current == self.stamp;
        }
        Stamp::read(app, self.target).as_ref() == Some(&self.stamp)
    }

    pub(super) fn focus(&self, index: usize) -> Option<&FocusHandle> {
        self.focuses.get(index)
    }

    pub(super) fn color_focus(&self, index: usize) -> Option<&FocusHandle> {
        self.color_focuses.get(index)
    }

    fn has_focus(&self, focus: &FocusHandle) -> bool {
        self.color_focuses.iter().any(|h| h == focus) || self.focuses.iter().any(|h| h == focus)
    }

    fn all_focuses(&self) -> Vec<FocusHandle> {
        self.color_focuses
            .iter()
            .chain(self.focuses.iter())
            .cloned()
            .collect()
    }

    #[allow(dead_code)]
    pub(super) fn return_focus(&self) -> &FocusHandle {
        &self.return_focus
    }
}

impl HeronApp {
    #[allow(clippy::arc_with_non_send_sync)]
    pub(super) fn refresh_frame_wire_card(&mut self, cx: &mut Context<Self>) {
        let updated = {
            let Some(pair) = self.reading_pair.as_ref() else {
                return;
            };
            let Some(menu) = &pair.anchors.blocks.actions else {
                return;
            };
            if menu.target != Target::FrameWire {
                return;
            }
            let stamp = Stamp::read(self, Target::FrameWire).unwrap_or_else(|| menu.stamp.clone());
            Menu {
                target: menu.target,
                stamp,
                frame: menu.frame,
                position: menu.position,
                context: menu.context,
                items: menu.items.clone(),
                focuses: menu.focuses.clone(),
                color_focuses: menu.color_focuses.clone(),
                return_focus: menu.return_focus.clone(),
            }
        };
        if let Some(pair) = self.reading_pair.as_mut() {
            pair.anchors.blocks.actions = Some(Arc::new(updated));
        }
        cx.notify();
    }
}

impl HeronApp {
    fn inline_actions(&self) -> Option<&Arc<Menu>> {
        self.reading_pair.as_ref()?.anchors.blocks.actions.as_ref()
    }

    pub(in crate::app) fn inline_actions_open(&self) -> bool {
        self.inline_actions().is_some()
    }

    pub(in crate::app) fn inline_actions_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        self.inline_actions().is_some_and(|menu| {
            window
                .focused(cx)
                .is_some_and(|focused| menu.has_focus(&focused))
        })
    }

    pub(in crate::app::reading_pair::anchors) fn draft_shortcuts(&self) -> Option<&'static str> {
        let menu = self.inline_actions()?;
        if !menu.items.contains(&commands::Item::Connect) || !menu.current(self) {
            return None;
        }
        Some(if menu.target == Target::Draft {
            "Enter 保留 · Esc 取消"
        } else {
            "Esc 取消框选"
        })
    }

    pub(in crate::app) fn close_inline_actions(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self
            .reading_pair
            .as_mut()
            .and_then(|pair| pair.anchors.blocks.actions.take())
        else {
            return;
        };
        let focused = window.focused(cx);
        let inside = focused.as_ref().is_some_and(|focus| menu.has_focus(focus));
        if inside || focused.is_none() {
            window.focus(&menu.return_focus, cx);
        }
        cx.notify();
    }

    pub(in crate::app) fn inline_actions_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.inline_actions_open() {
            return;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        if key == "escape" {
            let cancel_draft = self
                .inline_actions()
                .is_some_and(|menu| menu.target == Target::Draft)
                && self.paper_draft_ready();
            self.close_inline_actions(window, cx);
            if cancel_draft {
                self.cancel_paper_box(cx);
            }
            cx.stop_propagation();
            return;
        }
        if key == "tab" && !modifiers.control && !modifiers.platform && !modifiers.alt {
            if let Some(menu) = self.inline_actions() {
                let handles = menu.all_focuses();
                let count = handles.len();
                if count > 0 {
                    let focused = window.focused(cx);
                    let current = focused
                        .as_ref()
                        .and_then(|focus| handles.iter().position(|handle| handle == focus));
                    let next = match (current, modifiers.shift) {
                        (Some(index), false) => (index + 1) % count,
                        (Some(index), true) => (index + count - 1) % count,
                        (None, false) => 0,
                        (None, true) => count - 1,
                    };
                    window.focus(&handles[next], cx);
                }
            }
            cx.stop_propagation();
        }
    }

    #[allow(clippy::arc_with_non_send_sync)] // debt: gpui 视图句柄按现状持有
    fn show_inline_actions(
        &mut self,
        target: Target,
        frame: Bounds<Pixels>,
        position: Point<Pixels>,
        context: bool,
        cx: &mut Context<Self>,
    ) {
        if matches!(target, Target::Paper | Target::Code | Target::Wire { .. }) {
            self.prepare_pair_route(cx);
        }
        let Some(stamp) = Stamp::read(self, target) else {
            return;
        };
        let frame = frame.intersect(&stamp.viewport);
        if frame.is_empty() {
            return;
        }
        let items = self.inline_items(target, &stamp);
        if items.is_empty() {
            return;
        }
        let uses_editor_focus = match target {
            Target::Sticky => stamp.sticky.as_ref().is_some_and(|sticky| !sticky.paper()),
            _ => target.uses_editor_focus(),
        };
        let return_focus = if uses_editor_focus {
            self.editor_focus.clone()
        } else {
            self.root_focus.clone()
        };
        if let Some(pair) = &mut self.reading_pair {
            let focuses = items
                .iter()
                .map(|_| cx.focus_handle().tab_stop(true))
                .collect();
            pair.anchors.blocks.actions = Some(Arc::new(Menu {
                target,
                stamp,
                frame,
                position,
                context,
                color_focuses: if target == Target::FrameWire {
                    (0..COLOR_CHOICE_COUNT)
                        .map(|_| cx.focus_handle().tab_stop(true))
                        .collect()
                } else {
                    Vec::new()
                },
                items,
                focuses,
                return_focus,
            }));
            cx.notify();
        }
    }

    pub(in crate::app::reading_pair::anchors) fn show_draft_actions(
        &mut self,
        frame: Bounds<Pixels>,
        position: Point<Pixels>,
        context: bool,
        cx: &mut Context<Self>,
    ) {
        self.show_inline_actions(Target::Draft, frame, position, context, cx);
    }

    pub(in crate::app) fn show_code_actions(
        &mut self,
        block_id: Option<&str>,
        position: Point<Pixels>,
        context: bool,
        cx: &mut Context<Self>,
    ) {
        let (target, frame) = if let Some(id) = block_id {
            let Some(file) = self
                .session
                .as_ref()
                .map(|session| &session.registry().file)
            else {
                return;
            };
            let code = if self.selected_code_id() == Some(id) {
                file.code_blocks
                    .iter()
                    .find(|block| block.id == id)
                    .map(|block| &block.code)
            } else if self.selected_link.as_deref() == Some(id) {
                file.links
                    .iter()
                    .find(|link| link.id == id)
                    .map(|link| &link.code)
            } else {
                None
            };
            let Some(frame) = code.and_then(|code| self.visible_code_bounds(code)) else {
                return;
            };
            (Target::Code, frame)
        } else {
            let frame = self
                .active_code_anchor()
                .and_then(|code| self.visible_code_bounds(&code));
            (
                Target::Selection,
                frame.unwrap_or_else(|| pointer_frame(position)),
            )
        };
        self.show_inline_actions(target, frame, position, context, cx);
    }

    pub(in crate::app) fn show_sticky_actions(
        &mut self,
        id: &str,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if !self.prepare_sticky_context(id) {
            return;
        }
        self.show_inline_actions(Target::Sticky, pointer_frame(position), position, true, cx);
    }

    pub(in crate::app::reading_pair::anchors) fn show_port_actions(
        &mut self,
        selection: &ports::CustomPortSelection,
        position: Point<Pixels>,
        context: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(port) = selection.key.port.as_deref() else {
            return;
        };
        let frame = (|| {
            let file = &self.session.as_ref()?.registry().file;
            file.frame_port(&selection.key.frame.owner(), port)?;
            if selection.endpoint.paper {
                let layout = self
                    .reading_pair
                    .as_ref()
                    .and_then(|pair| pair.anchors.layout.get())?;
                self.page_frames().find_map(|(area, id, _)| {
                    (id == selection.endpoint.id).then(|| layout.area(area))
                })
            } else {
                let anchor = file
                    .code_blocks
                    .iter()
                    .find(|block| block.id == selection.endpoint.id)
                    .map(|block| &block.code)
                    .or_else(|| {
                        file.links
                            .iter()
                            .find(|link| link.id == selection.endpoint.id)
                            .map(|link| &link.code)
                    });
                anchor.and_then(|anchor| self.visible_code_bounds(anchor))
            }
        })()
        .unwrap_or_else(|| pointer_frame(position));
        self.select_custom_port(Some(selection.clone()));
        self.show_inline_actions(
            Target::Port {
                paper: selection.endpoint.paper,
            },
            frame,
            position,
            context,
            cx,
        );
    }

    pub(in crate::app::reading_pair::anchors) fn show_custom_port_actions(
        &mut self,
        selection: &ports::CustomPortSelection,
        position: Point<Pixels>,
        context: bool,
        cx: &mut Context<Self>,
    ) {
        self.show_port_actions(selection, position, context, cx);
    }

    pub(in crate::app::reading_pair::anchors) fn show_wire_actions(
        &mut self,
        id: &str,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(layout) = self
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.layout.get())
        else {
            return;
        };
        let paper_visible = layout.visible.contains(&position);
        let editor_visible = self.editor_scroll.bounds().contains(&position);
        let paper = match (paper_visible, editor_visible) {
            (true, false) => true,
            (false, true) => false,
            (true, true) => layout.visible.center().x <= self.editor_scroll.bounds().center().x,
            (false, false) => position.x < self.editor_scroll.bounds().left(),
        };
        let frame_link = self.session.as_ref().is_some_and(|session| {
            session
                .registry()
                .file
                .frame_links
                .iter()
                .any(|link| link.id == id)
        });
        if frame_link {
            if self.selected_frame_link.as_deref() != Some(id)
                && !self.select_frame_link_in_memory(id, cx)
            {
                return;
            }
            self.show_inline_actions(
                Target::FrameWire,
                pointer_frame(position),
                position,
                true,
                cx,
            );
            return;
        }
        if self.selected_link.as_deref() != Some(id) && !self.select_link_in_memory(id, cx) {
            return;
        }
        self.show_inline_actions(
            Target::Wire { paper },
            pointer_frame(position),
            position,
            true,
            cx,
        );
    }

    pub(in crate::app) fn begin_nested_draft(&mut self, cx: &mut Context<Self>) {
        if self.guard_paper_note("新建子框", cx) || self.guard_paper_queue(cx) {
            return;
        }
        if self.paper_draft_ready() {
            self.status = Status {
                tone: Tone::Info,
                message: "请先保留或取消当前选框，再在框内新建子框".into(),
            };
            cx.notify();
            return;
        }
        let Some(region_id) = self.selected_region.clone() else {
            return;
        };
        let Some((layout, area)) = (|| {
            let layout = self.reading_pair.as_ref()?.anchors.layout.get()?;
            let session = self.session.as_ref()?;
            let region = session
                .registry()
                .file
                .regions
                .iter()
                .find(|region| region.id == region_id)?;
            let area = region.theory.area.as_ref()?.clone();
            Some((layout, layout.area(&area).intersect(&layout.visible)))
        })() else {
            return;
        };
        let width = area.size.width * 0.48;
        let height = area.size.height * 0.42;
        let start = point(
            area.left() + (area.size.width - width) * 0.5,
            area.top() + (area.size.height - height) * 0.5,
        );
        let end = point(start.x + width, start.y + height);
        let start = layout.normalized(start);
        let end = layout.normalized(end);
        let frame = layout.rect(start, end);
        let Some(pair) = &mut self.reading_pair else {
            return;
        };
        pair.anchors.draft = Some(Draft {
            start,
            end,
            dragging: false,
            parameter: false,
        });
        pair.anchors.paper_pending = None;
        self.show_draft_actions(frame, frame.center(), false, cx);
    }

    pub(in crate::app) fn show_paper_actions(
        &mut self,
        region: &str,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some((frame, visible)) = (|| {
            let layout = self.reading_pair.as_ref()?.anchors.layout.get()?;
            let frame = self
                .page_frames()
                .find_map(|(area, id, _)| (id == region).then(|| layout.area(area)))?;
            Some((frame, layout.visible))
        })() else {
            return;
        };
        let frame = if frame.intersect(&visible).is_empty() {
            pointer_frame(position)
        } else {
            frame
        };
        self.show_inline_actions(Target::Paper, frame, position, true, cx);
    }

    pub(in crate::app::reading_pair::anchors) fn activate_block_port(
        &mut self,
        id: &str,
        paper: bool,
        position: Point<Pixels>,
        context: bool,
        cx: &mut Context<Self>,
    ) {
        if self.guard_paper_note("选择块", cx) || self.guard_paper_box(cx) {
            return;
        }
        if !paper {
            if self.select_source_block(id, cx) {
                let selected = self
                    .selected_code_id()
                    .or(self.selected_link.as_deref())
                    .map(str::to_owned);
                if let Some(selected) = selected {
                    self.show_code_actions(Some(&selected), position, context, cx);
                }
            }
            return;
        }
        let Some(frame) = self.reading_pair.as_ref().and_then(|pair| {
            let layout = pair.anchors.layout.get()?;
            self.page_frames()
                .find(|(_, region, _)| *region == id)
                .map(|(area, _, _)| layout.area(area))
        }) else {
            return;
        };
        // A frame may only have implementations in other files. A normal
        // click follows one through the same guards as association search.
        // Right-click always stays on the current source for frame editing.
        if !context
            && !self
                .page_links()
                .any(|(_, link, _)| link.region_id.as_deref() == Some(id))
        {
            if let Some(hit) = self.first_paper_hit(Some(id)) {
                self.navigate_association(hit, None, cx);
                return;
            }
        }
        if let Some((link, legacy)) = self.pick_paper_block(id, !context, cx) {
            if !context && self.stale_parameter(&link) && self.follow_parameter(&link, true, cx) {
                return;
            }
            self.select_link(&link, cx);
            if !context {
                self.focus_pdf_target(&link, legacy, cx);
            }
        }
        if self.selected_region.as_deref() == Some(id) {
            self.show_inline_actions(Target::Paper, frame, position, context, cx);
        }
    }

    pub(in crate::app::reading_pair::anchors) fn paper_context_actions(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(anchors) = self.reading_pair.as_ref().map(|pair| &pair.anchors) else {
            return;
        };
        let position = event.position;
        let Some(layout) = anchors
            .layout
            .get()
            .filter(|layout| layout.visible.contains(&position))
        else {
            return;
        };
        if self.paper_gesture_active() || self.editing_paper_note() || self.picking_parameter() {
            return;
        }
        window.focus(&self.root_focus, cx);
        cx.stop_propagation();
        if let Some(draft) = anchors.draft {
            let frame = layout.rect(draft.start, draft.end);
            if frame.contains(&position) {
                self.show_draft_actions(frame, position, true, cx);
            }
        } else if let Some(id) = self.paper_block_at(layout, position) {
            self.activate_block_port(&id, true, position, true, cx);
        } else if !self.paper_box_active() {
            self.show_inline_actions(Target::Blank, pointer_frame(position), position, true, cx);
        }
    }
}

fn pointer_frame(position: Point<Pixels>) -> Bounds<Pixels> {
    Bounds::new(position, size(px(1.), px(1.)))
}
