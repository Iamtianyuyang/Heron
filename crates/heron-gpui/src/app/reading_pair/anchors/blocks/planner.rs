use super::*;
use ports::PortKey;

mod curve;
mod exits;
mod grid;
mod lanes;
mod placement;
mod spacing;
#[cfg(test)]
mod tests;

pub(super) use placement::place;
pub(in crate::app) use placement::Side;

type Pos = Point<Pixels>;
type Rect = Bounds<Pixels>;
const PAD: f32 = 1.2;
pub(super) const GUTTER_LANE_PITCH: f32 = 7.;
pub(super) const GUTTER_PLATEAU: f32 = 20.;
pub(super) const GUTTER_CONVERGE: f32 = 14.;

struct Cached {
    endpoints: (Pos, Pos, Rect),
    watch: Rect,
    route: Route,
    spacing: Option<spacing::Conflict>,
}

#[derive(Default)]
pub(super) struct Cache {
    page: Option<(PageLayout, Option<gpui::ImageId>)>,
    frames: Vec<Rect>,
    cards: Vec<Rect>,
    routes: HashMap<(PortKey, PortKey), Cached>,
    review: Option<Cached>,
    sides: HashMap<PortKey, placement::Choice>,
}

impl Cache {
    fn prepare(
        &mut self,
        layout: PageLayout,
        image: Option<gpui::ImageId>,
        frames: Vec<Rect>,
        cards: Vec<Rect>,
    ) {
        let page = Some((layout, image));
        if self.page != page || self.frames.len() != frames.len() || self.cards.len() != cards.len()
        {
            self.routes.clear();
            self.review = None;
            self.sides.clear();
        } else {
            let changed = self
                .frames
                .iter()
                .zip(&frames)
                .chain(self.cards.iter().zip(&cards))
                .filter(|(before, after)| before != after);
            for (before, after) in changed {
                self.review = None;
                self.routes.retain(|_, saved| {
                    !saved.watch.intersects(before) && !saved.watch.intersects(after)
                });
                self.sides.retain(|_, saved| {
                    !saved.watch.intersects(before) && !saved.watch.intersects(after)
                });
            }
        }
        self.page = page;
        self.frames = frames;
        self.cards = cards;
    }
}

pub(super) struct Planner<'app, 'ports, 'keys> {
    layout: PageLayout,
    rails: spacing::Rails,
    gutter: Pixels,
    ports: &'ports [Port],
    keys: &'keys [PortKey],
    anchors: Option<&'app PageAnchors>,
    image: Option<&'app RenderImage>,
}

impl<'app, 'ports, 'keys> Planner<'app, 'ports, 'keys> {
    pub(super) fn new(
        app: &'app HeronApp,
        layout: PageLayout,
        ports: &'ports [Port],
        keys: &'keys [PortKey],
    ) -> Self {
        let anchors = app.reading_pair.as_ref().map(|pair| &pair.anchors);
        let image = app
            .document
            .as_ref()
            .and_then(|document| document.pdf.as_ref())
            .and_then(|pdf| pdf.pages.get(&pdf.current_page))
            .map(Arc::as_ref);
        if let Some(anchors) = anchors {
            let frames = app
                .page_frames()
                .map(|(area, _, _)| layout.area(area).intersect(&layout.visible))
                .filter(|bounds| !bounds.is_empty())
                .collect();
            let mut cards = Vec::new();
            app.reserve_margin_cards(layout.page, &mut cards);
            anchors.blocks.planner.borrow_mut().prepare(
                layout,
                image.map(|image| image.id),
                frames,
                cards,
            );
        }
        Self {
            layout,
            rails: spacing::Rails::default(),
            gutter: app.editor_scroll.bounds().left() + px(12.),
            ports,
            keys,
            anchors,
            image,
        }
    }

    fn key(&self, index: usize) -> PortKey {
        self.keys
            .get(index)
            .cloned()
            .unwrap_or_else(|| PortKey::fallback(&self.ports[index].endpoint))
    }

    pub(super) fn plan(&mut self, paper: usize, code: usize) -> Route {
        let origin = &self.ports[paper];
        let target = self.ports[code].center;
        let key = (self.key(paper), self.key(code));
        self.plan_from(origin.center, target, origin.bounds, Some(key))
    }

    /// Use the same obstacle checks as a real connection. A preview has
    /// neither a registry identity nor interactive ports.
    pub(super) fn review(&mut self, paper: Rect, source_y: Pixels) -> Option<Route> {
        let from = point(paper.right(), paper.center().y);
        let to = point(self.gutter, source_y);
        if from.x >= to.x {
            return None;
        }
        let route = self.plan_from(from, to, paper, None);
        (route != Route::hidden()).then_some(route)
    }

