use super::editor::*;
use super::paint::*;
use super::prepaint::*;
use super::*;

impl HeronApp {
    pub(in crate::app) fn render_note_input(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .relative()
            .w_full()
            .h(px(NOTE_EDITOR_HEIGHT))
            .when(self.editing_paper_note(), |input| input.h_full())
            .cursor(CursorStyle::IBeam)
            .track_focus(&self.canvas_focus)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(Self::on_canvas_note_mouse_down),
            )
            .on_mouse_move(cx.listener(Self::on_canvas_note_mouse_move))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(Self::on_canvas_note_mouse_up),
            )
            .on_scroll(cx.listener(Self::on_canvas_note_scroll))
            .child(CanvasNoteEditorElement { app: cx.entity() })
            .into_any_element()
    }

    pub(in crate::app) fn canvas_scene(&self, viewport: CanvasViewport) -> Arc<CanvasBaseScene> {
        let generation = self
            .session
            .as_ref()
            .map(|session| session.generation())
            .unwrap_or(0);
        let revision = self
            .session
            .as_ref()
            .map(|session| session.state().registry_revision)
            .unwrap_or(0);
        let document_path = self
            .document
            .as_ref()
            .map(|document| document.path.clone())
            .unwrap_or_default();
        let pdf_page = self
            .document
            .as_ref()
            .and_then(|document| document.pdf.as_ref())
            .map(|pdf| pdf.current_page);
        let pdf_digest = self
            .document
            .as_ref()
            .and_then(|document| document.pdf_digest.clone());
        let key = super::super::canvas::SceneCacheKey {
            generation,
            revision,
            document: document_path.clone(),
            pdf_page,
            pdf_digest: pdf_digest.clone(),
            viewport,
        };
        if let Some(scene) = self.canvas.cached_scene(&key) {
            return scene;
        }
        let positions = self.canvas_positions.as_slice();
        let (regions, links, code_blocks) = self
            .session
            .as_ref()
            .map(|session| {
                let file = &session.registry().file;
                (
                    file.regions.as_slice(),
                    file.links.as_slice(),
                    file.code_blocks.as_slice(),
                )
            })
            .unwrap_or((&[][..], &[][..], &[][..]));
        self.canvas.scene_for(key, || {
            CanvasBaseScene::build(
                &document_path,
                regions,
                links,
                code_blocks,
                positions,
                pdf_page,
                pdf_digest.as_deref(),
                viewport,
            )
        })
    }

    pub(in crate::app) fn toggle_canvas_from_control(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.guard_navigation_composition(window, cx) {
            return;
        }
        let active = self.canvas.active;
        self.toggle_canvas_mode_action(cx);
        if self.canvas.active != active {
            window.focus(&self.root_focus, cx);
        }
    }

    pub(in crate::app) fn toggle_canvas_mode_action(&mut self, cx: &mut Context<Self>) {
        if self.guard_component_composition(cx) {
            return;
        }
        if self.guard_source_draft(cx) {
            return;
        }
        if self.canvas.active {
            if self.guard_dirty_canvas_note("返回文档") || self.guard_dirty_inspector("返回文档")
            {
                cx.notify();
                return;
            }
            self.discard_inspector_edit();
            self.canvas.active = false;
            self.canvas.drag = None;
            self.canvas.hover = None;
            self.canvas.menu = None;
            self.canvas.pending_rewire = None;
            self.discard_canvas_note_edit();
            self.status = Status {
                tone: Tone::Info,
                message: if self.canvas.return_pair.is_some() {
                    "已返回论文与代码对照".into()
                } else {
                    "已返回文档".into()
                },
            };
            self.resume_canvas_pair(cx);
            cx.notify();
            return;
        }
        if self.center_view != super::super::CenterView::Document
            || self.guard_paper_queue(cx)
            || self.panel_gesture_active()
        {
            return;
        }
        if self.guard_dirty_inspector("进入对照画布") {
            cx.notify();
            return;
        }
        if self.editing && self.editor.as_ref().is_some_and(|editor| editor.dirty()) {
            self.status = Status {
                tone: Tone::Warn,
                message: "当前文件有未保存修改，请先保存后再进入画布".to_string(),
            };
            cx.notify();
            return;
        }
        if self.document.is_none() || self.session.is_none() {
            self.status = Status {
                tone: Tone::Warn,
                message: "请先打开项目和文档".to_string(),
            };
            cx.notify();
            return;
        }
        self.end_editor_typing_group();
        if !self.suspend_canvas_pair(cx) {
            return;
        }
        self.editing = false;
        self.discard_inspector_edit();
        self.canvas.active = true;
        self.canvas.drag = None;
        self.canvas.hover = None;
        self.canvas.menu = None;
        self.canvas.pending_rewire = None;
        self.canvas.scroll_y = 0.0;
        self.canvas.note_feedback = None;
        self.canvas.scene.borrow_mut().take();
        self.status = Status {
            tone: Tone::Info,
            message: "对照画布 · 拖动卡片或连接代码块".into(),
        };
        cx.notify();
    }

    pub(in crate::app) fn render_canvas(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_col()
            .bg(rgb(PANEL))
            .child(
                div()
                    .flex_none()
                    .h(px(tokens::BAR))
                    .px(px(tokens::PAGE_PAD))
                    .flex()
                    .items_center()
                    .gap(px(tokens::SECTION_GAP))
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(tokens::TITLE))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(TEXT))
                            .child("对照画布"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(MUTED))
                            .child("拖动卡片调整位置 · Home 复位 · Shift+F10 打开操作"),
                    ),
            )
            .child(self.canvas_surface(cx))
            .into_any_element()
    }

    pub(in crate::app) fn canvas_surface(&self, cx: &mut Context<Self>) -> AnyElement {
        let entity = cx.entity();
        let paint_entity = entity.clone();
        let mut root = div()
            .id("document-canvas")
            .debug_selector(|| "document-canvas".to_string())
            .relative()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_hidden()
            .cursor(CursorStyle::Arrow)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(Self::on_canvas_mouse_down),
            )
            .on_mouse_move(cx.listener(Self::on_canvas_mouse_move))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(Self::on_canvas_mouse_up),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(Self::on_canvas_mouse_up),
            )
            .on_scroll(cx.listener(Self::on_canvas_scroll))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let app = entity.read(cx);
                        build_prepaint(bounds, window, app)
                    },
                    move |bounds, prepaint, window, cx| {
                        if prepaint.drag.is_some() {
                            let entity = paint_entity.clone();
                            window.on_mouse_event(
                                move |event: &MouseMoveEvent, phase, window, cx| {
                                    if !phase.capture() {
                                        return;
                                    }
                                    let bounds = entity.read(cx).canvas.bounds.get();
                                    let point_x = f32::from(event.position.x);
                                    let point_y = f32::from(event.position.y);
                                    if point_x >= bounds.origin_x
                                        && point_y >= bounds.origin_y
                                        && point_x <= bounds.origin_x + bounds.width
                                        && point_y <= bounds.origin_y + bounds.height
                                    {
                                        return;
                                    }
                                    entity.update(cx, |app, cx| {
                                        app.on_canvas_mouse_move(event, window, cx);
                                    });
                                },
                            );
                        }
                        paint_scene(bounds, &prepaint, window, cx);
                    },
                )
                .size_full(),
            );

        // 浮层与鼠标命中共用预绘制时记录的工作面坐标。尺寸变化时下一帧校准。
        let canvas_bounds = self.canvas.bounds.get();
        if (self.canvas.note_edit.is_none() && self.canvas.menu.is_none())
            || canvas_bounds.width <= 1.
            || canvas_bounds.height <= 1.
        {
            return root.into_any_element();
        }
        let scene = self.canvas_scene(CanvasViewport {
            width: canvas_bounds.width.round() as u32,
            height: canvas_bounds.height.round() as u32,
        });
        let scroll_y = self.canvas.scroll_y.clamp(0., scene.max_scroll());
        if let Some(edit) = &self.canvas.note_edit {
            let target = match edit.target() {
                CanvasNoteTarget::Sticky { .. } => return root.into_any_element(),
                CanvasNoteTarget::RegionSummary { region_id } => CanvasTarget::Region {
                    id: region_id.clone(),
                },
                CanvasNoteTarget::LinkNote { link_id } => CanvasTarget::LinkNote {
                    link_id: link_id.clone(),
                },
            };
            if let Some(rect) = scene.rect_for_target(&target) {
                let width = rect
                    .width
                    .max(260.0)
                    .min((canvas_bounds.width - 16.0).max(1.));
                let x = rect.x.min(canvas_bounds.width - width - 8.0).max(8.0);
                let desired_y = rect.y - scroll_y;
                let y = desired_y
                    .min(canvas_bounds.height - NOTE_EDITOR_HEIGHT - 8.0)
                    .max(8.0);
                let error = edit.error.clone();
                root = root.child(
                    div()
                        .id("canvas-note-editor")
                        .debug_selector(|| "canvas-note-editor".to_string())
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(width))
                        .h(px(
                            NOTE_EDITOR_HEIGHT + if error.is_some() { 24.0 } else { 0.0 }
                        ))
                        .rounded_md()
                        .border_2()
                        .border_color(rgb(ACCENT))
                        .bg(rgb(PANEL))
                        .shadow_md()
                        .occlude()
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(|_, _, _, cx| cx.stop_propagation()),
                        )
                        .child(self.render_note_input(cx))
                        .child(
                            div()
                                .absolute()
                                .right(px(8.))
                                .bottom(px(6.))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(px(tokens::CAPTION))
                                        .text_color(rgb(FAINT))
                                        .mr_1()
                                        .child("Ctrl+Enter 保存"),
                                )
                                .child(
                                    div()
                                        .id("canvas-note-cancel")
                                        .debug_selector(|| "canvas-note-cancel".to_string())
                                        .px_2()
                                        .py(px(3.))
                                        .rounded_md()
                                        .border_1()
                                        .border_color(rgba(tokens::BORDER_RGBA))
                                        .bg(rgb(PANEL))
                                        .text_size(px(tokens::CAPTION))
                                        .text_color(rgb(MUTED))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.cancel_canvas_note_edit(Some(window), cx);
                                        }))
                                        .child("取消"),
                                )
                                .child(
                                    div()
                                        .id("canvas-note-save")
                                        .debug_selector(|| "canvas-note-save".to_string())
                                        .px_2()
                                        .py(px(3.))
                                        .rounded_md()
                                        .bg(rgb(ACCENT))
                                        .text_size(px(tokens::CAPTION))
                                        .text_color(rgb(PANEL))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.commit_canvas_note_edit(Some(window), cx);
                                        }))
                                        .child("保存"),
                                ),
                        )
                        .when_some(error, |element, message| {
                            element.child(
                                div()
                                    .absolute()
                                    .left(px(10.))
                                    .bottom(px(6.))
                                    .max_w(px(width - 180.0))
                                    .truncate()
                                    .text_size(px(tokens::CAPTION))
                                    .text_color(rgb(ERROR))
                                    .child(message),
                            )
                        }),
                );
            }
        }

        if let Some(menu) = &self.canvas.menu {
            let anchor = match &menu.subject {
                CanvasMenuSubject::Target(target) => scene.rect_for_target(target),
                CanvasMenuSubject::Link { link_id } => scene
                    .note(&format!("link-note:{link_id}"))
                    .map(|note| note.rect)
                    .or_else(|| {
                        scene
                            .wires
                            .iter()
                            .find(|wire| &wire.link_id == link_id)
                            .map(|wire| {
                                let (control_a, control_b) =
                                    wire_curve_control_points(wire.from, wire.to, scene.narrow);
                                let midpoint =
                                    cubic_point(wire.from, control_a, control_b, wire.to, 0.5);
                                CanvasRect::new(midpoint.x - 1.0, midpoint.y - 1.0, 2.0, 2.0)
                            })
                    }),
            };
            if let Some(rect) = anchor {
                let menu_width = 146.0;
                let is_link = matches!(menu.subject, CanvasMenuSubject::Link { .. });
                let can_rewire = match &menu.subject {
                    CanvasMenuSubject::Link { link_id } => self.canvas_link_is_rewirable(link_id),
                    CanvasMenuSubject::Target(_) => false,
                };
                let item_count = if is_link {
                    if can_rewire {
                        4
                    } else {
                        3
                    }
                } else {
                    2
                };
                let menu_height = 2. * tokens::GRID + 2. + item_count as f32 * tokens::ROW;
                let x = rect
                    .right()
                    .min(canvas_bounds.width - menu_width - 8.0)
                    .max(8.0);
                let y = (rect.y + 34.0 - scroll_y)
                    .min(canvas_bounds.height - menu_height - 8.0)
                    .max(8.0);
                let mut items: Vec<AnyElement> = Vec::with_capacity(item_count);
                items.push(
                    div()
                        .id("canvas-menu-edit")
                        .debug_selector(|| "canvas-menu-edit".to_string())
                        .px_2()
                        .h(px(tokens::ROW))
                        .flex()
                        .items_center()
                        .rounded_sm()
                        .text_size(px(tokens::BODY))
                        .text_color(rgb(TEXT))
                        .cursor_pointer()
                        .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.canvas_menu_edit_action(window, cx);
                        }))
                        .child("编辑批注")
                        .into_any_element(),
                );
                if can_rewire {
                    items.push(
                        div()
                            .id("canvas-menu-rewire")
                            .debug_selector(|| "canvas-menu-rewire".to_string())
                            .px_2()
                            .h(px(tokens::ROW))
                            .flex()
                            .items_center()
                            .rounded_sm()
                            .text_size(px(tokens::BODY))
                            .text_color(rgb(TEXT))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.canvas_menu_rewire_action(cx);
                            }))
                            .child("改接")
                            .into_any_element(),
                    );
                }
                if is_link {
                    items.push(
                        div()
                            .id("canvas-menu-disconnect")
                            .debug_selector(|| "canvas-menu-disconnect".to_string())
                            .px_2()
                            .h(px(tokens::ROW))
                            .flex()
                            .items_center()
                            .rounded_sm()
                            .text_size(px(tokens::BODY))
                            .text_color(rgb(ERROR))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgba(tokens::DIFF_DEL_RGBA)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.canvas_menu_disconnect_action(cx);
                            }))
                            .child("断开连线")
                            .into_any_element(),
                    );
                }
                items.push(
                    div()
                        .id("canvas-menu-reset")
                        .debug_selector(|| "canvas-menu-reset".to_string())
                        .px_2()
                        .h(px(tokens::ROW))
                        .flex()
                        .items_center()
                        .rounded_sm()
                        .text_size(px(tokens::BODY))
                        .text_color(rgb(MUTED))
                        .cursor_pointer()
                        .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.canvas_menu_reset_action(cx);
                        }))
                        .child("复位位置")
                        .into_any_element(),
                );
                root = root.child(
                    div()
                        .id("canvas-action-menu")
                        .debug_selector(|| "canvas-action-menu".to_string())
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(menu_width))
                        .p(px(tokens::GRID))
                        .rounded_md()
                        .border_1()
                        .border_color(rgba(tokens::BORDER_RGBA))
                        .bg(rgb(PANEL))
                        .shadow_md()
                        .flex()
                        .flex_col()
                        .occlude()
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(|_, _, _, cx| cx.stop_propagation()),
                        )
                        .children(items),
                );
            }
        }
        root.into_any_element()
    }
}
