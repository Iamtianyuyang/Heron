use super::*;

const DEPTH: usize = 8;

pub(super) struct Cubic {
    from: Pos,
    to: Pos,
}

impl Cubic {
    pub(super) fn new(from: Pos, to: Pos) -> Self {
        Self { from, to }
    }

    fn probe(
        &self,
        scene: &mut Scene,
        start: f32,
        end: f32,
        depth: usize,
        visible: &mut Option<Vec<(f32, f32)>>,
    ) -> bool {
        let band = Route::direct_band(self.from, self.to, start, end).dilate(px(PAD));
        let wide = band.size.width > px(96.) && band.size.height > px(96.) && depth > 0;
        if !wide && scene.clear(band) {
            if let Some(parts) = visible {
                if let Some((_, last)) = parts.last_mut().filter(|(_, last)| *last == start) {
                    *last = end;
                } else {
                    parts.push((start, end));
                }
            }
            return true;
        }
        if depth == 0
            || (!wide
                && scene
                    .obstacles
                    .iter()
                    .any(|area| band.is_contained_within(area)))
        {
            return false;
        }
        let middle = (start + end) * 0.5;
        let left = self.probe(scene, start, middle, depth - 1, visible);
        if !left && visible.is_none() {
            return false;
        }
        self.probe(scene, middle, end, depth - 1, visible) && left
    }

    pub(super) fn clear(&self, scene: &mut Scene) -> bool {
        self.probe(scene, 0., 1., DEPTH, &mut None)
    }

    pub(super) fn clip(&self, scene: &mut Scene) -> Route {
        let mut visible = Some(Vec::new());
        self.probe(scene, 0., 1., DEPTH, &mut visible);
        let mut parts = visible.unwrap_or_default();
        parts.retain(|&(start, end)| {
            let span = Route::direct_band(self.from, self.to, start, end).size;
            end == 1. || start == 0. || span.width.max(span.height) >= px(14.)
        });
        Route::clipped(self.from, self.to, &parts)
    }
}