    fn plan_from(
        &mut self,
        from: Pos,
        to: Pos,
        paper: Rect,
        key: Option<(PortKey, PortKey)>,
    ) -> Route {
        let Some(anchors) = self.anchors else {
            return Route::hidden();
        };
        let endpoints = (from, to, paper);
        let mut cache = anchors.blocks.planner.borrow_mut();
        let prior = match &key {
            Some(key) => cache.routes.get(key),
            None => cache.review.as_ref(),
        };
        if let Some(saved) = prior.filter(|s| s.endpoints == endpoints && self.rails.reuse(s)) {
            return saved.route.clone();
        }
        let mut ink = anchors.ink.borrow_mut();
        let mut scene = Scene::new(
            self.layout,
            self.image,
            &mut ink,
            &cache.frames,
            Some(paper),
        );
        scene.obstacles.extend_from_slice(&cache.cards);
        let route = if key.is_none() {
            scene.review_route(paper, from, to)
        } else {
            scene.route(from, to)
        };
        let (route, spacing) = self.rails.fit(&mut scene, route);
        let record = Cached {
            endpoints,
            spacing,
            watch: scene.watch,
            route: route.clone(),
        };
        match key {
            Some(key)
                if cache.routes.len() < paths::MAX_PATHS || cache.routes.contains_key(&key) =>
            {
                cache.routes.insert(key, record);
            }
            None => cache.review = Some(record),
            _ => (),
        }
        route
    }

    pub(super) fn plan_gutter(&mut self, paper: usize, code: usize, lane: f32) -> Route {
        let Some(anchors) = self.anchors else {
            return Route::hidden();
        };
        let origin = &self.ports[paper];
        let actual = self.ports[code].center;
        let lane_y = actual.y + px(lane);
        let gutter = point(actual.x - px(GUTTER_CONVERGE), lane_y);
        let waypoint = point(actual.x - px(GUTTER_CONVERGE + GUTTER_PLATEAU), lane_y);
        let endpoints = (origin.center, waypoint, origin.bounds);
        let key = (self.key(paper), self.key(code));
        let mut cache = anchors.blocks.planner.borrow_mut();
        if let Some(saved) = cache.routes.get(&key) {
            if saved.endpoints == endpoints {
                return saved.route.clone();
            }
        }
        let mut ink = anchors.ink.borrow_mut();
        let mut scene = Scene::new(
            self.layout,
            self.image,
            &mut ink,
            &cache.frames,
            Some(origin.bounds),
        );
        scene.obstacles.extend_from_slice(&cache.cards);
        let base = scene.route(origin.center, waypoint);
        let route = if base.at(0.) == Some(origin.center) && base.at(1.) == Some(waypoint) {
            let lane_route = base.converge_lane(gutter, actual);
            if scene.verified_route(&lane_route, origin.center, actual) {
                lane_route
            } else {
                scene.route(origin.center, actual)
            }
        } else {
            scene.route(origin.center, actual)
        };
        if cache.routes.len() < paths::MAX_PATHS || cache.routes.contains_key(&key) {
            cache.routes.insert(
                key,
                Cached {
                    endpoints,
                    spacing: None,
                    watch: scene.watch,
                    route: route.clone(),
                },
            );
        }
        route
    }

    pub(super) fn plan_frame(&mut self, from: usize, to: usize) -> Route {
        let Some(anchors) = self.anchors else {
            return Route::hidden();
        };
        let origin = &self.ports[from];
        let target = self.ports[to].center;
        let endpoints = (origin.center, target, origin.bounds);
        let key = (self.key(from), self.key(to));
        let mut cache = anchors.blocks.planner.borrow_mut();
        if let Some(saved) = cache.routes.get(&key) {
            if saved.endpoints == endpoints {
                return saved.route.clone();
            }
        }
        let destination = self.ports[to].bounds;
        let mut ink = anchors.ink.borrow_mut();
        let mut scene = Scene::new_excluding(
            self.layout,
            self.image,
            &mut ink,
            &cache.frames,
            Some(origin.bounds),
            Some(destination),
        );
        scene.obstacles.extend_from_slice(&cache.cards);
        let route = scene.frame_route(origin.center, target, destination);
        if cache.routes.len() < paths::MAX_PATHS || cache.routes.contains_key(&key) {
            cache.routes.insert(
                key,
                Cached {
                    endpoints,
                    spacing: None,
                    watch: scene.watch,
                    route: route.clone(),
                },
            );
        }
        route
    }

