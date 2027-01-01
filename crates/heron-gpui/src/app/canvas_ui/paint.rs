use super::*;

#[allow(clippy::if_same_then_else)] // debt: 悬停态样式接入后分叉
pub(in crate::app) fn paint_scene(
    bounds: Bounds<Pixels>,
    prepaint: &CanvasPrepaint,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let origin = bounds.origin;
    let border = rgba(tokens::BORDER_RGBA);
    let scroll = prepaint.scroll_y;
    window.paint_quad(fill(bounds, rgb(PANEL)));
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        let sheet = CanvasRect::new(
            f32::from(origin.x) + prepaint.scene.sheet.x,
            f32::from(origin.y) + prepaint.scene.sheet.y - scroll,
            prepaint.scene.sheet.width,
            prepaint
                .scene
                .sheet
                .height
                .max(prepaint.scene.content_height),
        );
        paint_round_rect(window, sheet, 12.0, Some(PANEL), Some((border, 1.0, false)));

        let visible = CanvasRect::new(
            0.0,
            scroll,
            f32::from(bounds.size.width),
            f32::from(bounds.size.height),
        )
        .inset(-24.0);
        for wire in &prepaint.scene.wires {
            let region_rect = prepaint
                .scene
                .region(&wire.region_id)
                .map(|region| preview_rect_for_region(&prepaint.drag, &region.id, region.rect))
                .unwrap_or_else(|| CanvasRect::new(0.0, 0.0, 1.0, 1.0));
            let from = region_output_port(region_rect, prepaint.scene.narrow);
            let to = prepaint
                .scene
                .code(&wire.code_key)
                .map(|code| code.input_port)
                .unwrap_or(wire.to);
            if !wire_bounds(from, to, prepaint.scene.narrow).intersects(visible) {
                continue;
            }
            let selected = prepaint.selected_link.as_deref() == Some(wire.link_id.as_str());
            let hovered = matches!(
                &prepaint.hover,
                Some(CanvasHit::Wire { link_id }) if link_id == &wire.link_id
            );
            let rewiring = matches!(
                &prepaint.drag,
                Some(CanvasDrag::Rewire { link_id: active, .. }) if active == &wire.link_id
            );
            let color = if rewiring {
                FAINT
            } else if selected {
                ACCENT
            } else if hovered {
                tone_color(wire.color)
            } else {
                tone_color(wire.color)
            };
            let width = if rewiring {
                1.3
            } else if selected {
                2.8
            } else if hovered {
                2.4
            } else {
                2.0
            };
            let painted_from = CanvasPoint::new(
                f32::from(origin.x) + from.x,
                f32::from(origin.y) + from.y - scroll,
            );
            let painted_to = CanvasPoint::new(
                f32::from(origin.x) + to.x,
                f32::from(origin.y) + to.y - scroll,
            );
            paint_wire_path(
                window,
                painted_from,
                painted_to,
                prepaint.scene.narrow,
                rgb(color),
                width,
                rewiring,
            );
            if wire.has_note && !rewiring {
                let (control_a, control_b) =
                    wire_curve_control_points(from, to, prepaint.scene.narrow);
                let midpoint = cubic_point(from, control_a, control_b, to, 0.5);
                let dot = CanvasPoint::new(
                    f32::from(origin.x) + midpoint.x,
                    f32::from(origin.y) + midpoint.y - scroll,
                );
                if let Some(path) = circle_path(dot, 3.5) {
                    window.paint_path(path, rgb(tone_color(wire.color)));
                }
            }
        }

        for code in &prepaint.scene.code_cards {
            let rect = CanvasRect::new(
                f32::from(origin.x) + code.rect.x,
                f32::from(origin.y) + code.rect.y - scroll,
                code.rect.width,
                code.rect.height,
            );
            if rect.bottom() < f32::from(bounds.top()) || rect.y > f32::from(bounds.bottom()) {
                continue;
            }
            paint_round_rect(
                window,
                rect,
                10.0,
                Some(tokens::SIDEBAR),
                Some((border, 1.2, false)),
            );
            let port = CanvasPoint::new(
                f32::from(origin.x) + code.input_port.x,
                f32::from(origin.y) + code.input_port.y - scroll,
            );
            let target_active = matches!(
                &prepaint.drag,
                Some(CanvasDrag::Wire {
                    target: Some(CanvasWireEnd::Code(key)),
                    ..
                }) if key == &code.key
            ) || matches!(
                &prepaint.drag,
                Some(CanvasDrag::Rewire {
                    endpoint: CanvasWireEnd::Code(_),
                    target: Some(CanvasWireEnd::Code(key)),
                    ..
                }) if key == &code.key
            );
            if let Some(path) = circle_path(port, if target_active { 6.0 } else { 4.5 }) {
                window.paint_path(path, rgb(if target_active { ACCENT } else { FAINT }));
            }
        }

        for region in &prepaint.scene.regions {
            let content_rect = preview_rect_for_region(&prepaint.drag, &region.id, region.rect);
            let rect = CanvasRect::new(
                f32::from(origin.x) + content_rect.x,
                f32::from(origin.y) + content_rect.y - scroll,
                content_rect.width,
                content_rect.height,
            );
            if rect.bottom() < f32::from(bounds.top()) || rect.y > f32::from(bounds.bottom()) {
                continue;
            }
            let selected = prepaint.selected_region.as_deref() == Some(region.id.as_str())
                && prepaint.selected_link.is_none();
            let hovered = matches!(
                &prepaint.hover,
                Some(CanvasHit::Region { id }) if id == &region.id
            );
            let tone = tone_color(region.color);
            let fill_color = if region.stale {
                tokens::BG
            } else if selected {
                ACCENT_SOFT
            } else {
                PANEL
            };
            paint_round_rect(window, rect, CANVAS_CARD_RADIUS, Some(fill_color), None);
            let border_color = if selected {
                rgb(ACCENT)
            } else if region.stale {
                rgb(WARN)
            } else if hovered {
                rgb(tone)
            } else {
                border
            };
            let border_width = if selected { 2. } else { 1. };
            paint_round_rect(
                window,
                rect,
                CANVAS_CARD_RADIUS,
                None,
                Some((border_color, border_width, region.stale)),
            );
            if region.parent_id.is_some() {
                let inset = CanvasRect::new(
                    rect.x + 5.0,
                    rect.y + 5.0,
                    rect.width - 10.0,
                    rect.height - 10.0,
                );
                paint_round_rect(window, inset, 5.0, None, Some((rgb(tone), 1.0, false)));
            }
            let edit = CanvasRect::new(
                f32::from(origin.x) + content_rect.right() - 72.0,
                f32::from(origin.y) + content_rect.y + 9.0 - scroll,
                58.0,
                22.0,
            );
            paint_round_rect(
                window,
                edit,
                6.0,
                Some(if selected { ACCENT_SOFT } else { tokens::BG }),
                Some((if selected { rgb(ACCENT) } else { border }, 1.0, false)),
            );
            let mut edit_label = shape_canvas_text(
                window,
                ui_font(),
                if region.summary.trim().is_empty() {
                    "添加摘要"
                } else {
                    "编辑摘要"
                },
                tokens::CAPTION,
                if selected { ACCENT } else { MUTED },
                54.0,
                1,
                false,
            );
            if let Some(line) = edit_label.pop() {
                let _ = line.paint(
                    point(px(edit.x + 6.0), px(edit.y + 3.0)),
                    px(16.0),
                    gpui::TextAlign::Left,
                    Some(Bounds::new(
                        point(px(edit.x), px(edit.y)),
                        size(px(edit.width), px(edit.height)),
                    )),
                    window,
                    cx,
                );
            }
            let port = CanvasPoint::new(
                f32::from(origin.x) + region_output_port(content_rect, prepaint.scene.narrow).x,
                f32::from(origin.y) + region_output_port(content_rect, prepaint.scene.narrow).y
                    - scroll,
            );
            let port_hover = matches!(
                &prepaint.hover,
                Some(CanvasHit::Port { region_id }) if region_id == &region.id
            ) || matches!(
                &prepaint.drag,
                Some(CanvasDrag::Wire {
                    target: Some(CanvasWireEnd::Region(id)),
                    ..
                }) if id == &region.id
            ) || matches!(
                &prepaint.drag,
                Some(CanvasDrag::Rewire {
                    endpoint: CanvasWireEnd::Region(_),
                    target: Some(CanvasWireEnd::Region(id)),
                    ..
                }) if id == &region.id
            );
            if let Some(path) = circle_path(port, if selected || port_hover { 6.0 } else { 4.5 }) {
                window.paint_path(path, rgb(tone));
            }
            if selected {
                for corner in CANVAS_CORNERS {
                    let point_on_corner = corner.point(rect);
                    let handle =
                        CanvasRect::new(point_on_corner.x - 4.0, point_on_corner.y - 4.0, 8.0, 8.0);
                    window.paint_quad(fill(
                        Bounds::new(
                            point(px(handle.x), px(handle.y)),
                            size(px(handle.width), px(handle.height)),
                        ),
                        rgb(PANEL),
                    ));
                    paint_round_rect(window, handle, 2.0, None, Some((rgb(ACCENT), 1.5, false)));
                }
            }
            if matches!(
                &prepaint.drag,
                Some(CanvasDrag::Move {
                    nest_mode: true,
                    drop_parent: Some(parent),
                    ..
                }) if parent == &region.id
            ) {
                paint_round_rect(
                    window,
                    rect.inset(-3.0),
                    CANVAS_CARD_RADIUS + 3.0,
                    None,
                    Some((rgb(ACCENT), 2.4, false)),
                );
            }
        }

        for note in &prepaint.scene.notes {
            let content_rect = preview_rect_for_note(&prepaint.drag, &note.link_id, note.rect);
            let rect = CanvasRect::new(
                f32::from(origin.x) + content_rect.x,
                f32::from(origin.y) + content_rect.y - scroll,
                content_rect.width,
                content_rect.height,
            );
            if rect.bottom() < f32::from(bounds.top()) || rect.y > f32::from(bounds.bottom()) {
                continue;
            }
            let selected = prepaint.selected_link.as_deref() == Some(note.link_id.as_str());
            let hovered = matches!(
                &prepaint.hover,
                Some(CanvasHit::LinkNote { link_id }) if link_id == &note.link_id
            );
            paint_round_rect(
                window,
                rect,
                CANVAS_CARD_RADIUS,
                Some(if selected { ACCENT_SOFT } else { PANEL }),
                Some((
                    if selected {
                        rgb(ACCENT)
                    } else if hovered {
                        rgb(tone_color(note.color))
                    } else {
                        border
                    },
                    if selected { 2.0 } else { 1.3 },
                    false,
                )),
            );
            let edit = CanvasRect::new(
                f32::from(origin.x) + content_rect.x + 10.0,
                f32::from(origin.y) + content_rect.bottom() - 30.0 - scroll,
                64.0,
                22.0,
            );
            paint_round_rect(
                window,
                edit,
                6.0,
                Some(tokens::BG),
                Some((border, 1.0, false)),
            );
            let mut label = shape_canvas_text(
                window,
                ui_font(),
                if note.text.trim().is_empty() {
                    "添加批注"
                } else {
                    "编辑批注"
                },
                tokens::CAPTION,
                MUTED,
                60.0,
                1,
                false,
            );
            if let Some(line) = label.pop() {
                let _ = line.paint(
                    point(px(edit.x + 6.0), px(edit.y + 3.0)),
                    px(16.0),
                    gpui::TextAlign::Left,
                    Some(Bounds::new(
                        point(px(edit.x), px(edit.y)),
                        size(px(edit.width), px(edit.height)),
                    )),
                    window,
                    cx,
                );
            }
            if selected {
                let handle = CanvasCorner::BottomRight.point(rect);
                let handle_rect = CanvasRect::new(handle.x - 4.0, handle.y - 4.0, 8.0, 8.0);
                paint_round_rect(
                    window,
                    handle_rect,
                    2.0,
                    Some(PANEL),
                    Some((rgb(ACCENT), 1.5, false)),
                );
            }
        }

        if let Some(drag) = &prepaint.drag {
            match drag {
                CanvasDrag::Move {
                    target,
                    original_rect,
                    preview_rect,
                    moved: true,
                    ..
                } => {
                    let original = CanvasRect::new(
                        f32::from(origin.x) + original_rect.x,
                        f32::from(origin.y) + original_rect.y - scroll,
                        original_rect.width,
                        original_rect.height,
                    );
                    paint_round_rect(
                        window,
                        original,
                        CANVAS_CARD_RADIUS,
                        None,
                        Some((rgb(FAINT), 1.2, true)),
                    );
                    let preview = CanvasRect::new(
                        f32::from(origin.x) + preview_rect.x,
                        f32::from(origin.y) + preview_rect.y - scroll,
                        preview_rect.width,
                        preview_rect.height,
                    );
                    paint_round_rect(
                        window,
                        preview,
                        4.0,
                        None,
                        Some((
                            match target {
                                CanvasTarget::Region { .. } => rgb(ACCENT),
                                CanvasTarget::LinkNote { .. } => rgb(tone_color(2)),
                            },
                            2.4,
                            false,
                        )),
                    );
                }
                CanvasDrag::Resize {
                    preview_rect,
                    moved: true,
                    ..
                } => {
                    let preview = CanvasRect::new(
                        f32::from(origin.x) + preview_rect.x,
                        f32::from(origin.y) + preview_rect.y - scroll,
                        preview_rect.width,
                        preview_rect.height,
                    );
                    paint_round_rect(
                        window,
                        preview,
                        CANVAS_CARD_RADIUS,
                        None,
                        Some((rgb(ACCENT), 2.2, false)),
                    );
                }
                CanvasDrag::Wire {
                    origin: wire_origin,
                    start,
                    current,
                    target,
                    existing_link,
                    rejected,
                    ..
                } => {
                    let (from_content, to_content) = match (wire_origin, target) {
                        (CanvasWireEnd::Region(region_id), Some(CanvasWireEnd::Code(code_key))) => {
                            (
                                prepaint
                                    .scene
                                    .region(region_id)
                                    .map_or(*start, |region| region.output_port),
                                prepaint
                                    .scene
                                    .code(code_key)
                                    .map_or(*current, |code| code.input_port),
                            )
                        }
                        (CanvasWireEnd::Code(code_key), Some(CanvasWireEnd::Region(region_id))) => {
                            (
                                prepaint
                                    .scene
                                    .region(region_id)
                                    .map_or(*current, |region| region.output_port),
                                prepaint
                                    .scene
                                    .code(code_key)
                                    .map_or(*start, |code| code.input_port),
                            )
                        }
                        (CanvasWireEnd::Region(_), _) => (*start, *current),
                        (CanvasWireEnd::Code(code_key), _) => {
                            let code_port = prepaint
                                .scene
                                .code(code_key)
                                .map_or(*start, |code| code.input_port);
                            (*current, code_port)
                        }
                    };
                    let from = CanvasPoint::new(
                        f32::from(origin.x) + from_content.x,
                        f32::from(origin.y) + from_content.y - scroll,
                    );
                    let to = CanvasPoint::new(
                        f32::from(origin.x) + to_content.x,
                        f32::from(origin.y) + to_content.y - scroll,
                    );
                    let valid = target.is_some() && existing_link.is_none() && rejected.is_none();
                    let color = if rejected.is_some() {
                        ERROR
                    } else if valid {
                        ACCENT
                    } else {
                        MUTED
                    };
                    paint_wire_path(
                        window,
                        from,
                        to,
                        prepaint.scene.narrow,
                        rgb(color),
                        if valid { 2.2 } else { 2.0 },
                        !valid,
                    );
                    let endpoint = if matches!(wire_origin, CanvasWireEnd::Code(_)) {
                        from
                    } else {
                        to
                    };
                    if let Some(path) = circle_path(endpoint, if valid { 5.5 } else { 4.0 }) {
                        window.paint_path(path, rgb(if valid { ACCENT } else { MUTED }));
                    }
                }
                CanvasDrag::Rewire {
                    endpoint,
                    original_from,
                    original_to,
                    current,
                    target,
                    rejected,
                    ..
                } => {
                    let moving_content = match (endpoint, target.as_ref()) {
                        (CanvasWireEnd::Region(_), Some(CanvasWireEnd::Region(region_id))) => {
                            prepaint
                                .scene
                                .region(region_id)
                                .map_or(*current, |region| region.output_port)
                        }
                        (CanvasWireEnd::Code(_), Some(CanvasWireEnd::Code(code_key))) => prepaint
                            .scene
                            .code(code_key)
                            .map_or(*current, |code| code.input_port),
                        _ => *current,
                    };
                    let (region_content, code_content) = match endpoint {
                        CanvasWireEnd::Region(_) => (moving_content, *original_to),
                        CanvasWireEnd::Code(_) => (*original_from, moving_content),
                    };
                    let from = CanvasPoint::new(
                        f32::from(origin.x) + region_content.x,
                        f32::from(origin.y) + region_content.y - scroll,
                    );
                    let to = CanvasPoint::new(
                        f32::from(origin.x) + code_content.x,
                        f32::from(origin.y) + code_content.y - scroll,
                    );
                    let valid = target.is_some() && rejected.is_none();
                    let color = if rejected.is_some() {
                        ERROR
                    } else if valid {
                        ACCENT
                    } else {
                        MUTED
                    };
                    paint_wire_path(
                        window,
                        from,
                        to,
                        prepaint.scene.narrow,
                        rgb(color),
                        if valid { 2.2 } else { 2.0 },
                        !valid,
                    );
                    let moving_endpoint = match endpoint {
                        CanvasWireEnd::Region(_) => from,
                        CanvasWireEnd::Code(_) => to,
                    };
                    if let Some(path) = circle_path(moving_endpoint, if valid { 5.5 } else { 4.0 })
                    {
                        window.paint_path(
                            path,
                            rgb(if rejected.is_some() {
                                ERROR
                            } else if valid {
                                ACCENT
                            } else {
                                MUTED
                            }),
                        );
                    }
                }
                _ => {}
            }
        }

        for text in &prepaint.texts {
            paint_text_block(window, cx, origin, scroll, text, None);
        }
        if let Some(hint) = &prepaint.empty_hint {
            paint_text_block(window, cx, origin, scroll, hint, None);
        }
        if let Some(feedback) = &prepaint.feedback {
            paint_text_block(window, cx, origin, scroll, feedback, None);
        }

        let max_scroll = prepaint.scene.max_scroll();
        if max_scroll > 0.0 && bounds.size.height >= px(44.) {
            let viewport_height = f32::from(bounds.size.height);
            let track = CanvasRect::new(
                f32::from(origin.x) + f32::from(bounds.size.width) - 9.0,
                f32::from(origin.y) + 8.0,
                4.0,
                viewport_height - 16.0,
            );
            paint_round_rect(window, track, 2.0, Some(tokens::BG), None);
            let thumb_height = (track.height * (viewport_height / prepaint.scene.content_height))
                .clamp(28.0, track.height);
            let thumb_y = track.y + (track.height - thumb_height) * (scroll / max_scroll);
            paint_round_rect(
                window,
                CanvasRect::new(track.x, thumb_y, track.width, thumb_height),
                2.0,
                Some(FAINT),
                None,
            );
        }
    });
}
