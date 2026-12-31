use super::*;
use code_resize::{ResizeBand, ResizeEdge, ResizeHandle};
use density::Stroke;
use gpui::{CursorStyle, Hitbox, HitboxBehavior};
use heron_app::session::associations::Hit as AssociationHit;
use heron_app::StrokeMode;
use heron_domain::links::LinksFile;
use paths::Curve;
use ports::{CustomPortSelection, Endpoint, FrameKey, Port, PortKey};

mod counts;
mod feedback;
mod landing;
mod replay;
pub(in crate::app::reading_pair::anchors) use feedback::Callout;
pub(super) use feedback::Glyph;
pub(super) use feedback::Snap;
pub(super) use replay::WireLayer;

#[derive(Default)]
pub(in crate::app::reading_pair::anchors) struct Overlay {
    pub(super) bundle_plan: bundle::Plan,
    pub(super) bundle_handles: Vec<(usize, Hitbox)>,
    pub(super) bundling: bool,
    pub(super) bundle_routes: HashMap<String, Route>,
    pub(super) merged_ids: std::collections::HashSet<String>,
    pub(super) ports: Vec<Port>,
    pub(super) keys: Vec<PortKey>,
    pub(super) wires: Vec<Wire>,
    detours: HashMap<(PortKey, PortKey), Route>,
    pub(super) review: Option<Route>,
    pub(super) handles: Vec<(usize, Hitbox)>,
    port_hit_areas: Vec<Bounds<Pixels>>,
    pub(super) strip: Option<Hitbox>,
    pub(super) wire_tool: bool,
    pub(super) offer_sides: bool,
    pub(super) side_obstacles: Vec<Bounds<Pixels>>,
    pub(super) targets: Vec<Hitbox>,
    pub(super) preview_strokes: bool,
    pub(super) related: Vec<bool>,
    pub(super) progressive: bool,
    crowded: bool,
    passive_ports: bool,
    counts: Vec<counts::Label>,
    code_lines: Vec<u32>,
    prepared: Option<(Range<usize>, AnyElement)>,
    pub(super) resize_handles: Vec<ResizeHandle>,
    pub(super) resize_bands: Vec<ResizeBand>,
    pub(super) resize_hovered: Option<(FrameKey, ResizeEdge)>,
    pub(super) leads: Vec<Lead>,
    destinations: Vec<Destination>,
}

pub(super) struct Lead {
    hit: Option<AssociationHit>,
    pub(super) paper: usize,
    pub(super) label: String,
    pub(super) color: u32,
}

pub(in crate::app) struct Destination {
    from: gpui::Point<Pixels>,
    to: gpui::Point<Pixels>,
    line: gpui::ShapedLine,
    bounds: Bounds<Pixels>,
    ink: gpui::Hsla,
    action: Option<(Hitbox, AssociationHit)>,
}

/// Stack endpoint rows in the gap, keeping them apart and inside the band.
fn place_lead_rows(preferred: &[f32], top: f32, bottom: f32, gap: f32) -> Vec<f32> {
    let mut order: Vec<usize> = (0..preferred.len()).collect();
    order.sort_by(|a, b| preferred[*a].total_cmp(&preferred[*b]));
    let mut rows = vec![top; preferred.len()];
    let mut cursor = top;
    for &index in &order {
        let y = preferred[index].max(cursor).min(bottom);
        rows[index] = y;
        cursor = y + gap;
    }
    let mut below = bottom;
    for &index in order.iter().rev() {
        rows[index] = rows[index].min(below);
        below = rows[index] - gap;
    }
    rows
}

impl HeronApp {
    /// A destination outside the open file names its file, never a fake range.
    pub(in crate::app) fn other_code_label(path: &str, line: u32) -> String {
        let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
        let count = name.chars().count();
        let tail: String = if count <= 12 {
            name.to_owned()
        } else {
            format!("…{}", name.chars().skip(count - 11).collect::<String>())
        };
        format!("{tail} L{line}")
    }

