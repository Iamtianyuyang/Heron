use super::*;

pub(in crate::app::reading_pair::anchors::blocks) struct FrameGroup {
    pub(in crate::app::reading_pair::anchors::blocks) endpoint: Endpoint,
    pub(in crate::app::reading_pair::anchors::blocks) bounds: Bounds<Pixels>,
    pub(in crate::app::reading_pair::anchors::blocks) auto: usize,
    pub(in crate::app::reading_pair::anchors::blocks) custom: Vec<(String, usize)>,
    pub(in crate::app::reading_pair::anchors::blocks) active: bool,
    pub(in crate::app::reading_pair::anchors::blocks) color: u32,
    pub(in crate::app::reading_pair::anchors::blocks) resize: Option<(CodeAnchor, CodeAnchor)>,
}

impl FrameGroup {
    pub(in crate::app::reading_pair::anchors::blocks) fn port(&self, key: &PortKey) -> usize {
        key.port
            .as_ref()
            .and_then(|port| {
                self.custom
                    .iter()
                    .find_map(|(id, index)| (id == port).then_some(*index))
            })
            .unwrap_or(self.auto)
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn indices(
        &self,
    ) -> impl Iterator<Item = usize> + '_ {
        std::iter::once(self.auto).chain(self.custom.iter().map(|(_, index)| *index))
    }
}

pub(in crate::app::reading_pair::anchors::blocks) struct Wire {
    pub(in crate::app::reading_pair::anchors::blocks) id: String,
    pub(in crate::app::reading_pair::anchors::blocks) paper: usize,
    pub(in crate::app::reading_pair::anchors::blocks) code: usize,
    pub(in crate::app::reading_pair::anchors::blocks) active: bool,
    pub(in crate::app::reading_pair::anchors::blocks) stroke: Stroke,
    pub(in crate::app::reading_pair::anchors::blocks) color: u32,
}

/// 框间线色：None = 默认钢灰（tokens::MUTED），Some(tone) = 8 档调色板。
/// 解析在渲染时进行，不写回数据库——默认色以后调整时，没选过色的线也跟着变是对的。
/// 越界档位（库里脏数据、或未来调色板变短）一律走默认色，绝不环绕到别的颜色。
pub(in crate::app::reading_pair::anchors::blocks) fn frame_wire_color(tone: Option<u8>) -> u32 {
    tone.and_then(|t| crate::app::PALETTE.get(usize::from(t)).copied())
        .unwrap_or(crate::app::design::tokens::MUTED)
}

pub(in crate::app::reading_pair::anchors::blocks) fn stroke_width(active: bool) -> f32 {
    if active {
        2.6
    } else {
        2.
    }
}

/// 线的墨水：默认线画满不透明，只靠提亮区分层级——选中线比静息线更实色，
/// 静息线提亮更多以退到背景里；预览态整体压淡。Auto/Focus 的渐进可见度在
/// 这个底色之上再乘不透明度（见 `density::wire_opacity`），几何与宽度不变。
pub(in crate::app::reading_pair::anchors::blocks) fn wire_ink(
    color: u32,
    active: bool,
    review: bool,
) -> gpui::Hsla {
    if review {
        return gpui::Hsla::from(rgb(color)).opacity(0.32);
    }
    let mut ink = rgb(color);
    // 静息线也要能看清：只轻微提亮，不再退成接近纸色的浅蓝。
    let lift = if active { 0.04 } else { 0.08 };
    ink.r += (1. - ink.r) * lift;
    ink.g += (1. - ink.g) * lift;
    ink.b += (1. - ink.b) * lift;
    ink.into()
}

impl Overlay {
    pub(in crate::app::reading_pair::anchors::blocks) fn key(&self, index: usize) -> PortKey {
        self.keys
            .get(index)
            .cloned()
            .unwrap_or_else(|| PortKey::fallback(&self.ports[index].endpoint))
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn find_port(
        &self,
        key: &PortKey,
    ) -> Option<usize> {
        self.ports
            .iter()
            .enumerate()
            .position(|(index, port)| port.enabled && &self.key(index) == key)
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn key_pair(
        &self,
        wire: &Wire,
    ) -> (PortKey, PortKey) {
        (self.key(wire.paper), self.key(wire.code))
    }

    #[allow(dead_code)]
    pub(in crate::app::reading_pair::anchors::blocks) fn custom_selection(
        &self,
        index: usize,
    ) -> Option<CustomPortSelection> {
        let selection = self.port_selection(index)?;
        selection.key.port.as_ref()?;
        Some(selection)
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn port_selection(
        &self,
        index: usize,
    ) -> Option<CustomPortSelection> {
        let port = self.ports.get(index)?;
        Some(CustomPortSelection {
            key: self.key(index),
            endpoint: port.endpoint.clone(),
        })
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn is_frame_link(&self, wire: &Wire) -> bool {
        self.ports[wire.paper].endpoint.paper && self.ports[wire.code].endpoint.paper
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn route(&self, wire: &Wire) -> Route {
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

    pub(in crate::app::reading_pair::anchors::blocks) fn free_route(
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

    pub(in crate::app::reading_pair::anchors::blocks) fn review_endpoints(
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

    pub(in crate::app::reading_pair::anchors::blocks) fn plan_routes(
        &mut self,
        app: &HeronApp,
        layout: PageLayout,
        mode: StrokeMode,
    ) {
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
    pub(in crate::app::reading_pair::anchors::blocks) fn push_port(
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
    pub(in crate::app::reading_pair::anchors::blocks) fn add_group(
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

    pub(in crate::app::reading_pair::anchors::blocks) fn activate_group(
        &mut self,
        group: &mut FrameGroup,
        active: bool,
    ) {
        if active && !group.active {
            group.active = true;
            for index in group.indices() {
                self.ports[index].active = true;
            }
        }
    }
}
