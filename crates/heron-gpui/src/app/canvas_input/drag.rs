use super::*;

impl HeronApp {
    pub(in crate::app) fn reset_canvas_target_position(
        &mut self,
        target: &CanvasTarget,
        cx: &mut Context<Self>,
    ) {
        let Some(note_key) = target.note_key() else {
            return;
        };
        let Some(document_path) = self.document.as_ref().map(|document| document.path.clone())
        else {
            return;
        };
        let normalized_document = super::super::normalize_path(&document_path);
        let page = self
            .document
            .as_ref()
            .and_then(|document| document.pdf.as_ref())
            .map(|pdf| pdf.current_page as u32 + 1)
            .unwrap_or(0);
        let existing = self.canvas_positions.iter().find(|position| {
            super::super::normalize_path(&position.document_path) == normalized_document
                && position.note_key == note_key
                && position.page == page
        });
        let Some(existing_path) = existing.map(|position| position.document_path.clone()) else {
            self.status = Status {
                tone: Tone::Info,
                message: "当前位置已经是默认布局".to_string(),
            };
            cx.notify();
            return;
        };
        let result = self
            .session
            .as_mut()
            .map(|session| session.remove_margin_position(&existing_path, &note_key));
        match result {
            Some(Ok(state)) => {
                self.sync_canvas_positions();
                self.status = Status {
                    tone: Tone::Success,
                    message: format!("已复位位置（可撤销）· revision {}", state.registry_revision),
                };
                self.canvas.hover = None;
            }
            Some(Err(error)) => {
                self.status = Status {
                    tone: Tone::Error,
                    message: error.to_string(),
                };
            }
            None => {}
        }
        cx.notify();
    }

    pub(in crate::app) fn canvas_menu_edit_action(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self.canvas.menu.take() else {
            return;
        };
        let target = match &menu.subject {
            CanvasMenuSubject::Target(target) => canvas_note_target_for_target(target),
            CanvasMenuSubject::Link { link_id } => Some(CanvasNoteTarget::LinkNote {
                link_id: link_id.clone(),
            }),
        };
        if let Some(target) = target {
            self.start_canvas_note_edit(target, window, cx);
        } else {
            cx.notify();
        }
    }

    pub(in crate::app) fn canvas_menu_reset_action(&mut self, cx: &mut Context<Self>) {
        let Some(menu) = self.canvas.menu.take() else {
            return;
        };
        let target = match menu.subject {
            CanvasMenuSubject::Target(target) => Some(target),
            CanvasMenuSubject::Link { link_id } => Some(CanvasTarget::LinkNote { link_id }),
        };
        if let Some(target) = target {
            self.reset_canvas_target_position(&target, cx);
        } else {
            cx.notify();
        }
    }

    pub(in crate::app) fn canvas_menu_rewire_action(&mut self, cx: &mut Context<Self>) {
        let Some(menu) = self.canvas.menu.take() else {
            return;
        };
        let CanvasMenuSubject::Link { link_id } = menu.subject else {
            cx.notify();
            return;
        };
        if !self.canvas_link_is_rewirable(&link_id) {
            self.status = Status {
                tone: Tone::Warn,
                message: "只能改接已确认的实现连线".to_string(),
            };
            cx.notify();
            return;
        }
        self.canvas.drag = None;
        self.canvas.hover = None;
        self.canvas.pending_rewire = Some(link_id);
        self.status = Status {
            tone: Tone::Info,
            message: "改接：请单击新的原文区域或代码块（Esc 取消）".to_string(),
        };
        cx.notify();
    }

    pub(in crate::app) fn canvas_menu_disconnect_action(&mut self, cx: &mut Context<Self>) {
        let Some(menu) = self.canvas.menu.take() else {
            return;
        };
        let CanvasMenuSubject::Link { link_id } = menu.subject else {
            cx.notify();
            return;
        };
        self.canvas.pending_rewire = None;
        self.disconnect_link_action(link_id, cx);
    }