    /// Measure once during prepaint so the visible label and its hit area stay in sync.
    pub(in crate::app) fn prepare_destinations(
        leads: Vec<(gpui::Point<Pixels>, String, u32, Option<AssociationHit>)>,
        view: Bounds<Pixels>,
        window: &mut Window,
    ) -> Vec<Destination> {
        let mut prepared = Vec::with_capacity(leads.len());
        let top = view.top() + px(60.);
        let bottom = view.bottom() - px(10.);
        if leads.is_empty() || bottom < top + px(24.) {
            return prepared;
        }
        let mut pending = Vec::new();
        for (from, label, color, hit) in leads {
            if view.left() - from.x < px(56.) {
                continue;
            }
            let x = (view.left() - px(122.)).max(from.x + px(6.));
            pending.push((x, from.y, from, label, color, hit));
        }
        let preferred: Vec<f32> = pending
            .iter()
            .map(|(_, y, _, _, _, _)| f32::from(*y) + 23.)
            .collect();
        let gap = 19_f32.min(f32::from(bottom - top) / (preferred.len().max(2) - 1) as f32);
        let rows = place_lead_rows(&preferred, top.into(), bottom.into(), gap);
        for ((x, _, from, label, color, hit), row) in pending.into_iter().zip(rows) {
            let to = point(x, px(row));
            let ink = wire_ink(color, false, false);
            let mut font = window.text_style().font();
            font.weight = gpui::FontWeight::SEMIBOLD;
            let label: gpui::SharedString = label.into();
            let run = gpui::TextRun {
                len: label.len(),
                font,
                color: ink,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window
                .text_system()
                .shape_line(label, px(11.), &[run], None);
            let mut x = to.x + px(4.);
            if x + line.width() > view.left() - px(2.) {
                // Keep the label in the gap: slide it back towards the paper.
                x = (view.left() - px(2.) - line.width()).max(from.x + px(2.));
            }
            let bounds = Bounds::new(
                point(x - px(3.), to.y - px(9.)),
                size(line.width() + px(6.), px(18.)),
            );
            let action = hit.map(|target| {
                (
                    window.insert_hitbox(bounds, HitboxBehavior::BlockMouseExceptScroll),
                    target,
                )
            });
            prepared.push(Destination {
                from,
                to,
                line,
                bounds,
                ink,
                action,
            });
        }
        prepared
    }

    pub(in crate::app) fn paint_destinations(
        entity: &Entity<Self>,
        destinations: Vec<Destination>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        for Destination {
            from,
            to,
            line,
            bounds,
            ink,
            action,
        } in destinations
        {
            if let Some(path) = crate::app::canvas_ui::wire_path(
                crate::app::canvas::CanvasPoint::new(from.x.into(), from.y.into()),
                crate::app::canvas::CanvasPoint::new(to.x.into(), to.y.into()),
                true,
                1.25,
                false,
            ) {
                window.paint_path(path, ink.opacity(0.55));
            }
            let hovered = action
                .as_ref()
                .is_some_and(|(box_, _)| box_.is_hovered(window));
            window.paint_quad(fill(bounds, gpui::white().opacity(0.92)).corner_radii(px(2.)));
            if hovered {
                window.paint_quad(fill(bounds, ink.opacity(0.11)).corner_radii(px(2.)));
            }
            let _ = line.paint(
                bounds.origin + point(px(3.), px(2.)),
                px(14.),
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            );
            if let Some((hitbox, hit)) = action {
                window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
                let entity = entity.clone();
                window.on_mouse_event(move |event: &gpui::MouseDownEvent, phase, window, cx| {
                    if phase.bubble()
                        && event.button == gpui::MouseButton::Left
                        && hitbox.contains(&event.position)
                        && hitbox.is_hovered_at(event.position, window)
                    {
                        entity.update(cx, |app, cx| {
                            if app.shelf_cutting() {
                                app.shelf_toggle_cut(cx);
                            }
                            app.navigate_association(hit.clone(), Some(window), cx);
                        });
                        cx.stop_propagation();
                    }
                });
            }
        }
    }
}

struct FrameGroup {
    endpoint: Endpoint,
    bounds: Bounds<Pixels>,
    auto: usize,
    custom: Vec<(String, usize)>,
    active: bool,
    color: u32,
    resize: Option<(CodeAnchor, CodeAnchor)>,
}

impl FrameGroup {
    fn port(&self, key: &PortKey) -> usize {
        key.port
            .as_ref()
            .and_then(|port| {
                self.custom
                    .iter()
                    .find_map(|(id, index)| (id == port).then_some(*index))
            })
            .unwrap_or(self.auto)
    }