    pub(super) fn plan_free(&mut self, source: usize, position: Pos) -> Route {
        let Some(anchors) = self.anchors else {
            return Route::hidden();
        };
        let port = &self.ports[source];
        let paper = port.endpoint.paper;
        let cache = anchors.blocks.planner.borrow();
        let mut ink = anchors.ink.borrow_mut();
        let mut scene = Scene::new(
            self.layout,
            self.image,
            &mut ink,
            &cache.frames,
            paper.then_some(port.bounds),
        );
        scene.obstacles.extend_from_slice(&cache.cards);
        let pointer = point(position.x.min(self.gutter), position.y);
        if paper {
            scene.route(port.center, pointer)
        } else {
            scene.route(pointer, port.center)
        }
    }
}

struct Scene<'a> {
    layout: PageLayout,
    image: Option<&'a RenderImage>,
    ink: &'a mut routing::InkRows,
    obstacles: Vec<Rect>,
    source: Option<Rect>,
    source_interior: Option<Rect>,
    watch: Rect,
}

impl<'a> Scene<'a> {
    fn new(
        layout: PageLayout,
        image: Option<&'a RenderImage>,
        ink: &'a mut routing::InkRows,
        frames: &[Rect],
        source: Option<Rect>,
    ) -> Self {
        Self::new_excluding(layout, image, ink, frames, source, None)
    }

    fn new_excluding(
        layout: PageLayout,
        image: Option<&'a RenderImage>,
        ink: &'a mut routing::InkRows,
        frames: &[Rect],
        source: Option<Rect>,
        destination: Option<Rect>,
    ) -> Self {
        let obstacles: Vec<_> = frames
            .iter()
            .copied()
            .filter(|frame| {
                destination != Some(*frame)
                    && !source.is_some_and(|source| {
                        frame.left() <= source.left()
                            && frame.right() >= source.right()
                            && frame.top() <= source.top()
                            && frame.bottom() >= source.bottom()
                    })
            })
            .collect();
        let source_interior = source
            .map(|frame| frame.inset(px(2.4)))
            .filter(|interior| !interior.is_empty());
        Self {
            layout,
            image,
            ink,
            obstacles,
            source,
            source_interior,
            watch: Rect::default(),
        }
    }

    fn clear(&mut self, area: Rect) -> bool {
        self.watch = self.watch.union(&area);
        if self.obstacles.iter().any(|frame| frame.intersects(&area)) {
            return false;
        }
        area.is_empty()
            || self
                .image
                .is_some_and(|image| self.ink.blank_band(image, self.layout.page, area))
    }

    fn segment_clear(&mut self, from: Pos, to: Pos) -> bool {
        if self
            .source_interior
            .is_some_and(|interior| segment_hits_rect(from, to, interior))
        {
            return false;
        }
        let band = lanes::band(from, to);
        if self
            .source
            .is_some_and(|frame| band.intersects(&frame.inset(px(1.5))))
        {
            return false;
        }
        self.clear(band)
    }

    fn port_side(&self, frame: Rect, from: Pos) -> Option<Side> {
        let mut edges = [
            (Side::Top, (from.y - frame.top()).abs()),
            (Side::Bottom, (from.y - frame.bottom()).abs()),
            (Side::Left, (from.x - frame.left()).abs()),
            (Side::Right, (from.x - frame.right()).abs()),
        ];
        edges.sort_unstable_by_key(|left| left.1);
        (edges[0].1 <= px(0.5)).then(|| edges[0].0)
    }

    pub(super) fn polyline_route(&mut self, points: &[Pos]) -> Option<Route> {
        let mut clean = Vec::with_capacity(points.len());
        for &position in points {
            if clean.last() != Some(&position) {
                clean.push(position);
            }
        }
        let mut index = 1;
        while index + 1 < clean.len() {
            let before = clean[index] - clean[index - 1];
            let after = clean[index + 1] - clean[index];
            let collinear = (before.x == px(0.)
                && after.x == px(0.)
                && f32::from(before.y).signum() == f32::from(after.y).signum())
                || (before.y == px(0.)
                    && after.y == px(0.)
                    && f32::from(before.x).signum() == f32::from(after.x).signum());
            if collinear {
                clean.remove(index);
            } else {
                index += 1;
            }
        }
        if clean.len() < 2
            || clean
                .windows(2)
                .any(|pair| !self.segment_clear(pair[0], pair[1]))
        {
            return None;
        }
        for radius in [48., 32., 18., 12., 8., 4., 2., 1., 0.] {
            let route = Route::polyline(&clean, radius);
            if self.verified_route(&route, clean[0], *clean.last().unwrap()) {
                return Some(route);
            }
        }
        None
    }

