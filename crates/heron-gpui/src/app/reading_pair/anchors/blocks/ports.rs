use super::*;
use heron_domain::links::{CodeAnchor, FrameOwner, FramePort, FrameSide, Link, LinksFile};

mod spread;
pub(in crate::app::reading_pair::anchors) use spread::SpreadCache;

pub(in crate::app::reading_pair::anchors::blocks) const PORT_RADIUS: f32 = 5.;
const PORT_MOVE_BAND: f32 = 56.;

pub(in crate::app::reading_pair::anchors::blocks) fn port_move_band() -> Pixels {
    px(PORT_MOVE_BAND)
}

#[allow(dead_code)]
pub(in crate::app::reading_pair::anchors::blocks) fn port_dot_at(
    ports: &[Port],
    position: Point<Pixels>,
) -> Option<usize> {
    let limit = px(9.);
    ports
        .iter()
        .enumerate()
        .filter(|(_, port)| {
            let delta = position - port.center;
            port.enabled && delta.x.abs() <= limit && delta.y.abs() <= limit
        })
        .min_by(|(_, left), (_, right)| {
            let distance = |port: &Port| {
                let delta = position - port.center;
                f32::from(delta.x.abs()) + f32::from(delta.y.abs())
            };
            distance(left).total_cmp(&distance(right))
        })
        .map(|(index, _)| index)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Endpoint {
    pub(super) id: String,
    pub(super) paper: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::app::reading_pair::anchors) enum FrameKey {
    Region(String),
    Code {
        path: String,
        start: u32,
        end: u32,
        start_column: Option<u32>,
        end_column: Option<u32>,
        hash: String,
    },
}

impl FrameKey {
    pub(super) fn from_anchor(anchor: &CodeAnchor) -> Self {
        Self::Code {
            path: anchor.path.clone(),
            start: anchor.start,
            end: anchor.end,
            start_column: anchor.start_column,
            end_column: anchor.end_column,
            hash: anchor.hash.clone(),
        }
    }

    pub(super) fn from_owner(owner: &FrameOwner) -> Self {
        match owner {
            FrameOwner::Region { id } => Self::Region(id.clone()),
            FrameOwner::Code {
                path,
                start,
                end,
                start_column,
                end_column,
                hash,
            } => Self::Code {
                path: path.clone(),
                start: *start,
                end: *end,
                start_column: *start_column,
                end_column: *end_column,
                hash: hash.clone(),
            },
        }
    }

    pub(super) fn owner(&self) -> FrameOwner {
        match self {
            Self::Region(id) => FrameOwner::Region { id: id.clone() },
            Self::Code {
                path,
                start,
                end,
                start_column,
                end_column,
                hash,
            } => FrameOwner::Code {
                path: path.clone(),
                start: *start,
                end: *end,
                start_column: *start_column,
                end_column: *end_column,
                hash: hash.clone(),
            },
        }
    }

    pub(super) fn paper(&self) -> bool {
        matches!(self, Self::Region(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::app::reading_pair::anchors) struct PortKey {
    pub(super) frame: FrameKey,
    pub(super) port: Option<String>,
}

impl PortKey {
    pub(in crate::app::reading_pair::anchors) fn auto(frame: FrameKey) -> Self {
        Self { frame, port: None }
    }

    pub(super) fn custom(frame: FrameKey, port: impl Into<String>) -> Self {
        Self {
            frame,
            port: Some(port.into()),
        }
    }

    pub(super) fn automatic(&self) -> bool {
        self.port.is_none()
    }

    pub(super) fn paper(&self) -> bool {
        self.frame.paper()
    }

    pub(super) fn fallback(endpoint: &Endpoint) -> Self {
        if endpoint.paper {
            Self::auto(FrameKey::Region(endpoint.id.clone()))
        } else {
            Self::auto(FrameKey::Code {
                path: String::new(),
                start: 0,
                end: 0,
                start_column: None,
                end_column: None,
                hash: endpoint.id.clone(),
            })
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app::reading_pair::anchors) struct CustomPortSelection {
    pub(super) key: PortKey,
    pub(super) endpoint: Endpoint,
}

pub(super) fn link_port_key(file: &LinksFile, link: &Link, paper: bool) -> PortKey {
    let frame = if paper {
        FrameKey::Region(link.region_id.clone().unwrap_or_default())
    } else {
        FrameKey::from_anchor(&link.code)
    };
    let selected = file.port_binding(&link.id).and_then(|binding| {
        if paper {
            binding.paper_port.as_ref()
        } else {
            binding.code_port.as_ref()
        }
    });
    let port = selected.filter(|port| file.frame_port(&frame.owner(), port).is_some());
    PortKey {
        frame,
        port: port.cloned(),
    }
}

pub(super) fn custom_port_center(bounds: Bounds<Pixels>, port: &FramePort) -> Point<Pixels> {
    let ratio = port.offset_milli.min(1000) as f32 / 1000.;
    match port.side {
        FrameSide::Top => point(bounds.left() + bounds.size.width * ratio, bounds.top()),
        FrameSide::Right => point(bounds.right(), bounds.top() + bounds.size.height * ratio),
        FrameSide::Bottom => point(bounds.left() + bounds.size.width * ratio, bounds.bottom()),
        FrameSide::Left => point(bounds.left(), bounds.top() + bounds.size.height * ratio),
    }
}

pub(super) fn snap_frame_port(
    bounds: Bounds<Pixels>,
    position: Point<Pixels>,
) -> Option<(FrameSide, u16)> {
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    if width <= 0. || height <= 0. {
        return None;
    }
    let ratio_x = (f32::from(position.x - bounds.left()) / width).clamp(0., 1.);
    let ratio_y = (f32::from(position.y - bounds.top()) / height).clamp(0., 1.);
    let candidates = [
        (FrameSide::Right, (position.x - bounds.right()).abs()),
        (FrameSide::Left, (position.x - bounds.left()).abs()),
        (FrameSide::Top, (position.y - bounds.top()).abs()),
        (FrameSide::Bottom, (position.y - bounds.bottom()).abs()),
    ];
    let side = candidates
        .into_iter()
        .min_by(|left, right| f32::from(left.1).total_cmp(&f32::from(right.1)))
        .map(|(side, _)| side)?;
    let along = match side {
        FrameSide::Top | FrameSide::Bottom => ratio_x,
        FrameSide::Left | FrameSide::Right => ratio_y,
    };
    Some((side, (along * 1000.).round() as u16))
}

#[allow(dead_code)]
pub(super) fn frame_port_side(side: FrameSide) -> Side {
    match side {
        FrameSide::Top => Side::Top,
        FrameSide::Right => Side::Right,
        FrameSide::Bottom => Side::Bottom,
        FrameSide::Left => Side::Left,
    }
}

pub(super) struct Port {
    pub(super) endpoint: Endpoint,
    pub(super) bounds: Bounds<Pixels>,
    pub(super) center: Point<Pixels>,
    pub(super) color: u32,
    pub(super) active: bool,
    pub(super) enabled: bool,
}

impl Port {
    pub(super) fn hit_area(&self) -> Bounds<Pixels> {
        let height = if self.endpoint.paper {
            (self.bounds.size.height * 0.25).clamp(px(6.), px(12.))
        } else {
            px(6.)
        };
        let half = point(px(12.), height);
        Bounds::from_corners(self.center - half, self.center + half)
    }

    fn area(&self) -> f32 {
        f32::from(self.bounds.size.width) * f32::from(self.bounds.size.height)
    }

    pub(super) fn glyph(&self) -> bool {
        self.bounds.size.width < px(32.) && self.bounds.size.height < px(38.)
    }
}

fn distance(first: Point<Pixels>, second: Point<Pixels>) -> f32 {
    f32::from(first.x - second.x).hypot(f32::from(first.y - second.y))
}

#[allow(dead_code)]
pub(super) fn wire_drop(ports: &[Port], position: Point<Pixels>, paper: bool) -> Option<usize> {
    wire_drop_keyed(ports, &[], position, paper)
}

pub(super) fn wire_drop_keyed(
    ports: &[Port],
    keys: &[PortKey],
    position: Point<Pixels>,
    paper: bool,
) -> Option<usize> {
    wire_drop_filtered(ports, keys, position, paper, None)
}

pub(super) fn wire_drop_excluding(
    ports: &[Port],
    keys: &[PortKey],
    position: Point<Pixels>,
    paper: bool,
    exclude: &str,
) -> Option<usize> {
    wire_drop_filtered(ports, keys, position, paper, Some(exclude))
}

fn wire_drop_filtered(
    ports: &[Port],
    keys: &[PortKey],
    position: Point<Pixels>,
    paper: bool,
    exclude: Option<&str>,
) -> Option<usize> {
    let custom = |index: usize| keys.get(index).is_some_and(|key| key.port.is_some());
    let candidates = ports.iter().enumerate().filter(|(_, port)| {
        port.enabled
            && port.endpoint.paper == paper
            && exclude.is_none_or(|id| port.endpoint.id != id)
    });
    let inside = candidates
        .clone()
        .filter(|(_, port)| port.bounds.contains(&position))
        .min_by(|(left_index, left), (right_index, right)| {
            left.area()
                .total_cmp(&right.area())
                .then_with(|| {
                    distance(left.center, position).total_cmp(&distance(right.center, position))
                })
                .then_with(|| custom(*right_index).cmp(&custom(*left_index)))
                .then_with(|| left_index.cmp(right_index))
        });
    if let Some((index, port)) = inside {
        if port.glyph() {
            return Some(index);
        }
    }
    let nearest = candidates
        .clone()
        .filter(|(_, port)| port.hit_area().contains(&position))
        .min_by(|(left_index, left), (right_index, right)| {
            distance(left.center, position)
                .total_cmp(&distance(right.center, position))
                .then_with(|| left.area().total_cmp(&right.area()))
                .then_with(|| custom(*right_index).cmp(&custom(*left_index)))
                .then_with(|| left_index.cmp(right_index))
        });
    if let Some((index, _)) = nearest {
        return Some(index);
    }
    if let Some((index, _)) = inside {
        let automatic = candidates
            .clone()
            .filter(|(_, port)| port.bounds.contains(&position))
            .filter(|(index, _)| keys.get(*index).is_none_or(PortKey::automatic))
            .min_by(|(left_index, left), (right_index, right)| {
                left.area()
                    .total_cmp(&right.area())
                    .then_with(|| left_index.cmp(right_index))
            });
        return Some(automatic.map_or(index, |(index, _)| index));
    }
    candidates
        .filter_map(|(index, port)| {
            let rect = port.bounds;
            let edge = point(
                position.x.clamp(rect.left(), rect.right()),
                position.y.clamp(rect.top(), rect.bottom()),
            );
            let gap = distance(edge, position);
            (gap < 8.).then_some((index, gap))
        })
        .min_by(|(left_index, left), (right_index, right)| {
            left.total_cmp(right)
                .then_with(|| custom(*right_index).cmp(&custom(*left_index)))
                .then_with(|| left_index.cmp(right_index))
        })
        .map(|(index, _)| index)
}

fn ordered_paper_indices(ports: &[Port], keys: Option<&[PortKey]>) -> Vec<usize> {
    let mut ordered: Vec<_> = ports
        .iter()
        .enumerate()
        .filter_map(|(index, port)| {
            let automatic = keys
                .and_then(|keys| keys.get(index))
                .is_none_or(PortKey::automatic);
            (port.enabled && port.endpoint.paper && automatic).then_some(index)
        })
        .collect();
    ordered.sort_by_key(|&index| ports[index].bounds.size.height);
    ordered
}

#[allow(dead_code)]
pub(super) fn spread_paper_ports(ports: &mut [Port], cache: Option<&RefCell<SpreadCache>>) {
    if let Some(cache) = cache {
        cache.borrow_mut().apply(ports);
    } else {
        spread_ports(ports);
    }
}

pub(super) fn spread_paper_ports_keyed(
    ports: &mut [Port],
    keys: &[PortKey],
    cache: Option<&RefCell<SpreadCache>>,
) {
    if let Some(cache) = cache {
        cache.borrow_mut().apply_keyed(ports, keys);
    } else {
        let indices = ordered_paper_indices(ports, Some(keys));
        let mut placed = Vec::with_capacity(indices.len());
        spread_ordered_indices(ports, &indices, &mut placed);
    }
}

#[allow(dead_code)]
pub(super) fn spread_ports(ports: &mut [Port]) {
    let indices = ordered_paper_indices(ports, None);
    let mut placed = Vec::with_capacity(indices.len());
    spread_ordered_indices(ports, &indices, &mut placed);
}

fn spread_ordered_indices(ports: &mut [Port], ordered: &[usize], placed: &mut Vec<Point<Pixels>>) {
    for &index in ordered {
        let bounds = ports[index].bounds;
        let center = ports[index].center;
        let horizontal = matches!(Side::at(bounds, center), Side::Top | Side::Bottom);
        let along = |pos: Point<Pixels>| if horizontal { pos.x } else { pos.y };
        let across = |pos: Point<Pixels>| if horizontal { pos.y } else { pos.x };
        let along_center = along(center);
        let nearby = placed
            .iter()
            .filter(|prior| (across(**prior) - across(center)).abs() < px(24.))
            .map(|prior| along(*prior));
        let mut next_center = center;
        if nearby
            .clone()
            .any(|prior| (prior - along_center).abs() < px(25.))
        {
            let candidates = nearby
                .clone()
                .flat_map(|prior| [prior - px(26.), prior + px(26.)]);
            if let Some(next) = candidates
                .filter(|candidate| {
                    *candidate >= along(bounds.origin) + px(12.)
                        && *candidate <= along(bounds.bottom_right()) - px(12.)
                        && nearby.clone().all(|prior| {
                            (prior - *candidate).abs() >= px(25.)
                                && (along_center == prior
                                    || (*candidate < prior) == (along_center < prior))
                        })
                })
                .min_by_key(|candidate| (*candidate - along_center).abs())
            {
                if horizontal {
                    next_center.x = next;
                } else {
                    next_center.y = next;
                }
            }
        }
        ports[index].center = next_center;
        placed.push(next_center);
    }
}

#[allow(dead_code)]
pub(super) fn spread_code_ports(ports: &mut [Port], viewport: Bounds<Pixels>) {
    spread_code_ports_keyed(ports, None, viewport);
}

pub(super) fn spread_code_ports_keyed(
    ports: &mut [Port],
    keys: Option<&[PortKey]>,
    viewport: Bounds<Pixels>,
) {
    let mut ordered: Vec<usize> = ports
        .iter()
        .enumerate()
        .filter_map(|(index, port)| {
            let automatic = keys
                .and_then(|keys| keys.get(index))
                .is_none_or(PortKey::automatic);
            (port.enabled && !port.endpoint.paper && automatic).then_some(index)
        })
        .collect();
    ordered.sort_by_key(|&index| {
        let port = &ports[index];
        (port.center.y, port.bounds.left(), port.bounds.right())
    });
    if ordered
        .windows(2)
        .all(|pair| ports[pair[0]].center.y != ports[pair[1]].center.y)
    {
        return;
    }
    let mut occupied = Vec::new();
    let mut start = 0;
    while start < ordered.len() {
        let y = ports[ordered[start]].center.y;
        let mut end = start + 1;
        while end < ordered.len() && ports[ordered[end]].center.y == y {
            end += 1;
        }
        if end - start == 1 {
            occupied.push(y);
        }
        start = end;
    }
    let top = viewport.top() + px(6.);
    let bottom = viewport.bottom() - px(6.);
    if top >= bottom {
        return;
    }
    let mut start = 0;
    while start < ordered.len() {
        let center = ports[ordered[start]].center.y;
        let mut end = start + 1;
        while end < ordered.len() && ports[ordered[end]].center.y == center {
            end += 1;
        }
        if end - start == 1 {
            start = end;
            continue;
        }
        let row = &ordered[start..end];
        let count = row.len();
        let span = count as f32 - 1.;
        let preferred = [px(26.), px(12.)].into_iter().find_map(|pitch| {
            let height = pitch * span;
            if height > bottom - top {
                return None;
            }
            let start = (center - height * 0.5).clamp(top, bottom - height);
            (0..count)
                .all(|index| {
                    occupied
                        .iter()
                        .all(|prior| (start + pitch * index as f32 - *prior).abs() >= px(12.))
                })
                .then_some((start, pitch))
        });
        for (offset, &port_index) in row.iter().enumerate() {
            let position = preferred
                .map(|(start, pitch)| start + pitch * offset as f32)
                .or_else(|| {
                    std::iter::once(center)
                        .chain(
                            occupied
                                .iter()
                                .flat_map(|prior| [*prior - px(12.), *prior + px(12.)]),
                        )
                        .filter(|candidate| {
                            *candidate >= top
                                && *candidate <= bottom
                                && occupied
                                    .iter()
                                    .all(|prior| (*candidate - *prior).abs() >= px(12.))
                        })
                        .min_by_key(|candidate| (*candidate - center).abs())
                });
            if let Some(position) = position {
                ports[port_index].center.y = position;
                occupied.push(position);
            } else {
                ports[port_index].enabled = false;
            }
        }
        start = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(id: &str, paper: bool, bounds: Bounds<Pixels>, center: Point<Pixels>) -> Port {
        Port {
            endpoint: Endpoint {
                id: id.into(),
                paper,
            },
            bounds,
            center,
            color: 0,
            active: false,
            enabled: true,
        }
    }

    #[test]
    fn custom_ports_snap_round_trip_to_milli_offsets() {
        let bounds = Bounds::new(point(px(100.), px(50.)), size(px(200.), px(100.)));
        for (position, side, offset) in [
            (point(px(200.), px(50.)), FrameSide::Top, 500),
            (point(px(300.), px(100.)), FrameSide::Right, 500),
            (point(px(200.), px(150.)), FrameSide::Bottom, 500),
            (point(px(100.), px(100.)), FrameSide::Left, 500),
            (point(px(300.), px(75.)), FrameSide::Right, 250),
        ] {
            let snapped = snap_frame_port(bounds, position).unwrap();
            assert_eq!(snapped, (side, offset));
            let center = custom_port_center(
                bounds,
                &FramePort {
                    id: "port".into(),
                    side,
                    offset_milli: offset,
                },
            );
            assert_eq!(center, position);
        }
        assert!(snap_frame_port(
            Bounds::new(point(px(0.), px(0.)), size(px(0.), px(10.))),
            point(px(0.), px(0.)),
        )
        .is_none());
    }

    #[test]
    fn keyed_drop_and_spread_keep_custom_port_identity_separate() {
        let bounds = Bounds::new(point(px(100.), px(50.)), size(px(200.), px(100.)));
        let frame = FrameKey::Region("paper".into());
        let ports = [
            port("paper", true, bounds, point(px(100.), px(100.))),
            port("paper", true, bounds, point(px(100.), px(100.))),
            port("paper", true, bounds, point(px(300.), px(100.))),
        ];
        let keys = [
            PortKey::auto(frame.clone()),
            PortKey::custom(frame.clone(), "point-a"),
            PortKey::custom(frame, "point-b"),
        ];
        assert_eq!(
            wire_drop_keyed(&ports, &keys, point(px(100.), px(100.)), true),
            Some(1)
        );
        assert_eq!(
            wire_drop_keyed(&ports, &keys, point(px(300.), px(100.)), true),
            Some(2)
        );
        assert_eq!(
            wire_drop_keyed(&ports, &keys, point(px(200.), px(100.)), true),
            Some(0)
        );

        let mut spread = Vec::from(ports);
        spread_paper_ports_keyed(&mut spread, &keys, None);
        assert_eq!(spread[1].center, point(px(100.), px(100.)));
        assert_eq!(spread[2].center, point(px(300.), px(100.)));
        assert_eq!(spread[0].center, point(px(100.), px(100.)));
    }

    #[test]
    fn keyed_spread_cache_invalidates_when_a_port_identity_changes() {
        let mut cache = SpreadCache::default();
        let bounds = Bounds::new(point(px(40.), px(90.)), size(px(100.), px(20.)));
        let initial = || {
            vec![
                port("a", true, bounds, bounds.center()),
                port("b", true, bounds, bounds.center()),
            ]
        };
        let frame_a = FrameKey::Region("a".into());
        let frame_b = FrameKey::Region("b".into());
        let keys = [
            PortKey::auto(frame_a.clone()),
            PortKey::auto(frame_b.clone()),
        ];
        let mut first = initial();
        assert_eq!(cache.apply_keyed(&mut first, &keys), 0);
        let placed = first.iter().map(|port| port.center).collect::<Vec<_>>();
        let mut again = initial();
        assert_eq!(cache.apply_keyed(&mut again, &keys), 2);
        assert_eq!(
            again.iter().map(|port| port.center).collect::<Vec<_>>(),
            placed
        );

        let mut moved_identity = initial();
        let changed = [PortKey::custom(frame_a, "point"), PortKey::auto(frame_b)];
        assert_eq!(cache.apply_keyed(&mut moved_identity, &changed), 0);
        assert_eq!(moved_identity[1].center, bounds.center());
    }
}