    fn indices(&self) -> impl Iterator<Item = usize> + '_ {
        std::iter::once(self.auto).chain(self.custom.iter().map(|(_, index)| *index))
    }
}

pub(super) struct Wire {
    pub(super) id: String,
    pub(super) paper: usize,
    pub(super) code: usize,
    pub(super) active: bool,
    pub(super) stroke: Stroke,
    pub(super) color: u32,
}

/// 框间线色：None = 默认钢灰（tokens::MUTED），Some(tone) = 8 档调色板。
/// 解析在渲染时进行，不写回数据库——默认色以后调整时，没选过色的线也跟着变是对的。
/// 越界档位（库里脏数据、或未来调色板变短）一律走默认色，绝不环绕到别的颜色。
pub(super) fn frame_wire_color(tone: Option<u8>) -> u32 {
    tone.and_then(|t| crate::app::PALETTE.get(usize::from(t)).copied())
        .unwrap_or(crate::app::design::tokens::MUTED)
}

pub(super) fn stroke_width(active: bool) -> f32 {
    if active {
        2.
    } else {
        1.5
    }
}

/// 线的墨水：默认线画满不透明，只靠提亮区分层级——选中线比静息线更实色，
/// 静息线提亮更多以退到背景里；预览态整体压淡。Auto/Focus 的渐进可见度在
/// 这个底色之上再乘不透明度（见 `density::wire_opacity`），几何与宽度不变。
pub(super) fn wire_ink(color: u32, active: bool, review: bool) -> gpui::Hsla {
    if review {
        return gpui::Hsla::from(rgb(color)).opacity(0.32);
    }
    let mut ink = rgb(color);
    let lift = if active { 0.12 } else { 0.24 };
    ink.r += (1. - ink.r) * lift;
    ink.g += (1. - ink.g) * lift;
    ink.b += (1. - ink.b) * lift;
    ink.into()
}

impl Overlay {
    pub(super) fn key(&self, index: usize) -> PortKey {
        self.keys
            .get(index)
            .cloned()
            .unwrap_or_else(|| PortKey::fallback(&self.ports[index].endpoint))
    }

    pub(super) fn find_port(&self, key: &PortKey) -> Option<usize> {
        self.ports
            .iter()
            .enumerate()
            .position(|(index, port)| port.enabled && &self.key(index) == key)
    }

    pub(super) fn key_pair(&self, wire: &Wire) -> (PortKey, PortKey) {
        (self.key(wire.paper), self.key(wire.code))
    }

    #[allow(dead_code)]
    pub(super) fn custom_selection(&self, index: usize) -> Option<CustomPortSelection> {
        let selection = self.port_selection(index)?;
        selection.key.port.as_ref()?;
        Some(selection)
    }

    pub(super) fn port_selection(&self, index: usize) -> Option<CustomPortSelection> {
        let port = self.ports.get(index)?;
        Some(CustomPortSelection {
            key: self.key(index),
            endpoint: port.endpoint.clone(),
        })
    }

