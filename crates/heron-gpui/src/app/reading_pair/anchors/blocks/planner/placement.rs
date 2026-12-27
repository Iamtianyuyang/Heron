use super::*;
use ports::PortKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Side {
    pub(in crate::app) fn center(self, bounds: Rect) -> Pos {
        let middle = bounds.center();
        match self {
            Self::Top => point(middle.x, bounds.top()),
            Self::Right => point(bounds.right(), middle.y),
            Self::Bottom => point(middle.x, bounds.bottom()),
            Self::Left => point(bounds.left(), middle.y),
        }
    }

    pub(in crate::app) fn at(bounds: Rect, center: Pos) -> Self {
        let edges = [
            (Self::Right, bounds.right() - center.x),
            (Self::Left, bounds.left() - center.x),
            (Self::Top, bounds.top() - center.y),
            (Self::Bottom, bounds.bottom() - center.y),
        ];
        edges
            .into_iter()
            .min_by_key(|(_, distance)| distance.abs())
            .unwrap()
            .0
    }
}

pub(super) struct Choice {
    pub(super) endpoints: (Pos, Pos, Rect),
    pub(super) watch: Rect,
    pub(super) center: Pos,
}

pub(super) fn destinations(ports: &[Port], wires: &[overlay::Wire]) -> Vec<Option<Pos>> {
    let mut targets = vec![None; ports.len()];
    for wire in wires {
        if ports[wire.code].endpoint.paper && ports[wire.paper].endpoint.paper {
            let from_center = ports[wire.paper].bounds.center();
            let to_target = ports[wire.code].bounds.center();
            let rank = |position: Pos| ((position.y - from_center.y).abs(), position.x);
            if targets[wire.paper].is_none_or(|current| rank(to_target) < rank(current)) {
                targets[wire.paper] = Some(to_target);
            }
            let to_center = ports[wire.code].bounds.center();
            let from_target = ports[wire.paper].bounds.center();
            let to_rank = |position: Pos| ((position.y - to_center.y).abs(), position.x);
            if targets[wire.code].is_none_or(|current| to_rank(from_target) < to_rank(current)) {
                targets[wire.code] = Some(from_target);
            }
            continue;
        }
        if ports[wire.code].endpoint.paper {
            continue;
        }
        let center = ports[wire.paper].bounds.center();
        let target = ports[wire.code].center;
        let rank = |position: Pos| ((position.y - center.y).abs(), position.y);
        if targets[wire.paper].is_none_or(|current| rank(target) < rank(current)) {
            targets[wire.paper] = Some(target);
        }
    }
    targets
}

pub(in crate::app::reading_pair::anchors::blocks) fn place(
    app: &HeronApp,
    layout: PageLayout,
    ports: &mut [Port],
    keys: &[PortKey],
    wires: &[overlay::Wire],
    preferred: impl Fn(&Port) -> Option<Side>,
) {
    let planner = Planner::new(app, layout, ports, keys);
    let Some(anchors) = planner.anchors else {
        return;
    };
    let image = planner.image;
    let gutter = planner.gutter;
    let mut cache = anchors.blocks.planner.borrow_mut();
    let mut ink = anchors.ink.borrow_mut();
    let targets = destinations(ports, wires);
    let mut excludes = vec![None; ports.len()];
    for wire in wires {
        if ports[wire.paper].endpoint.paper && ports[wire.code].endpoint.paper {
            excludes[wire.paper] = Some(ports[wire.code].bounds);
            excludes[wire.code] = Some(ports[wire.paper].bounds);
        }
    }
    for (index, port) in ports.iter_mut().enumerate() {
        if !port.endpoint.paper {
            continue;
        }
        let key = keys
            .get(index)
            .cloned()
            .unwrap_or_else(|| PortKey::fallback(&port.endpoint));
        if !key.automatic() {
            continue;
        }
        let bounds = port.bounds;
        if let Some(side) = preferred(port) {
            port.center = side.center(bounds);
            continue;
        }
        let target = targets[index].unwrap_or_else(|| point(gutter, port.center.y));
        let endpoints = (port.center, target, bounds);
        port.center = if let Some(saved) = cache
            .sides
            .get(&key)
            .filter(|saved| saved.endpoints == endpoints)
        {
            saved.center
        } else {
            let destination = excludes[index];
            let mut scene = Scene::new_excluding(
                layout,
                image,
                &mut ink,
                &cache.frames,
                Some(bounds),
                destination,
            );
            scene.obstacles.extend_from_slice(&cache.cards);
            // Slide only an automatic paper-to-code port. Parent/child
            // separation, saved sides and paper references have other rules.
            let slide = destination.is_none()
                && targets[index].is_some()
                && !anchors.children.contains_key(&port.endpoint.id);
            let center = scene.automatic_port(bounds, port.center, target, slide);
            if cache.sides.len() < paths::MAX_PATHS || cache.sides.contains_key(&key) {
                cache.sides.insert(
                    key,
                    Choice {
                        endpoints,
                        center,
                        watch: scene.watch,
                    },
                );
            }
            center
        };
    }
}