    pub(super) fn verified_route(&mut self, route: &Route, from: Pos, to: Pos) -> bool {
        if route.at(0.) != Some(from) || route.at(1.) != Some(to) {
            return false;
        }
        if !route.bands_clear(&mut |area| self.clear(area)) {
            return false;
        }
        for band in route.segment_bands() {
            let area = band.dilate(px(0.75));
            if self
                .source
                .is_some_and(|frame| frame.inset(px(1.5)).intersects(&area))
                || self.obstacles.iter().any(|other| other.intersects(&area))
                || !self.clear(area)
            {
                return false;
            }
        }
        self.route_clear(route)
    }

    fn route_clear(&mut self, route: &Route) -> bool {
        let mut previous: Option<Pos> = None;
        let mut coarse = 0.;
        for step in 0..=128 {
            let Some(current) = route.at(step as f32 / 128.) else {
                return false;
            };
            if let Some(prior) = previous {
                coarse += f32::from((current.x - prior.x).abs() + (current.y - prior.y).abs());
            }
            previous = Some(current);
        }
        let steps = (coarse / 0.8).ceil().clamp(512., 4096.) as usize;
        // A broad fillet can cut back through the source corner even when
        // both straight legs cleared it. Allow only subpixel rounding error.
        let interior = self.source.map(|frame| frame.inset(px(0.01)));
        let mut prior = route.at(0.);
        for step in 1..=steps {
            let Some(current) = route.at(step as f32 / steps as f32) else {
                return false;
            };
            let Some(from) = prior else {
                return false;
            };
            if interior.is_some_and(|area| segment_hits_rect(from, current, area))
                || !self.clear(lanes::band(from, current))
            {
                return false;
            }
            prior = Some(current);
        }
        true
    }

    fn review_route(&mut self, paper: Rect, preferred: Pos, to: Pos) -> Route {
        // The selected step may sit in the first of two adjacent columns.
        // Try the same line first, then use the ordinary automatic exit
        // chooser. Disconnected fragments can imply a match with the
        // neighbouring column, so leave only the two highlights in that case.
        let from = self.automatic_port(paper, preferred, to, true);
        let route = self.route(from, to);
        if route.continuous_between(from, to) {
            route
        } else {
            Route::hidden()
        }
    }

    fn route(&mut self, from: Pos, to: Pos) -> Route {
        self.watch = Rect::new(from, size(px(0.), px(0.)));
        if from == to {
            return Route::hidden();
        }
        let side = self.source.and_then(|frame| self.port_side(frame, from));
        if side != Some(Side::Right) || to.x <= from.x {
            if let Some(side) = side {
                if let Some(route) = self.outward(side, from, to) {
                    return route;
                }
                if let Some(route) = self.grid_route_side(side, from, to) {
                    return route;
                }
                return Route::hidden();
            }
            let direct = curve::Cubic::new(from, to);
            if direct.clear(self) {
                return Route::direct(from, to);
            }
            if let Some(route) = self.corridor(from, to, None) {
                return route;
            }
            if let Some(route) = self.grid_route(from, to) {
                return route;
            }
            return Route::hidden();
        }
        let direct = curve::Cubic::new(from, to);
        if direct.clear(self) {
            return Route::direct(from, to);
        }
        if to.x - from.x > px(64.) && to.x >= self.layout.visible.right() && self.image.is_some() {
            if let Some(route) = self.detour(from, to) {
                return route;
            }
        }
        if let Some(route) = self.outward(Side::Right, from, to) {
            return route;
        }
        if let Some(route) = self.grid_route(from, to) {
            return route;
        }
        direct.clip(self)
    }
}

fn segment_hits_rect(from: Pos, to: Pos, rect: Rect) -> bool {
    let dx = f32::from(to.x - from.x);
    let dy = f32::from(to.y - from.y);
    let x0 = f32::from(from.x);
    let y0 = f32::from(from.y);
    let mut enter: f32 = 0.;
    let mut exit: f32 = 1.;
    for (p, q) in [
        (-dx, x0 - f32::from(rect.left())),
        (dx, f32::from(rect.right()) - x0),
        (-dy, y0 - f32::from(rect.top())),
        (dy, f32::from(rect.bottom()) - y0),
    ] {
        if p.abs() < f32::EPSILON {
            if q < 0. {
                return false;
            }
            continue;
        }
        let r = q / p;
        if p < 0. {
            if r > exit {
                return false;
            }
            enter = enter.max(r);
        } else {
            if r < enter {
                return false;
            }
            exit = exit.min(r);
        }
    }
    enter <= exit
}