    pub(in crate::app) fn on_canvas_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.canvas.active {
            return;
        }
        if self.canvas.note_edit.is_some() {
            window.focus(&self.canvas_focus, cx);
            window.prevent_default();
            window.request_virtual_keyboard();
            cx.stop_propagation();
            return;
        }
        let (bounds, viewport) = self.canvas_viewport();
        let scene = self.canvas_scene(viewport);
        let scroll_y = self.canvas.scroll_y.clamp(0.0, scene.max_scroll());
        let pointer = bounds.local_point(f32::from(event.position.x), f32::from(event.position.y));
        let hit = scene.hit_test(pointer, scroll_y);
        if let Some(link_id) = self.canvas.pending_rewire.clone() {
            self.canvas.hover = Some(hit.clone());
            self.canvas.menu = None;
            self.canvas.note_feedback = None;
            let target = match &hit {
                CanvasHit::Region { id } | CanvasHit::Port { region_id: id } => {
                    Some(CanvasWireEnd::Region(id.clone()))
                }
                CanvasHit::CodeCard { key } | CanvasHit::CodePort { key } => {
                    Some(CanvasWireEnd::Code(key.clone()))
                }
                _ => None,
            };
            match target {
                Some(target_end) => {
                    let endpoint = target_end.clone();
                    if self.rewire_canvas_link(&link_id, &endpoint, &target_end, &scene, cx) {
                        self.canvas.pending_rewire = None;
                    }
                }
                None if matches!(hit, CanvasHit::Empty | CanvasHit::Wire { .. }) => {
                    self.status = Status {
                        tone: Tone::Info,
                        message: "改接：请单击新的原文区域或代码块（Esc 取消）".to_string(),
                    };
                }
                None => {
                    self.status = Status {
                        tone: Tone::Warn,
                        message: "请单击新的原文区域或代码块完成改接（Esc 取消）".to_string(),
                    };
                }
            }
            window.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        self.canvas.hover = Some(hit.clone());
        self.canvas.menu = None;
        self.canvas.note_feedback = None;
        match hit {
            CanvasHit::EditButton { target } => {
                if let Some(note_target) = canvas_note_target_for_target(&target) {
                    self.start_canvas_note_edit(note_target, window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }
            CanvasHit::Port { region_id } => {
                self.canvas_select_region_in_memory(&region_id);
                let Some(region) = scene.region(&region_id) else {
                    return;
                };
                if region.stale {
                    self.status = Status {
                        tone: Tone::Warn,
                        message: "PDF 指纹已变化，不能从旧框连线".to_string(),
                    };
                    cx.notify();
                    return;
                }
                self.canvas.drag = Some(CanvasDrag::Wire {
                    origin: CanvasWireEnd::Region(region_id),
                    start: region.output_port,
                    current: region.output_port,
                    target: None,
                    existing_link: None,
                    rejected: None,
                });
                cx.notify();
            }
            CanvasHit::CodePort { key } => {
                let Some(code) = scene.code(&key) else {
                    return;
                };
                self.canvas.drag = Some(CanvasDrag::Wire {
                    origin: CanvasWireEnd::Code(key),
                    start: code.input_port,
                    current: code.input_port,
                    target: None,
                    existing_link: None,
                    rejected: None,
                });
                cx.notify();
            }
            CanvasHit::ResizeHandle { target, corner } => {
                match &target {
                    CanvasTarget::Region { id } => {
                        if scene.region(id).is_some_and(|region| region.stale) {
                            self.status = Status {
                                tone: Tone::Warn,
                                message: "PDF 指纹已变化，不能缩放旧框".to_string(),
                            };
                            cx.notify();
                            return;
                        }
                        self.canvas_select_region_in_memory(id);
                    }
                    CanvasTarget::LinkNote { link_id } => {
                        self.canvas_select_link_in_memory(link_id);
                    }
                }
                let Some(original_rect) = scene.rect_for_target(&target) else {
                    return;
                };
                self.canvas.drag = Some(CanvasDrag::Resize {
                    target,
                    corner,
                    start_pointer: pointer,
                    original_rect,
                    preview_rect: original_rect,
                    moved: false,
                });
                cx.notify();
            }
            CanvasHit::Region { id } => {
                if scene.region(&id).is_some_and(|region| region.stale) {
                    self.canvas_select_region_in_memory(&id);
                    self.status = Status {
                        tone: Tone::Warn,
                        message: "PDF 指纹已变化，不能移动旧框".to_string(),
                    };
                    cx.notify();
                    return;
                }
                self.canvas_select_region_in_memory(&id);
                let Some(original_rect) =
                    scene.rect_for_target(&CanvasTarget::Region { id: id.clone() })
                else {
                    return;
                };
                let followers = scene
                    .descendant_regions(&id)
                    .into_iter()
                    .map(|(id, rect)| CanvasMovedRegion {
                        id,
                        original_rect: rect,
                        preview_rect: rect,
                    })
                    .collect();
                self.canvas.drag = Some(CanvasDrag::Move {
                    target: CanvasTarget::Region { id },
                    start_pointer: pointer,
                    original_rect,
                    preview_rect: original_rect,
                    moved: false,
                    nest_mode: true,
                    drop_parent: None,
                    followers,
                });
                cx.notify();
            }
            CanvasHit::LinkNote { link_id } => {
                self.canvas_select_link_in_memory(&link_id);
                if scene
                    .note(&format!("link-note:{link_id}"))
                    .is_some_and(|note| note.stale)
                {
                    self.status = Status {
                        tone: Tone::Warn,
                        message: "PDF 指纹已变化，不能移动旧批注".to_string(),
                    };
                    cx.notify();
                    return;
                }
                let target = CanvasTarget::LinkNote {
                    link_id: link_id.clone(),
                };
                let Some(original_rect) = scene.rect_for_target(&target) else {
                    return;
                };
                self.canvas.drag = Some(CanvasDrag::Move {
                    target,
                    start_pointer: pointer,
                    original_rect,
                    preview_rect: original_rect,
                    moved: false,
                    nest_mode: false,
                    drop_parent: None,
                    followers: Vec::new(),
                });
                cx.notify();
            }
            CanvasHit::Wire { link_id } => {
                if !self.canvas_select_link_in_memory(&link_id) {
                    cx.notify();
                    return;
                }
                let eligible = self
                    .session
                    .as_ref()
                    .and_then(|session| {
                        session
                            .registry()
                            .file
                            .links
                            .iter()
                            .find(|link| link.id == link_id)
                    })
                    .is_some_and(|link| {
                        link.region_id.is_some()
                            && link.review == Review::Confirmed
                            && link.role == Role::Implements
                            && !link.muted
                    });
                if eligible {
                    if let Some(wire) = scene.wires.iter().find(|wire| wire.link_id == link_id) {
                        let content_pointer = pointer.shifted(0.0, scroll_y);
                        let endpoint = if content_pointer.distance(wire.from)
                            <= content_pointer.distance(wire.to)
                        {
                            CanvasWireEnd::Region(wire.region_id.clone())
                        } else {
                            CanvasWireEnd::Code(wire.code_key.clone())
                        };
                        self.canvas.drag = Some(CanvasDrag::Rewire {
                            link_id,
                            endpoint,
                            original_from: wire.from,
                            original_to: wire.to,
                            start_pointer: content_pointer,
                            current: content_pointer,
                            moved: false,
                            target: None,
                            rejected: None,
                        });
                    }
                }
                cx.notify();
            }
            CanvasHit::CodeCard { .. } => {
                self.save_current_reading_selection();
                cx.notify();
            }
            CanvasHit::Empty => {
                self.set_selected_source_code_link(None);
                self.selected_region = None;
                self.selected_link = None;
                self.refresh_highlight();
                self.refresh_excerpt();
                self.save_current_reading_selection();
                cx.notify();
            }
        }
    }

    pub(in crate::app) fn on_canvas_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.canvas.active || self.canvas.note_edit.is_some() {
            return;
        }
        let (bounds, viewport) = self.canvas_viewport();
        let scene = self.canvas_scene(viewport);
        let scroll_y = self.canvas.scroll_y.clamp(0.0, scene.max_scroll());
        let pointer = bounds.local_point(f32::from(event.position.x), f32::from(event.position.y));
        let mut changed = false;
        if self.canvas.drag.is_none()
            && !(pointer.x >= 0.0
                && pointer.y >= 0.0
                && pointer.x <= bounds.width
                && pointer.y <= bounds.height)
        {
            if self.canvas.hover.take().is_some() {
                cx.notify();
            }
            return;
        }

        if self.canvas.drag.is_some() {
            if let Some(drag) = self.canvas.drag.as_mut() {
                match drag {
                    CanvasDrag::Move { .. } => updated_move_rect(drag, pointer),
                    CanvasDrag::Resize { .. } => {
                        updated_resize_rect(drag, pointer, bounds.width, bounds.height)
                    }
                    CanvasDrag::Rewire { .. } => {
                        updated_rewire_drag(drag, pointer.shifted(0.0, scroll_y))
                    }
                    CanvasDrag::Wire {
                        origin,
                        current,
                        target,
                        existing_link,
                        rejected,
                        ..
                    } => {
                        *current = pointer.shifted(0.0, scroll_y);
                        *target = match origin {
                            CanvasWireEnd::Region(_) => scene
                                .hit_code_card(pointer, scroll_y)
                                .map(CanvasWireEnd::Code),
                            CanvasWireEnd::Code(_) => scene
                                .hit_region_endpoint(pointer, scroll_y)
                                .map(CanvasWireEnd::Region),
                        };
                        *existing_link = None;
                        *rejected = None;
                    }
                }
            }
            if let Some(CanvasDrag::Move {
                preview_rect,
                moved: true,
                ..
            }) = self.canvas.drag.as_mut()
            {
                clamp_card_rect(preview_rect, bounds.width, bounds.height);
            }
            if let Some(drag) = self.canvas.drag.as_mut() {
                align_move_followers(drag);
            }
            changed = true;
        }

        if let Some(CanvasDrag::Move {
            target: CanvasTarget::Region { id },
            preview_rect,
            moved: true,
            nest_mode: true,
            drop_parent,
            ..
        }) = self.canvas.drag.as_mut()
        {
            *drop_parent = scene.drop_parent_for(id, *preview_rect, scroll_y, pointer);
        }

        if let Some(CanvasDrag::Wire {
            origin,
            target: Some(target_end),
            existing_link,
            rejected,
            ..
        }) = self.canvas.drag.as_mut()
        {
            let pair = match (origin, target_end) {
                (CanvasWireEnd::Region(region), CanvasWireEnd::Code(code)) => {
                    Some((region.as_str(), code.as_str()))
                }
                (CanvasWireEnd::Code(code), CanvasWireEnd::Region(region)) => {
                    Some((region.as_str(), code.as_str()))
                }
                _ => None,
            };
            if let Some((region_id, code)) = pair {
                if scene.region(region_id).is_some_and(|region| region.stale) {
                    *rejected = Some("stale".to_string());
                } else {
                    let duplicate = self.session.as_ref().and_then(|session| {
                        session
                            .registry()
                            .file
                            .links
                            .iter()
                            .find(|link| {
                                link.region_id.as_deref() == Some(region_id)
                                    && code_key(&link.code) == code
                                    && link.role == Role::Implements
                            })
                            .map(|link| link.id.clone())
                    });
                    if let Some(link_id) = duplicate {
                        *existing_link = Some(link_id);
                        *rejected = Some("duplicate".to_string());
                    }
                }
            }
        }

        if let Some(CanvasDrag::Rewire {
            link_id,
            endpoint,
            original_from,
            original_to,
            start_pointer,
            target,
            rejected,
            ..
        }) = self.canvas.drag.as_mut()
        {
            let original = self.session.as_ref().and_then(|session| {
                session
                    .registry()
                    .file
                    .links
                    .iter()
                    .find(|link| &link.id == link_id)
                    .cloned()
            });
            if let Some(original) = original {
                // Even on a short, nearly straight wire, leave the middle
                // fifth available for dragging either end to a new card.
                let grab_radius = CANVAS_WIRE_ENDPOINT_GRAB_RADIUS
                    .min(original_from.distance(*original_to) * 0.4);
                let body_grab = start_pointer.distance(*original_from) > grab_radius
                    && start_pointer.distance(*original_to) > grab_radius;
                let region_hit = scene
                    .hit_region_endpoint(pointer, scroll_y)
                    .map(CanvasWireEnd::Region);
                let code_hit = scene
                    .hit_code_card(pointer, scroll_y)
                    .map(CanvasWireEnd::Code);
                if body_grab {
                    match (&region_hit, &code_hit) {
                        (Some(CanvasWireEnd::Region(_)), None) => {
                            if let Some(region_id) = original.region_id.clone() {
                                *endpoint = CanvasWireEnd::Region(region_id);
                            }
                        }
                        (None, Some(CanvasWireEnd::Code(_))) => {
                            *endpoint = CanvasWireEnd::Code(code_key(&original.code));
                        }
                        _ => {}
                    }
                }
                *target = match &*endpoint {
                    CanvasWireEnd::Region(_) => region_hit,
                    CanvasWireEnd::Code(_) => code_hit,
                };
                *rejected = None;
                if let Some(target_endpoint) = target.as_ref() {
                    if *target_endpoint == *endpoint {
                        *rejected = Some("current".to_string());
                    } else {
                        let (target_region_id, target_code_key) =
                            match (&*endpoint, target_endpoint) {
                                (CanvasWireEnd::Region(_), CanvasWireEnd::Region(region_id)) => {
                                    (region_id.as_str(), code_key(&original.code))
                                }
                                (CanvasWireEnd::Code(_), CanvasWireEnd::Code(code_key_string)) => (
                                    original.region_id.as_deref().unwrap_or(""),
                                    code_key_string.clone(),
                                ),
                                _ => ("", String::new()),
                            };
                        if target_region_id.is_empty() {
                            *rejected = Some("missing".to_string());
                        } else if scene
                            .region(target_region_id)
                            .is_none_or(|region| region.stale)
                        {
                            *rejected = Some("stale".to_string());
                        } else if self.session.as_ref().is_some_and(|session| {
                            session.registry().file.links.iter().any(|link| {
                                link.id != original.id
                                    && link.role == Role::Implements
                                    && link.region_id.as_deref() == Some(target_region_id)
                                    && code_key(&link.code) == target_code_key
                            })
                        }) {
                            *rejected = Some("duplicate".to_string());
                        } else if !original.note.trim().is_empty() {
                            *rejected = Some("note".to_string());
                        } else if self.session.as_ref().is_some_and(|session| {
                            session.registry().file.evidence.iter().any(|evidence| {
                                evidence.link_id.as_deref() == Some(original.id.as_str())
                            })
                        }) {
                            *rejected = Some("evidence".to_string());
                        }
                    }
                }
            } else {
                *target = None;
                *rejected = Some("missing".to_string());
            }
        }

        let hit = scene.hit_test(pointer, scroll_y);
        if self.canvas.hover.as_ref() != Some(&hit) {
            self.canvas.hover = Some(hit);
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    pub(in crate::app) fn on_canvas_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.canvas.active {
            return;
        }
        self.canvas.note_selecting = false;
        let Some(drag) = self.canvas.drag.take() else {
            return;
        };
        let (bounds, viewport) = self.canvas_viewport();
        let scene = self.canvas_scene(viewport);
        let scroll_y = self.canvas.scroll_y.clamp(0.0, scene.max_scroll());
        let pointer = bounds.local_point(f32::from(event.position.x), f32::from(event.position.y));
        match drag {
            CanvasDrag::Wire {
                origin,
                target,
                existing_link,
                rejected,
                ..
            } => {
                if let Some(link_id) = existing_link {
                    self.canvas_select_link_in_memory(&link_id);
                    self.save_current_reading_selection();
                    self.status = Status {
                        tone: Tone::Info,
                        message: "该区域与代码块已有关联，已选中已有连线".to_string(),
                    };
                    cx.notify();
                    return;
                }
                if let Some(reason) = rejected {
                    let message = if reason == "stale" {
                        "PDF 指纹已变化，不能连接到旧框".to_string()
                    } else {
                        format!("无法建立此连线（{reason}）")
                    };
                    self.status = Status {
                        tone: Tone::Warn,
                        message,
                    };
                    cx.notify();
                    return;
                }
                let pair = match (origin, target) {
                    (CanvasWireEnd::Region(region), Some(CanvasWireEnd::Code(code)))
                    | (CanvasWireEnd::Code(code), Some(CanvasWireEnd::Region(region))) => {
                        Some((region, code))
                    }
                    _ => None,
                };
                let Some((region_id, code_key_string)) = pair else {
                    self.status = Status {
                        tone: Tone::Info,
                        message: "未落在可连接的卡片上，已取消连线（未写入）".to_string(),
                    };
                    cx.notify();
                    return;
                };
                self.create_canvas_link(&region_id, &code_key_string, cx);
                cx.notify();
            }
            CanvasDrag::Move {
                target,
                preview_rect,
                moved,
                drop_parent,
                followers,
                ..
            } => {
                if !moved {
                    self.save_current_reading_selection();
                    cx.notify();
                    return;
                }
                self.finish_canvas_drag_commit(
                    &target,
                    preview_rect,
                    drop_parent,
                    &followers,
                    false,
                    &scene,
                    bounds,
                    viewport,
                    scroll_y,
                    pointer,
                    cx,
                );
                let _ = window;
                cx.notify();
            }
            CanvasDrag::Resize {
                target,
                preview_rect,
                moved,
                ..
            } => {
                if !moved {
                    cx.notify();
                    return;
                }
                self.finish_canvas_drag_commit(
                    &target,
                    preview_rect,
                    None,
                    &[],
                    true,
                    &scene,
                    bounds,
                    viewport,
                    scroll_y,
                    pointer,
                    cx,
                );
                cx.notify();
            }
            CanvasDrag::Rewire {
                link_id,
                endpoint,
                moved,
                target,
                rejected,
                ..
            } => {
                if !moved {
                    self.save_current_reading_selection();
                    cx.notify();
                    return;
                }
                if let Some(reason) = rejected {
                    self.canvas_select_link_in_memory(&link_id);
                    self.save_current_reading_selection();
                    self.status = Status {
                        tone: Tone::Warn,
                        message: canvas_rewire_rejection_message(&reason).to_string(),
                    };
                    cx.notify();
                    return;
                }
                let Some(target_endpoint) = target else {
                    self.status = Status {
                        tone: Tone::Info,
                        message: "未落在其他块上，已保留原连线（未写入）".to_string(),
                    };
                    cx.notify();
                    return;
                };
                self.rewire_canvas_link(&link_id, &endpoint, &target_endpoint, &scene, cx);
                cx.notify();
            }
        }
    }
}
