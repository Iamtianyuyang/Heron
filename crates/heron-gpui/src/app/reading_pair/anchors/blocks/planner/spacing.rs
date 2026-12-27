//! Separate long detours in the same strip of whitespace without changing
//! either port or making a straight connection longer.
use super::*;

#[derive(Default)]
pub(super) struct Rails(Vec<Rect>);

pub(super) type Conflict = Box<[Rect]>;

impl Rails {
    fn overlaps(&self, rail: Rect) -> bool {
        self.0.iter().any(|taken| {
            (rail.top() - taken.top()).abs() < px(3.25)
                && rail.right().min(taken.right()) - rail.left().max(taken.left()) >= px(48.)
        })
    }

    pub(super) fn reuse(&mut self, saved: &Cached) -> bool {
        if self.0.len() >= paths::MAX_PATHS {
            return saved.spacing.is_none();
        }
        let rail = saved.route.horizontal_rail();
        if let Some(last) = &saved.spacing {
            if self.0.as_slice() != last.as_ref() {
                return false;
            }
        } else if rail.is_some_and(|r| self.overlaps(r)) {
            return false;
        }
        self.0.extend(rail);
        true
    }

    pub(super) fn fit(&mut self, scene: &mut Scene<'_>, route: Route) -> (Route, Option<Conflict>) {
        if self.0.len() >= paths::MAX_PATHS {
            return (route, None);
        }
        let Some(rail) = route.horizontal_rail() else {
            return (route, None);
        };
        if !self.overlaps(rail) {
            self.0.push(rail);
            return (route, None);
        }
        let conflict = self.0.as_slice().into();
        let best = self.nearby(scene, &route, rail).unwrap_or(route);
        self.0.extend(best.horizontal_rail());
        (best, Some(conflict))
    }

    fn nearby(&self, scene: &mut Scene<'_>, route: &Route, rail: Rect) -> Option<Route> {
        let (from, to) = (route.at(0.)?, route.at(1.)?);
        let side = scene.port_side(scene.source?, from)?;
        if !route.continuous_between(from, to) || to.x < scene.layout.visible.right() {
            return None;
        }
        let mut rows = Vec::new();
        for dy in [4., -4., 5., -5., 3.5, -3.5, 8., -8.] {
            let mut trial = rail;
            trial.origin.y += px(dy);
            if !self.overlaps(trial) {
                rows.push(trial.top());
            }
        }
        if rows.is_empty() {
            return None;
        }
        // Reuse the same clearance-checked rounded paths. Cap extra work
        // on dense pages just like the main corridor search.
        let obstacles = scene
            .obstacles
            .iter()
            .copied()
            .filter(|r| r.right() >= from.x - px(60.) && r.left() <= to.x + px(60.))
            .take(16)
            .collect::<Vec<_>>();
        let next = scene.along_rows(from, to, side, rows, &obstacles)?;
        if self.overlaps(next.horizontal_rail()?)
            || !next.continuous_between(from, to)
            || scene.route_cost(&next, from, to)? > scene.route_cost(route, from, to)? + 12.
        {
            return None;
        }
        Some(next)
    }
}