    pub(super) fn is_frame_link(&self, wire: &Wire) -> bool {
        self.ports[wire.paper].endpoint.paper && self.ports[wire.code].endpoint.paper
    }

    pub(super) fn route(&self, wire: &Wire) -> Route {
        if let Some(bundle) = self.bundle_routes.get(&wire.id) {
            return bundle.clone();
        }
        self.detours
            .get(&self.key_pair(wire))
            .cloned()
            .unwrap_or_else(|| {
                Route::direct(self.ports[wire.paper].center, self.ports[wire.code].center)
            })
    }

    pub(super) fn free_route(
        &self,
        app: &HeronApp,
        source: usize,
        position: Point<Pixels>,
    ) -> Route {
        let Some(layout) = app
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.layout.get())
        else {
            return Route::hidden();
        };
        planner::Planner::new(app, layout, &self.ports, &self.keys).plan_free(source, position)
    }

    fn review_endpoints(
        &self,
        app: &HeronApp,
        layout: PageLayout,
    ) -> Option<(Bounds<Pixels>, Pixels)> {
        let area = app.mcp_preview_area()?;
        let (start, _) = app.mcp_preview_source()?;
        if app
            .page_frames()
            .any(|(parent, _, _)| parent.strictly_contains(area))
            || app.mcp_preview_accepted()
            || app.hidden_pair_pane().is_some()
            || app.wire_drag().is_some()
        {
            return None;
        }
        let paper = layout.area(area);
        let row = app.editor_wrap.row_for(Position {
            line: start.checked_sub(1)? as usize,
            column: 0,
        });
        let viewport = app.editor_scroll.bounds();
        let first_y = viewport.top()
            + px(EDITOR_TOP_PADDING + (row as f32 + 0.5) * app.editor_wrap.row_height())
            - app.editor_scroll_offset;
        if !layout
            .visible
            .contains(&point(paper.right(), paper.center().y))
            || first_y < viewport.top()
            || first_y >= viewport.bottom()
        {
            return None;
        }
        // A saved connection to the same line already provides the cue.
        let visible = paper.intersect(&layout.visible);
        if self.wires.iter().any(|w| {
            self.ports[w.paper].bounds == visible
                && !self.ports[w.code].endpoint.paper
                && (self.ports[w.code].center.y - first_y).abs() < px(2.)
        }) {
            return None;
        }
        Some((paper, first_y))
    }

    fn plan_routes(&mut self, app: &HeronApp, layout: PageLayout, mode: StrokeMode) {
        let review = if mode == StrokeMode::Hidden {
            None
        } else {
            self.review_endpoints(app, layout)
        };
        if self.wires.is_empty() && review.is_none() {
            return;
        }
        let mut planner = planner::Planner::new(app, layout, &self.ports, &self.keys);
        let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
        for (index, wire) in self.wires.iter().enumerate() {
            if !self.is_frame_link(wire) {
                groups.entry(wire.code).or_default().push(index);
            }
        }
        let mut lanes: HashMap<usize, f32> = HashMap::new();
        for indices in groups.values() {
            if indices.len() < 2 {
                continue;
            }
            let mut ordered = indices.clone();
            ordered.sort_by(|left, right| {
                let left_center = self.ports[self.wires[*left].paper].bounds.center();
                let right_center = self.ports[self.wires[*right].paper].bounds.center();
                f32::from(left_center.y)
                    .total_cmp(&f32::from(right_center.y))
                    .then(f32::from(left_center.x).total_cmp(&f32::from(right_center.x)))
                    .then(self.wires[*left].id.cmp(&self.wires[*right].id))
            });
            let middle = (ordered.len() - 1) as f32 * 0.5;
            for (position, &index) in ordered.iter().enumerate() {
                lanes.insert(
                    index,
                    (position as f32 - middle) * planner::GUTTER_LANE_PITCH,
                );
            }
        }
        // Plan in destination order so that choosing a different active wire
        // changes only the paint order, never which detour gets a free row.
        let mut order = (0..self.wires.len()).collect::<Vec<_>>();
        order.sort_unstable_by_key(|&index| {
            let wire = &self.wires[index];
            (self.ports[wire.code].center.y, &wire.id)
        });
        for index in order {
            let wire = &self.wires[index];
            let route = if self.is_frame_link(wire) {
                planner.plan_frame(wire.paper, wire.code)
            } else if let Some(lane) = lanes.get(&index) {
                planner.plan_gutter(wire.paper, wire.code, *lane)
            } else {
                planner.plan(wire.paper, wire.code)
            };
            if !route.is_direct() {
                self.detours.insert(self.key_pair(wire), route);
            }
        }
        self.review = review.and_then(|(paper, y)| planner.review(paper, y));
    }

    #[allow(clippy::too_many_arguments)] // debt: 参数聚合后再去掉
    fn push_port(
        &mut self,
        endpoint: Endpoint,
        key: PortKey,
        bounds: Bounds<Pixels>,
        center: Point<Pixels>,
        color: u32,
        active: bool,
        enabled: bool,
        line: u32,
    ) -> usize {
        let index = self.ports.len();
        self.keys.push(key);
        self.code_lines.resize(index, 0);
        self.code_lines.push(line);
        self.ports.push(Port {
            endpoint,
            bounds,
            center,
            color,
            active,
            enabled,
        });
        index
    }

    #[allow(clippy::too_many_arguments)] // debt: 参数聚合后再去掉
    fn add_group(
        &mut self,
        file: &LinksFile,
        frame: FrameKey,
        endpoint_id: &str,
        bounds: Bounds<Pixels>,
        auto_center: Point<Pixels>,
        color: u32,
        active: bool,
        enabled: bool,
        line: u32,
    ) -> FrameGroup {
        let endpoint = Endpoint {
            id: endpoint_id.to_owned(),
            paper: frame.paper(),
        };
        let auto = self.push_port(
            endpoint.clone(),
            PortKey::auto(frame.clone()),
            bounds,
            auto_center,
            color,
            active,
            enabled,
            line,
        );
        let mut custom = Vec::new();
        for port in file.frame_ports_for_owner(&frame.owner()) {
            let center = ports::custom_port_center(bounds, port);
            let index = self.push_port(
                endpoint.clone(),
                PortKey::custom(frame.clone(), port.id.clone()),
                bounds,
                center,
                color,
                active,
                enabled,
                line,
            );
            custom.push((port.id.clone(), index));
        }
        FrameGroup {
            endpoint,
            bounds,
            auto,
            custom,
            active,
            color,
            resize: None,
        }
    }

    fn activate_group(&mut self, group: &mut FrameGroup, active: bool) {
        if active && !group.active {
            group.active = true;
            for index in group.indices() {
                self.ports[index].active = true;
            }
        }
    }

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

    pub(in crate::app::reading_pair::anchors) fn paint(
        mut self,
        entity: Entity<HeronApp>,
        badges: &parameters::Badges,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let mut painted_frames: Vec<(FrameKey, Bounds<Pixels>)> = Vec::new();
        for (index, port) in self.ports.iter().enumerate() {
            if !port.endpoint.paper {
                let key = self.key(index);
                if painted_frames
                    .iter()
                    .any(|(frame, bounds)| frame == &key.frame && bounds == &port.bounds)
                {
                    continue;
                }
                painted_frames.push((key.frame, port.bounds));
                let tone = self.emphasis(index);
                let frame = tone.reading_frame(port.bounds, port.color);
                window.paint_quad(frame);
            }
        }
        if let Some((range, mut layer)) = self.prepared.take() {
            self.paint_wires(0..range.start, entity.read(cx), window, cx);
            layer.paint(window, cx);
            #[cfg(debug_assertions)]
            WireLayer::record_paints(entity.read(cx), cx);
            self.paint_wires(range.end..self.wires.len(), entity.read(cx), window, cx);
        } else {
            self.paint_wires(0..self.wires.len(), entity.read(cx), window, cx);
        }
        HeronApp::paint_destinations(&entity, std::mem::take(&mut self.destinations), window, cx);
        // 本帧几何快照：测试贴点用，也是断线回缩唯一的「线离场前」来源。
        if let Some(pair) = &entity.read(cx).reading_pair {
            let mut routes = pair.anchors.blocks.painted_routes.borrow_mut();
            let mut tones = pair.anchors.blocks.painted_tones.borrow_mut();
            let mut port_hits = pair.anchors.blocks.painted_port_hits.borrow_mut();
            routes.clear();
            tones.clear();
            port_hits.clear();
            #[cfg(test)]
            pair.anchors.blocks.painted_readonly_end.set(None);
            port_hits.extend(self.port_hit_areas.iter().copied());
            for wire in &self.wires {
                routes.insert(wire.id.clone(), self.route(wire));
                tones.insert(wire.id.clone(), self.ports[wire.paper].color);
            }
        }
        if let Some(path) = self
            .review
            .as_ref()
            .and_then(|route| route.build(1.75, true))
        {
            window.paint_path(path, rgb(ACCENT));
        }
        self.paint_retract(entity.read(cx), window, cx);
        let (snap, paper_box_active) = {
            let app = entity.read(cx);
            if self.offer_sides {
                self.side_obstacles.extend(badges.label_bounds());
            }
            if let Some(pair) = &app.reading_pair {
                let selected = self
                    .ports
                    .iter()
                    .find(|port| port.endpoint.paper && port.active && port.enabled)
                    .filter(|port| (port.center.y - port.bounds.top()).abs() < px(12.))
                    .map(|port| port.center);
                if pair.anchors.blocks.selected_port.replace(selected) != selected
                    && pair.anchors.adjustment.is_none()
                {
                    window.request_animation_frame();
                }
            }
            let snap = if app.wire_drag().is_some() {
                self.preview(app, window)
            } else {
                self.hover_target(window, app.replacing_wire().is_some())
            };
            (snap, app.paper_box_active())
        };
        let target = snap
            .as_ref()
            .filter(|snap| snap.refused.is_none())
            .map(|snap| snap.target);
        let bubble = self.feedback(entity.read(cx), snap, badges, window, cx);
        if let Some(bubble) = bubble {
            bubble.paint(window, cx);
        }
        let (code_resizing, selected_custom) = {
            let app = entity.read(cx);
            self.paint_resize_handles(app, window);
            (
                app.code_resizing(),
                app.reading_pair
                    .as_ref()
                    .and_then(|pair| pair.anchors.blocks.selected_custom_port.as_ref())
                    .map(|selected| selected.key.clone()),
            )
        };
        if code_resizing {
            window.set_window_cursor_style(CursorStyle::ResizeRow);
        }
        let mut labels = self.counts.iter().peekable();
        let mut handles = self.handles.iter().peekable();
        let hovered = self.nearest_hovered_port(window);
        for (index, port) in self.ports.iter().enumerate() {
            let handle = handles.next_if(|(i, _)| *i == index);
            if !port.enabled {
                self.paint_readonly_end(index, entity.read(cx), window);
                continue;
            }
            if handle.is_none() && !self.passive_ports {
                continue;
            }
            let key = self.key(index);
            let selected = selected_custom.as_ref() == Some(&key);
            let focused = selected
                || Some(index) == target
                || (target.is_none() && hovered == Some(index) && !paper_box_active);
            let radius = px(ports::PORT_RADIUS);
            let offset = point(radius, radius);
            let circle = Bounds::from_corners(port.center - offset, port.center + offset);
            if let Some((_, hitbox)) = handle {
                window.set_cursor_style(CursorStyle::Crosshair, hitbox);
            }
            let label = labels.next_if(|label| label.index == index);
            // 三态图标只挂在拖拽落点那一个端口上：+ 可新建、− 可断开、拒绝态端口变灰。
            let glyph = snap
                .as_ref()
                .filter(|snap| snap.target == index)
                .map_or(feedback::Glyph::None, |snap| snap.glyph);
            let tone = if glyph == feedback::Glyph::Refuse {
                MUTED
            } else {
                port.color
            };
            if focused {
                let halo = px(ports::PORT_RADIUS + 3.);
                let halo_offset = point(halo, halo);
                window.paint_quad(
                    fill(
                        Bounds::from_corners(port.center - halo_offset, port.center + halo_offset),
                        rgba(0),
                    )
                    .border_color(rgb(tone))
                    .border_widths(px(1.25))
                    .corner_radii(halo),
                );
            }
            let solid = port.active || focused || glyph != feedback::Glyph::None;
            let (inside, outline) = if solid { (tone, PANEL) } else { (PANEL, tone) };
            if solid {
                window.paint_quad(
                    fill(circle, rgb(inside))
                        .border_color(rgb(outline))
                        .border_widths(px(1.25))
                        .corner_radii(radius),
                );
            } else {
                window.paint_quad(
                    fill(circle, rgb(inside))
                        .border_color(rgba((outline << 8) | 0x99))
                        .border_widths(px(1.))
                        .corner_radii(radius),
                );
            }
            if matches!(glyph, feedback::Glyph::Plus | feedback::Glyph::Minus) {
                let ink = rgb(PANEL);
                let thickness = px(1.6);
                let arm = px(3.4);
                window.paint_quad(fill(
                    Bounds::from_corners(
                        point(port.center.x - arm, port.center.y - thickness * 0.5),
                        point(port.center.x + arm, port.center.y + thickness * 0.5),
                    ),
                    ink,
                ));
                if glyph == feedback::Glyph::Plus {
                    window.paint_quad(fill(
                        Bounds::from_corners(
                            point(port.center.x - thickness * 0.5, port.center.y - arm),
                            point(port.center.x + thickness * 0.5, port.center.y + arm),
                        ),
                        ink,
                    ));
                }
            }
            if let Some(label) = label {
                label.paint(port, focused, window, cx);
            }
        }
        self.paint_bundles(&entity, window, cx);
        self.paint_alternative(window);
        if self.bundling
            || !self.handles.is_empty()
            || self.strip.is_some()
            || !self.targets.is_empty()
            || !self.resize_handles.is_empty()
            || !self.resize_bands.is_empty()
            || entity.read(cx).code_resizing()
            || entity.read(cx).wire_drag().is_some()
        {
            self.capture(entity, window);
        }
    }

    pub(in crate::app::reading_pair::anchors) fn prepare_leads(
        &mut self,
        view: Bounds<Pixels>,
        window: &mut Window,
    ) {
        let leads = std::mem::take(&mut self.leads);
        let points = leads
            .into_iter()
            .filter_map(|lead| {
                let port = self.ports.get(lead.paper)?;
                Some((port.center, lead.label, lead.color, lead.hit))
            })
            .collect();
        self.destinations = HeronApp::prepare_destinations(points, view, window);
    }

    fn emphasis(&self, index: usize) -> drawing::Emphasis {
        let port = &self.ports[index];
        if port.active {
            if port.endpoint.paper {
                drawing::Emphasis::Paper
            } else {
                drawing::Emphasis::Code
            }
        } else if self.related[index] {
            drawing::Emphasis::Related
        } else if self.crowded {
            drawing::Emphasis::Quiet
        } else {
            drawing::Emphasis::Rest
        }
    }

    /// Auto/Focus 的渐进可见度只调墨色深浅；几何、宽度层级与命中都不变。
    fn wire_stroke_ink(&self, wire: &Wire, stroke: Stroke, hovered: Option<usize>) -> gpui::Hsla {
        if let Some(tint) = self.bundle_tint(wire, hovered) {
            return tint;
        }
        let ink = wire_ink(wire.color, wire.active, self.review.is_some());
        if self.review.is_some() || !self.progressive {
            return ink;
        }
        let hovered = hovered == Some(wire.paper) || hovered == Some(wire.code);
        let related = self.related.get(wire.paper).copied().unwrap_or(false)
            || self.related.get(wire.code).copied().unwrap_or(false);
        ink.opacity(density::wire_opacity(stroke, wire.active, hovered, related))
    }

    fn paint_wires(
        &self,
        range: Range<usize>,
        app: &HeronApp,
        window: &mut Window,
        cx: &gpui::App,
    ) {
        if range.is_empty() {
            return;
        }
        let hovered = self.hovered_port(window);
        let redirect = app.wire_drag().and_then(drag::WireDrag::redirecting);
        let visible = self.wires[range.clone()]
            .iter()
            .enumerate()
            .filter(|(_, wire)| wire.displayed(hovered) != Stroke::Omitted);
        let mut paths = app
            .frame_wire_paths()
            .filter(|_| range.len() != self.wires.len() || visible.clone().nth(3).is_some())
            .map(RefCell::borrow_mut);
        #[cfg(debug_assertions)]
        let probe = app.drag_cache_probe();
        for (offset, wire) in visible {
            let index = range.start + offset;
            let stroke = wire.displayed(hovered);
            let width = if stroke == Stroke::Faint {
                density::FAINT_WIDTH
            } else {
                stroke_width(wire.active)
            };
            let route = self.route(wire);
            let shape = Curve::routed(route.clone(), width);
            let path = match &mut paths {
                Some(paths) => {
                    #[cfg(debug_assertions)]
                    if let Some(probe) = probe {
                        probe.wire_cached.inc();
                    }
                    paths.get_or_build(index, shape, |curve| {
                        #[cfg(debug_assertions)]
                        if let Some(probe) = probe {
                            probe.wire_builds.inc();
                        }
                        curve.build()
                    })
                }
                None => {
                    #[cfg(debug_assertions)]
                    if let Some(probe) = probe {
                        probe.wire_direct.inc();
                    }
                    shape.build()
                }
            };
            let Some(path) = path else {
                #[cfg(debug_assertions)]
                if let Some(probe) = probe {
                    probe.wire_failed.inc();
                }
                continue;
            };
            window.paint_path(path, self.wire_stroke_ink(wire, stroke, hovered));
            if let Some(pair) = &app.reading_pair {
                // 撤销断线时线已经回来了，动画的几何从这一帧的 route 补上；颜色与线色一致。
                pair.anchors
                    .motion
                    .adopt_retract(&wire.id, &route, wire.color);
            }
            #[cfg(test)]
            if let Some(pair) = &app.reading_pair {
                pair.anchors
                    .blocks
                    .painted_routes
                    .borrow_mut()
                    .insert(wire.id.clone(), route.clone());
            }
            if wire.active && redirect.is_none() && !cx.reduce_motion() {
                if let Some(t) = app.reading_pair.as_ref().and_then(|pair| {
                    pair.anchors
                        .motion
                        .trace_position(&wire.id, cx.background_executor().now())
                }) {
                    feedback::trace(&route, wire.color, t, window);
                }
            }
            #[cfg(debug_assertions)]
            if let Some(probe) = probe {
                probe.wire_paints.inc();
            }
        }
    }
}

#[cfg(test)]
mod lead_tests {
    use super::place_lead_rows;

    #[test]
    fn leads_stack_apart_and_stay_in_the_gap() {
        let rows = place_lead_rows(&[190., 195., 60.], 60., 200., 16.);
        assert_eq!(rows, vec![184., 200., 60.]);
        assert!(rows.iter().all(|y| *y >= 60. && *y <= 200.));
        assert!((rows[0] - rows[1]).abs() >= 15.9);
    }
}
