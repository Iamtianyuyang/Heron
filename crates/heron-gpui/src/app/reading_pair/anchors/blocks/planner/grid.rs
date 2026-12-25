use super::*;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

const STEP: f32 = 8.;
const EXPAND_LIMIT: usize = 20_000;
const MAX_CELLS: usize = 90_000;

#[derive(Clone, Copy, PartialEq)]
struct Open {
    score: f32,
    cost: f32,
    index: usize,
    direction: u8,
}

impl Eq for Open {}

impl Ord for Open {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .score
            .total_cmp(&self.score)
            .then_with(|| other.cost.total_cmp(&self.cost))
            .then_with(|| other.index.cmp(&self.index))
    }
}

impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

const DIRECTIONS: [(isize, isize); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];

impl Scene<'_> {
    pub(super) fn grid_route(&mut self, from: Pos, to: Pos) -> Option<Route> {
        self.grid_route_from(&[from], to)
    }

    pub(super) fn grid_route_from(&mut self, prefix: &[Pos], to: Pos) -> Option<Route> {
        self.search_grid(prefix, to)
    }

    fn search_grid(&mut self, prefix: &[Pos], to: Pos) -> Option<Route> {
        let start = *prefix.last()?;
        let view = self.layout.visible;
        let low_x = prefix
            .iter()
            .map(|position| position.x)
            .fold(to.x.min(start.x), |a, b| a.min(b));
        let high_x = prefix
            .iter()
            .map(|position| position.x)
            .fold(to.x.max(start.x), |a, b| a.max(b));
        let min_x = (low_x - px(56.)).max(view.left() - px(16.));
        let max_x = high_x + px(64.);
        let min_y = view.top() - px(12.);
        let max_y = view.bottom() + px(12.);
        if min_x >= max_x || min_y >= max_y {
            return None;
        }
        let grid_left = view.left() + ((min_x - view.left()) / px(STEP)).floor() * px(STEP);
        let grid_top = view.top() + ((min_y - view.top()) / px(STEP)).floor() * px(STEP);
        let columns = ((max_x - grid_left) / px(STEP)).ceil() as usize + 1;
        let rows = ((max_y - grid_top) / px(STEP)).ceil() as usize + 1;
        if columns < 2 || rows < 2 || columns.saturating_mul(rows) > MAX_CELLS {
            return None;
        }
        let count = columns * rows;
        let positions: Vec<Pos> = (0..count)
            .map(|index| {
                let x = (index % columns) as f32;
                let y = (index / columns) as f32;
                point(grid_left + px(x * STEP), grid_top + px(y * STEP))
            })
            .collect();
        let nearest = |target: Pos| -> usize {
            let col = ((target.x - grid_left) / px(STEP)).round() as isize;
            let row = ((target.y - grid_top) / px(STEP)).round() as isize;
            let col = col.clamp(0, columns as isize - 1) as usize;
            let row = row.clamp(0, rows as isize - 1) as usize;
            row * columns + col
        };
        let seeds = self.reachable_cells(start, nearest(start), &positions, columns, rows);
        let goals = self.reachable_cells(to, nearest(to), &positions, columns, rows);
        if seeds.is_empty() || goals.is_empty() {
            return None;
        }
        let heuristic = |index: usize| {
            let delta = to - positions[index];
            f32::from(delta.x.abs().max(delta.y.abs()))
                + 0.414 * f32::from(delta.x.abs().min(delta.y.abs()))
        };
        let mut costs = vec![f32::INFINITY; count];
        let mut parents = vec![usize::MAX; count];
        let mut is_goal = vec![false; count];
        let mut open = BinaryHeap::new();
        for &(index, cost) in &seeds {
            if cost < costs[index] {
                costs[index] = cost;
                open.push(Open {
                    score: cost + heuristic(index),
                    cost,
                    index,
                    direction: u8::MAX,
                });
            }
        }
        for &(index, _) in &goals {
            is_goal[index] = true;
        }
        let mut expanded = 0;
        let mut goal_node = usize::MAX;
        while let Some(current) = open.pop() {
            if costs[current.index] + 0.01 < current.cost {
                continue;
            }
            if is_goal[current.index] {
                goal_node = current.index;
                break;
            }
            if expanded >= EXPAND_LIMIT {
                break;
            }
            expanded += 1;
            let col = (current.index % columns) as isize;
            let row = (current.index / columns) as isize;
            for (code, &(dx, dy)) in DIRECTIONS.iter().enumerate() {
                if current.direction != u8::MAX {
                    let previous = DIRECTIONS[current.direction as usize];
                    if dx == -previous.0 && dy == -previous.1 {
                        continue;
                    }
                }
                let nx = col + dx;
                let ny = row + dy;
                if nx < 0 || ny < 0 || nx >= columns as isize || ny >= rows as isize {
                    continue;
                }
                let neighbor = ny as usize * columns + nx as usize;
                let next = positions[neighbor];
                if !self.segment_clear(positions[current.index], next) {
                    continue;
                }
                let step_cost = if dx != 0 && dy != 0 { 11.314 } else { 8. };
                let turn_cost =
                    if current.direction != u8::MAX && current.direction as usize != code {
                        12.
                    } else {
                        0.
                    };
                let tight: f32 = self
                    .obstacles
                    .iter()
                    .filter(|area| area.dilate(px(5.)).contains(&next))
                    .take(3)
                    .count() as f32
                    * 6.;
                let cost = current.cost + step_cost + turn_cost + tight;
                if cost + 0.01 < costs[neighbor] {
                    costs[neighbor] = cost;
                    parents[neighbor] = current.index;
                    open.push(Open {
                        score: cost + heuristic(neighbor),
                        cost,
                        index: neighbor,
                        direction: code as u8,
                    });
                }
            }
        }
        if goal_node == usize::MAX {
            return None;
        }
        let mut path = Vec::new();
        let mut cursor = goal_node;
        loop {
            path.push(positions[cursor]);
            if parents[cursor] == usize::MAX {
                break;
            }
            cursor = parents[cursor];
        }
        path.reverse();
        let mut points = prefix.to_vec();
        points.extend(path);
        points.push(to);
        let raw_points = points.clone();
        self.smooth_path(&mut points, prefix.len());
        if let Some(route) = self.polyline_route(&points) {
            return Some(route);
        }
        self.polyline_route(&raw_points)
    }

    fn reachable_cells(
        &mut self,
        origin: Pos,
        center: usize,
        positions: &[Pos],
        columns: usize,
        rows: usize,
    ) -> Vec<(usize, f32)> {
        let center_col = center % columns;
        let center_row = center / columns;
        let mut found = Vec::new();
        for row in
            (center_row as isize - 2).max(0)..=(center_row as isize + 2).min(rows as isize - 1)
        {
            for col in (center_col as isize - 2).max(0)
                ..=(center_col as isize + 2).min(columns as isize - 1)
            {
                let index = row as usize * columns + col as usize;
                let target = positions[index];
                if self.segment_clear(origin, target) {
                    let dx = f32::from((target.x - origin.x).abs());
                    let dy = f32::from((target.y - origin.y).abs());
                    found.push((index, dx.hypot(dy)));
                }
            }
        }
        found.sort_by(|left, right| left.1.total_cmp(&right.1));
        found.truncate(8);
        found
    }

    fn smooth_path(&mut self, points: &mut Vec<Pos>, locked: usize) {
        let mut index = locked.saturating_sub(1);
        while index + 2 < points.len() {
            for next in (index + 2..points.len()).rev() {
                if self.segment_clear(points[index], points[next]) {
                    points.drain((index + 1)..next);
                    break;
                }
            }
            index += 1;
        }
    }
}
