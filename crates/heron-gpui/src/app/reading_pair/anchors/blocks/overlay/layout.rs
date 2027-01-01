use super::plan::*;
use super::*;

impl Overlay {
    pub(in crate::app::reading_pair::anchors) fn layout(
        app: &HeronApp,
        layout: PageLayout,
        badges: &mut parameters::Badges,
        window: &mut Window,
    ) -> Option<Self> {
        let anchors = &app.reading_pair.as_ref()?.anchors;
        let file = &app.session.as_ref()?.registry().file;
        let editor = app.editor.as_ref()?;
        let mut overlay = Self::default();
        let mut code_ports: HashMap<FrameKey, FrameGroup> = HashMap::new();
        let layouts = &app.editor_visible_layouts;
        if editor.dirty() || app.editor_error.is_some() || app.editor_marked_range.is_some() {
            return Some(overlay);
        }
        let resize_preview = anchors.blocks.code_resize.as_ref().and_then(|resize| {
            let preview = resize.preview.as_ref()?;
            let bounds = app.visible_code_bounds(&preview.code)?;
            Some((resize.frame.clone(), preview.code.clone(), bounds))
        });
        let visible_rows = match (layouts.first(), layouts.last()) {
            (Some((first, _)), Some((last, _))) => Some((
                app.editor_wrap.row(*first).start.line as u32 + 1,
                app.editor_wrap.row(*last).start.line as u32 + 1,
            )),
            _ => None,
        };
        if let (Some((first, _)), Some((last, _))) = (layouts.first(), layouts.last()) {
            let first = app.editor_wrap.row(*first).start.line as u32 + 1;
            let last = app.editor_wrap.row(*last).start.line as u32 + 1;
            let blocks = &anchors.blocks.code;
            let start = blocks.partition_point(|(_, end, _)| *end < first);
            for &(_, _, index) in blocks[start..]
                .iter()
                .take_while(|(line, _, _)| *line <= last)
            {
                let block = file.code_blocks.get(index)?;
                let color = PALETTE[block.color as usize % PALETTE.len()];
                let active = anchors.blocks.selected_code.as_ref() == Some(&block.id);
                let frame = FrameKey::from_anchor(&block.code);
                if let Some(group) = code_ports.get_mut(&frame) {
                    overlay.activate_group(group, active);
                    continue;
                }
                if app.cached_code_match(&block.id, &block.code) {
                    let preview = resize_preview.as_ref().filter(|(key, _, _)| key == &frame);
                    let display = preview
                        .map(|(_, code, _)| code.clone())
                        .unwrap_or_else(|| block.code.clone());
                    let bounds = preview
                        .map(|(_, _, bounds)| *bounds)
                        .or_else(|| app.visible_code_bounds(&block.code));
                    if let Some(bounds) = bounds {
                        let center = point(
                            app.editor_scroll.bounds().left() + px(12.),
                            bounds.top()
                                + bounds.size.height.min(px(app.editor_wrap.row_height())) * 0.5,
                        );
                        let mut group = overlay.add_group(
                            file,
                            frame.clone(),
                            &block.id,
                            bounds,
                            center,
                            color,
                            active,
                            true,
                            block.code.start,
                        );
                        group.resize = Some((block.code.clone(), display));
                        code_ports.insert(frame, group);
                    }
                }
            }
        }
        let mut paper_ports: HashMap<FrameKey, FrameGroup> = HashMap::new();
        let mut route = app.paper_port_router(layout);
        for ((region_idx, link_idx), area, link, color) in app.page_wire_links() {
            let paper = layout.area(area).intersect(&layout.visible);
            if paper.is_empty()
                || app.snapshot_ui.checkpoint_blocks(&link.id)
                || app.stale_parameter(&link.id)
            {
                continue;
            }
            if anchors.parameters.numbered(&link.id) {
                if let Some(label) = app.reading_label(&link.id) {
                    badges.paper(link, label, paper);
                }
                continue;
            }
            let checkpoint =
                app.snapshot_ui
                    .checkpoint_source(&link.id, &link.code.path, editor.file_hash());
            if checkpoint.is_some_and(|(_, verified)| !verified) {
                continue;
            }
            let region = link.region_id.as_deref()?;
            let paper_frame = FrameKey::Region(region.to_owned());
            if !paper_ports.contains_key(&paper_frame) {
                let binding = ports::link_port_key(file, link, true);
                let center = point(paper.right(), route(paper, link, &binding));
                let active = app.selected_region.as_deref() == Some(region);
                let group = overlay.add_group(
                    file,
                    paper_frame.clone(),
                    region,
                    paper,
                    center,
                    color,
                    active,
                    true,
                    0,
                );
                paper_ports.insert(paper_frame.clone(), group);
            } else if app.selected_region.as_deref() == Some(region) {
                let group = paper_ports
                    .get_mut(&paper_frame)
                    .expect("paper frame group exists");
                overlay.activate_group(group, true);
            }
            let paper_key = ports::link_port_key(file, link, true);
            let paper = paper_ports[&paper_frame].port(&paper_key);
            let active = app.selected_link.as_ref() == Some(&link.id);
            let code_key = ports::link_port_key(file, link, false);
            let (start, end) = app.snapshot_ui.checkpoint_lines(link);
            let code = if checkpoint.is_some() || app.showing_copy_edit(&link.id) {
                let moved = CodeAnchor {
                    start,
                    end,
                    ..link.code.clone()
                };
                app.visible_code_bounds(&moved).map(|bounds| {
                    let center = point(
                        app.editor_scroll.bounds().left() + px(12.),
                        bounds.top()
                            + bounds.size.height.min(px(app.editor_wrap.row_height())) * 0.5,
                    );
                    let group = overlay.add_group(
                        file,
                        code_key.frame.clone(),
                        &link.id,
                        bounds,
                        center,
                        color,
                        active,
                        false,
                        moved.start,
                    );
                    group.port(&code_key)
                })
            } else if let Some(group) = code_ports.get_mut(&code_key.frame) {
                overlay.activate_group(group, active);
                Some(group.port(&code_key))
            } else {
                let preview = resize_preview
                    .as_ref()
                    .filter(|(key, _, _)| key == &code_key.frame);
                if app.cached_code_match(&link.id, &link.code)
                    && (app.visible_code_bounds(&link.code).is_some() || preview.is_some())
                {
                    let display = preview
                        .map(|(_, code, _)| code.clone())
                        .unwrap_or_else(|| link.code.clone());
                    let bounds = preview
                        .map(|(_, _, bounds)| *bounds)
                        .or_else(|| app.visible_code_bounds(&link.code));
                    bounds.map(|bounds| {
                        let center = point(
                            app.editor_scroll.bounds().left() + px(12.),
                            bounds.top()
                                + bounds.size.height.min(px(app.editor_wrap.row_height())) * 0.5,
                        );
                        let mut group = overlay.add_group(
                            file,
                            code_key.frame.clone(),
                            &link.id,
                            bounds,
                            center,
                            color,
                            active,
                            true,
                            link.code.start,
                        );
                        group.resize = Some((link.code.clone(), display));
                        let index = group.port(&code_key);
                        code_ports.insert(code_key.frame.clone(), group);
                        index
                    })
                } else {
                    None
                }
            };
            if code.is_none()
                && app
                    .session
                    .as_ref()
                    .is_some_and(|session| session.stroke_mode() == StrokeMode::All)
            {
                let same_file = app.reading_pair.as_ref()?.path == link.code.path;
                let above = visible_rows.is_some_and(|(first, _)| link.code.end < first);
                let below = visible_rows.is_some_and(|(_, last)| link.code.start > last);
                let missing =
                    !same_file || (app.cached_code_match(&link.id, &link.code) && (above || below));
                if missing {
                    let label = if same_file {
                        format!("{} L{}", if above { "↑" } else { "↓" }, link.code.start)
                    } else {
                        HeronApp::other_code_label(&link.code.path, link.code.start)
                    };
                    let color = overlay.ports[paper].color;
                    overlay.leads.push(Lead {
                        hit: AssociationHit::at(app.session.as_ref()?, region_idx, link_idx),
                        paper,
                        label,
                        color,
                    });
                }
            }
            if let Some(code) = code {
                overlay.ports[paper].active |= active;
                overlay.ports[code].active |= active;
                let wire_color = overlay.ports[paper].color;
                overlay.wires.push(Wire {
                    id: link.id.clone(),
                    paper,
                    code,
                    active,
                    stroke: Stroke::Full,
                    color: wire_color,
                });
            }
        }
        for &index in &anchors.blocks.regions {
            let region = file.regions.get(index)?;
            let bounds = layout
                .area(anchors.displayed_area(region)?)
                .intersect(&layout.visible);
            if bounds.is_empty() {
                continue;
            }
            if let Some((_, index)) = anchors.parameters.remote(&region.id) {
                let link = file.links.get(index)?;
                if let Some(label) = app.paper_label(link) {
                    badges.paper(link, label, bounds);
                }
                continue;
            }
            let color = PALETTE[region.color.unwrap_or_default() as usize % PALETTE.len()];
            let frame = FrameKey::Region(region.id.clone());
            if paper_ports.contains_key(&frame) {
                let group = paper_ports
                    .get_mut(&frame)
                    .expect("paper frame group exists");
                overlay.activate_group(
                    group,
                    app.selected_region.as_deref() == Some(region.id.as_str()),
                );
                continue;
            }
            let group = overlay.add_group(
                file,
                frame.clone(),
                &region.id,
                bounds,
                point(bounds.right(), bounds.center().y),
                color,
                app.selected_region.as_deref() == Some(region.id.as_str()),
                true,
                0,
            );
            paper_ports.insert(frame, group);
        }
        for frame_link in &file.frame_links {
            let from_frame = FrameKey::Region(frame_link.from_region_id.clone());
            let to_frame = FrameKey::Region(frame_link.to_region_id.clone());
            let from = paper_ports.contains_key(&from_frame).then(|| {
                let key = match &frame_link.from_port {
                    Some(port) => PortKey::custom(from_frame.clone(), port.clone()),
                    None => PortKey::auto(from_frame.clone()),
                };
                overlay
                    .find_port(&key)
                    .filter(|index| overlay.ports[*index].enabled)
            });
            let to = paper_ports.contains_key(&to_frame).then(|| {
                let key = match &frame_link.to_port {
                    Some(port) => PortKey::custom(to_frame.clone(), port.clone()),
                    None => PortKey::auto(to_frame.clone()),
                };
                overlay
                    .find_port(&key)
                    .filter(|index| overlay.ports[*index].enabled)
            });
            if let (Some(Some(from)), Some(Some(to))) = (from, to) {
                let active = app.selected_frame_link.as_deref() == Some(frame_link.id.as_str());
                overlay.ports[from].active |= active;
                overlay.ports[to].active |= active;
                let wire_color = frame_wire_color(frame_link.color);
                overlay.wires.push(Wire {
                    id: frame_link.id.clone(),
                    paper: from,
                    code: to,
                    active,
                    stroke: Stroke::Full,
                    color: wire_color,
                });
            }
        }
        overlay.crowded = overlay.ports.len() > 3 && app.crowded_page(layout);
        // Resolve the nearest visible source row before comparing exits. The
        // centre of a long source range can be hundreds of pixels away and
        // make a clear horizontal connection look more costly than a detour.
        overlay.land_on_source_rows(
            app.editor_scroll.bounds(),
            app.editor_scroll_offset,
            app.editor_wrap.row_height(),
        );
        let temporary = anchors.blocks.temporary_exit();
        planner::place(
            app,
            layout,
            &mut overlay.ports,
            &overlay.keys,
            &overlay.wires,
            |port| {
                temporary
                    .filter(|(id, _)| *id == port.endpoint.id)
                    .map(|(_, side)| side)
                    .or_else(|| app.desk.paper_exits.get(&port.endpoint.id).copied())
            },
        );
        ports::spread_paper_ports_keyed(
            &mut overlay.ports,
            &overlay.keys,
            app.frame_paper_spread(),
        );
        // A nested passage may have moved away from a neighbouring dot. Use
        // its final exit for routing, drawing and pointer hit testing alike.
        overlay.land_on_source_rows(
            app.editor_scroll.bounds(),
            app.editor_scroll_offset,
            app.editor_wrap.row_height(),
        );
        ports::spread_code_ports_keyed(
            &mut overlay.ports,
            Some(&overlay.keys),
            app.editor_scroll.bounds(),
        );
        if let Some((key, center)) = app
            .wire_drag()
            .and_then(|drag| overlay.custom_move_preview(drag))
        {
            if let Some(index) = overlay.find_port(&key) {
                overlay.ports[index].center = center;
            }
        }
        overlay.wires.sort_by_key(|wire| wire.active);
        let mode = app.session.as_ref()?.stroke_mode();
        overlay.plan_strokes(
            mode,
            app.selected_region.as_deref(),
            &anchors.blocks.parents,
        );
        overlay.plan_routes(app, layout, mode);
        overlay.plan_bundles(app, mode, window);
        let enabled = !app.editing_paper_note()
            && !app.research_copy_open()
            && !app.pair_menu_open()
            && anchors.draft.is_none()
            && anchors.paper_queue.is_none()
            && anchors.adjustment.is_none()
            && anchors.blocks.pending.is_none()
            && (anchors.blocks.operation.is_none()
                || app.replacing_wire().is_some()
                || app.pending_port_connect().is_some()
                || app.frame_rewire_pending().is_some());
        // Keep the visual endpoints stable while a gesture owns the pointer or
        // a write is pending. Only enabled ports receive interactive hitboxes.
        overlay.passive_ports = anchors.adjustment.is_some() || anchors.blocks.pending.is_some();
        let shared = if enabled || overlay.passive_ports {
            overlay.shared_ports(&anchors.blocks)
        } else {
            Vec::new()
        };
        if !anchors.parameters.is_empty()
            || shared
                .iter()
                .any(|&(index, _)| overlay.ports[index].endpoint.paper)
        {
            badges.reserve_ports(app, layout, overlay.ports.iter().map(counts::obstacle));
        }
        for wire in &overlay.wires {
            overlay.ports[wire.code].color = overlay.ports[wire.paper].color;
            let code = &overlay.ports[wire.code];
            badges.reserve_wire(overlay.route(wire).obstacles(), code.bounds);
        }
        overlay.wire_tool = app.wire_ready();
        overlay.offer_sides = enabled && overlay.wire_tool && anchors.blocks.offering_sides();
        if overlay.offer_sides {
            app.reserve_margin_cards(layout.page, &mut overlay.side_obstacles);
        }
        if enabled
            && (app.replacing_wire().is_some()
                || app.pending_port_connect().is_some()
                || app.frame_rewire_pending().is_some()
                || overlay.wire_tool)
        {
            for bounds in [layout.visible, app.editor_scroll.bounds()] {
                overlay
                    .targets
                    .push(window.insert_hitbox(bounds, HitboxBehavior::Normal));
            }
        }
        if enabled && !anchors.blocks.busy() && mode != StrokeMode::Hidden {
            // Auto/Focus 随时保留悬停提亮；All 只在有非满墨线时才需要预览。
            overlay.preview_strokes =
                overlay.progressive || overlay.wires.iter().any(|wire| wire.stroke != Stroke::Full);
            if overlay
                .wires
                .iter()
                .any(|wire| wire.stroke != Stroke::Omitted)
            {
                let viewport = app.editor_scroll.bounds();
                let strip = if overlay.wire_tool {
                    Bounds::from_corners(
                        point(
                            layout.visible.left(),
                            layout.visible.top().min(viewport.top()),
                        ),
                        point(
                            viewport.left() + px(24.),
                            viewport.bottom().max(layout.visible.bottom()),
                        ),
                    )
                } else {
                    Bounds::new(
                        viewport.origin - point(px(12.), px(0.)),
                        size(px(24.), viewport.size.height),
                    )
                };
                overlay.strip = Some(window.insert_hitbox(strip, HitboxBehavior::Normal));
            }
        }
        let check_stickies = enabled && app.collecting_sticky_obstacles();
        let active_resize = anchors
            .blocks
            .code_resize
            .as_ref()
            .map(|resize| resize.frame.clone());
        let resize_ready =
            enabled && active_resize.is_none() && app.port_edit_blocked("调整代码框").is_none();
        for (frame, group) in &code_ports {
            let active_here = active_resize.as_ref() == Some(frame);
            if active_resize.is_some() && !active_here {
                continue;
            }
            if active_resize.is_none() && !resize_ready {
                continue;
            }
            let Some((_, display)) = &group.resize else {
                continue;
            };
            let (top, bottom) = app.code_frame_resize_edges(display);
            let viewport = app.editor_scroll.bounds();
            for (edge_y, edge) in [(top, ResizeEdge::Top), (bottom, ResizeEdge::Bottom)] {
                let Some(edge_y) = edge_y else {
                    continue;
                };
                if let Some((bar, hit)) =
                    code_resize::code_resize_band(group.bounds, edge_y, edge, viewport)
                {
                    overlay.resize_bands.push(ResizeBand {
                        frame: frame.clone(),
                        edge,
                        bar,
                        hit,
                    });
                }
            }
        }
        overlay.resize_hovered = overlay.resize_hover_at(window.mouse_position());
        for (frame, group) in &code_ports {
            let Some((original, _)) = &group.resize else {
                continue;
            };
            let active_here = active_resize.as_ref() == Some(frame);
            let hovered_here = overlay
                .resize_hovered
                .as_ref()
                .is_some_and(|(hovered, _)| hovered == frame);
            if !(active_here || (resize_ready && (group.active || hovered_here))) {
                continue;
            }
            let bands: Vec<_> = overlay
                .resize_bands
                .iter()
                .filter(|band| band.frame == *frame)
                .cloned()
                .collect();
            for band in bands {
                let hitbox = window.insert_hitbox(band.hit, HitboxBehavior::Normal);
                if check_stickies {
                    app.record_sticky_obstacle(
                        hitbox.bounds.intersect(&hitbox.content_mask.bounds),
                    );
                }
                overlay.resize_handles.push(ResizeHandle {
                    endpoint_id: group.endpoint.id.clone(),
                    anchor: original.clone(),
                    frame: frame.clone(),
                    edge: band.edge,
                    bar: band.bar,
                    bounds: group.bounds,
                    hitbox,
                    // A saved block may have a different palette entry from
                    // the active wire, especially after a block-to-block drag.
                    color: overlay
                        .wires
                        .iter()
                        .rev()
                        .find(|wire| wire.active && group.indices().any(|i| i == wire.code))
                        .map_or(group.color, |wire| overlay.ports[wire.code].color),
                });
            }
        }
        for (index, port) in overlay.ports.iter().enumerate() {
            badges.reserve_frame(port.bounds);
            if port.enabled && enabled {
                let mut area = port.hit_area();
                if port.endpoint.paper {
                    area = area.intersect(&layout.visible.dilate(px(6.)));
                } else {
                    area = area.intersect(&app.editor_scroll.bounds());
                }
                let hitbox = window.insert_hitbox(area, HitboxBehavior::Normal);
                if check_stickies {
                    app.record_sticky_obstacle(
                        hitbox.bounds.intersect(&hitbox.content_mask.bounds),
                    );
                }
                overlay.handles.push((index, hitbox));
                overlay.port_hit_areas.push(area);
            }
        }
        if !shared.is_empty() {
            overlay.place_counts(app, layout, badges, &shared);
            if enabled {
                for label in &overlay.counts {
                    let hitbox = window.insert_hitbox(label.rect, HitboxBehavior::Normal);
                    if check_stickies {
                        app.record_sticky_obstacle(label.rect);
                    }
                    overlay.handles.push((label.index, hitbox));
                }
            }
        }
        Some(overlay)
    }
}
