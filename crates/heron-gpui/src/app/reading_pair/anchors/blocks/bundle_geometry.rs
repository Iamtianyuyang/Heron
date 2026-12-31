use super::*;
use bundle::{Plan, Span};
use gpui::{Hitbox, HitboxBehavior};
use heron_app::StrokeMode;

impl Overlay {
    pub(super) fn plan_bundles(&mut self, app: &HeronApp, mode: StrokeMode, window: &mut Window) {
        self.bundle_plan.lanes.clear();
        self.bundle_plan.groups.clear();
        self.bundle_handles.clear();
        self.bundle_routes.clear();
        self.merged_ids.clear();
        self.bundling = false;

        if matches!(mode, StrokeMode::Hidden) || self.review.is_some() {
            return;
        }
        let Some(pair) = app.reading_pair.as_ref() else {
            return;
        };
        if pair.anchors.blocks.busy() {
            return;
        }

        let all_mode = !matches!(
            mode,
            StrokeMode::Hidden | StrokeMode::Focus | StrokeMode::Auto
        );
        let bundle = &pair.anchors.blocks.bundle;
        let overridden = bundle.has_overrides() || bundle.tying;
        if all_mode && !overridden {
            return;
        }

        let mut visible = Vec::new();
        let mut omitted = Vec::new();
        for wire in &self.wires {
            if self.is_frame_link(wire) {
                continue;
            }
            let (Some(paper), Some(code)) = (self.ports.get(wire.paper), self.ports.get(wire.code))
            else {
                continue;
            };
            let route = self.route(wire);
            if !route.is_direct() && !bundle.manually_tied(&wire.id) {
                continue;
            }
            let span = Span {
                id: wire.id.clone(),
                a: paper.center,
                b: code.center,
            };
            match wire.stroke {
                density::Stroke::Omitted => omitted.push(span),
                _ => visible.push(span),
            }
        }

        let include_omitted = all_mode || matches!(mode, StrokeMode::Auto);
        if include_omitted {
            visible.extend(omitted);
        }
        if visible.is_empty() {
            return;
        }

        let mut plan: Plan = bundle.plan(&visible);
        let editor = app.editor_scroll.bounds();
        if editor.size.height > px(24.) {
            let top = editor.top() + px(12.);
            let bottom = editor.bottom() - px(12.);
            for group in plan.groups.iter_mut().filter(|group| group.pinned) {
                if group.center.y < top {
                    group.center.y = top;
                } else if group.center.y > bottom {
                    group.center.y = bottom;
                }
            }
        }
        pair.anchors.blocks.bundle_input.preview(&mut plan);
        let spans_by_id: HashMap<&str, &Span> = visible
            .iter()
            .map(|span| (span.id.as_str(), span))
            .collect();

        for (id, lane) in &plan.lanes {
            let Some(span) = spans_by_id.get(id.as_str()) else {
                continue;
            };
            self.bundle_routes.insert(
                id.clone(),
                Route::polyline(
                    &[
                        span.a,
                        point(*lane, span.a.y),
                        point(*lane, span.b.y),
                        span.b,
                    ],
                    9.,
                ),
            );
        }

        for group in &plan.groups {
            let count = group.ids.len();
            for (slot, id) in group.ids.iter().enumerate() {
                let Some(span) = spans_by_id.get(id.as_str()) else {
                    continue;
                };
                if !group.merged && self.bundle_routes.contains_key(id) {
                    continue;
                }
                let offset = if group.merged || count <= 1 {
                    0.
                } else {
                    (slot as f32 - (count as f32 - 1.) * 0.5) * 4.5
                };
                self.bundle_routes.insert(
                    id.clone(),
                    Route::bundled(span.a, span.b, group.center, offset),
                );
            }
        }

        for wire in &mut self.wires {
            if matches!(wire.stroke, density::Stroke::Omitted)
                && self.bundle_routes.contains_key(&wire.id)
            {
                wire.stroke = density::Stroke::Faint;
            }
        }

        self.merged_ids = plan
            .groups
            .iter()
            .filter(|group| group.merged)
            .flat_map(|group| group.ids.iter().cloned())
            .collect();
        if bundle.tying {
            // While tying, the tint follows the wires being collected for the
            // new bundle instead of the merged groups; normal bundles keep
            // their own tint when the gesture is not armed.
            self.merged_ids = bundle.selected.iter().cloned().collect();
        }
        self.bundling = bundle.tying || !plan.groups.is_empty();
        let groups: Vec<(usize, Point<Pixels>)> = plan
            .groups
            .iter()
            .enumerate()
            .map(|(index, group)| (index, group.center))
            .collect();
        self.bundle_plan = plan;

        if app.pair_menu_open()
            || app.choosing_stroke()
            || app.editing_paper_note()
            || app.paper_box_active()
        {
            return;
        }
        let Some(layout) = pair.anchors.layout.get() else {
            return;
        };
        let left = layout.visible.left();
        let right = editor.left() + px(16.);
        let top = editor.top();
        let bottom = editor.bottom();
        let width = if right > left { right - left } else { px(0.) };
        let height = if bottom > top { bottom - top } else { px(0.) };
        if width <= px(0.) || height <= px(0.) {
            return;
        }

        if bundle.tying {
            let area = Bounds::new(point(left, top), gpui::size(width, height));
            let hitbox: Hitbox = window.insert_hitbox(area, HitboxBehavior::Normal);
            self.bundle_handles.push((usize::MAX, hitbox));
        }

        let half_w = px(18.);
        let half_h = px(10.);
        for (index, center) in groups {
            let bounds = Bounds::new(
                point(center.x - half_w, center.y - half_h),
                gpui::size(px(36.), px(20.)),
            );
            let hitbox: Hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
            self.bundle_handles.push((index, hitbox));
        }
    }

    pub(super) fn bundle_tint(
        &self,
        wire: &overlay::Wire,
        hovered: Option<usize>,
    ) -> Option<gpui::Hsla> {
        if wire.active || hovered == Some(wire.paper) || hovered == Some(wire.code) {
            return None;
        }
        if !self.merged_ids.contains(&wire.id) {
            return None;
        }
        // The sweep handle exists only while the tie gesture is armed, so it
        // marks the collected selection without touching normal bundles.
        let tying = self
            .bundle_handles
            .iter()
            .any(|(index, _)| *index == usize::MAX);
        Some(if tying {
            gpui::Hsla::from(gpui::rgb(0x465e55))
        } else {
            gpui::Hsla::from(gpui::rgb(0x81968e)).opacity(0.8)
        })
    }

    pub(super) fn bundle_handle_at(&self, position: Point<Pixels>) -> bool {
        self.bundle_plan.groups.iter().any(|group| {
            position.x >= group.center.x - px(18.)
                && position.x <= group.center.x + px(18.)
                && position.y >= group.center.y - px(10.)
                && position.y <= group.center.y + px(10.)
        })
    }
}
