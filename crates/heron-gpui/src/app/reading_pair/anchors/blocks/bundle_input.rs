//! Bundle (tie) gestures: dragging a bundle chip, pinning it, and the vertical
//! tie-sweep. Painting lives beside the capture handlers so both read the same
//! drag state.

use super::bundle::{Plan, State};
use super::*;
use std::rc::Rc;

const CHIP_WIDTH: f32 = 34.;
const CHIP_HEIGHT: f32 = 18.;
const CHIP_GAP: f32 = 18.;
const EDITOR_INSET: f32 = 12.;
const DRAG_THRESHOLD: f32 = 3.;

#[derive(Default)]
pub(super) struct Input {
    drag: Option<Drag>,
    /// Last point a wire was toggled from, so confirming the tie through the
    /// pair bar binds the bundle at a real click position.
    pub(super) pick_center: Option<Point<Pixels>>,
}

impl Input {
    /// Drop the in-flight gesture, if any. Returns whether one was dropped.
    pub(super) fn cancel(&mut self) -> bool {
        self.drag.take().is_some()
    }

    /// Move the dragged group's center to the clamped pointer position.
    pub(super) fn preview(&self, plan: &mut Plan) {
        let Some(drag) = self.drag.as_ref() else {
            return;
        };
        if drag.sweep {
            return;
        }
        let center = drag.center();
        for group in plan.groups.iter_mut() {
            if group.ids == drag.ids {
                group.center = center;
            }
        }
    }

    fn active_ids(&self) -> Option<&[String]> {
        let drag = self.drag.as_ref()?;
        if drag.sweep {
            None
        } else {
            Some(drag.ids.as_slice())
        }
    }

    fn sweep_rect(&self) -> Option<Bounds<Pixels>> {
        self.drag.as_ref()?.sweep_rect()
    }
}

impl Blocks {
    pub(in crate::app::reading_pair::anchors) fn cancel_bundle_input(&mut self) -> bool {
        let armed = self.bundle.tying;
        self.bundle.tying = false;
        if armed {
            self.bundle.selected.clear();
            self.bundle_input.pick_center = None;
        }
        self.bundle_input.cancel() || armed
    }
}

struct Drag {
    ids: Vec<String>,
    offset: Point<Pixels>,
    origin: Point<Pixels>,
    cursor: Point<Pixels>,
    /// Allowed center positions for a group drag; the sweep area for a sweep.
    region: Bounds<Pixels>,
    sweep: bool,
}

impl Drag {
    fn moved(&self) -> bool {
        let dx = self.cursor.x - self.origin.x;
        let dy = self.cursor.y - self.origin.y;
        dx > px(DRAG_THRESHOLD)
            || dx < px(-DRAG_THRESHOLD)
            || dy > px(DRAG_THRESHOLD)
            || dy < px(-DRAG_THRESHOLD)
    }

    fn center(&self) -> Point<Pixels> {
        clamp_point(
            point(self.cursor.x - self.offset.x, self.cursor.y - self.offset.y),
            self.region,
        )
    }

    fn sweep_rect(&self) -> Option<Bounds<Pixels>> {
        if !self.sweep {
            return None;
        }
        Some(Bounds::new(
            point(self.origin.x - px(3.), self.origin.y.min(self.cursor.y)),
            gpui::size(px(6.), (self.cursor.y - self.origin.y).abs().max(px(1.))),
        ))
    }
}

enum Press {
    Sweep,
    Group {
        ids: Vec<String>,
        offset: Point<Pixels>,
        lo: Pixels,
        hi: Pixels,
    },
}

impl Overlay {
    pub(super) fn paint_bundles(
        &self,
        entity: &Entity<HeronApp>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let app = entity.read(cx);
        let blocks = app.reading_pair.as_ref().map(|pair| &pair.anchors.blocks);
        let active = blocks
            .and_then(|blocks| blocks.bundle_input.active_ids())
            .map(<[String]>::to_vec);
        let sweep = blocks.and_then(|blocks| blocks.bundle_input.sweep_rect());
        let tied = app.tool_effects.tie.clone();
        let skin = app.tool_library[1].pack.clone();

        for group in &self.bundle_plan.groups {
            if group.ids.is_empty() {
                continue;
            }
            let rect = Bounds::new(
                point(
                    group.center.x - px(CHIP_WIDTH / 2.),
                    group.center.y - px(CHIP_HEIGHT / 2.),
                ),
                gpui::size(px(CHIP_WIDTH), px(CHIP_HEIGHT)),
            );
            let highlighted = group.pinned
                || active
                    .as_deref()
                    .is_some_and(|ids| ids == group.ids.as_slice());
            parameters::Badges::paint_label(
                rect,
                format!("×{}", group.ids.len()).into(),
                0x505b63,
                highlighted,
                window,
                cx,
            );
            let p = crate::app::tool_motion::progress(
                tied.as_ref()
                    .filter(|(ids, _)| ids == &group.ids)
                    .map(|(_, s)| *s),
                235.,
                window,
                cx,
            );
            crate::app::tool_motion::buckle(window, rect, p, skin.as_ref());
            if group.pinned {
                paint_padlock(
                    window,
                    point(rect.origin.x + px(2.), rect.origin.y - px(8.)),
                );
            }
        }

        if let Some(rect) = sweep {
            window.paint_quad(gpui::fill(rect, gpui::rgba(0x465e5526)));
            window.paint_quad(gpui::fill(
                Bounds::new(rect.origin, gpui::size(px(1.), rect.size.height)),
                gpui::rgb(0x465e55),
            ));
        }
    }

    pub(super) fn capture_bundles(self: &Rc<Self>, entity: Entity<HeronApp>, window: &mut Window) {
        window.on_mouse_event({
            let overlay = self.clone();
            let entity = entity.clone();
            move |event: &gpui::MouseDownEvent, phase, window: &mut Window, cx: &mut gpui::App| {
                if !phase.capture() || event.button != MouseButton::Left {
                    return;
                }
                let position = event.position;
                let Some(index) = hovered_handle(&overlay, position, window) else {
                    return;
                };
                let press = if index == usize::MAX {
                    Press::Sweep
                } else {
                    let Some(group) = overlay.bundle_plan.groups.get(index) else {
                        return;
                    };
                    if group.ids.is_empty() {
                        return;
                    }
                    let Some((lo, hi)) = clamp_columns(&overlay, &group.ids) else {
                        return;
                    };
                    Press::Group {
                        ids: group.ids.clone(),
                        offset: point(position.x - group.center.x, position.y - group.center.y),
                        lo,
                        hi,
                    }
                };
                let click_count = event.click_count;
                let consumed = entity.update(cx, |app, cx| {
                    let editor = app.editor_scroll.bounds();
                    let Some(pair) = app.reading_pair.as_mut() else {
                        return false;
                    };
                    let blocks = &mut pair.anchors.blocks;
                    let mut unpin = false;
                    match press {
                        Press::Sweep => {
                            let tying = {
                                let state: &State = &blocks.bundle;
                                state.tying
                            };
                            if !tying {
                                return false;
                            }
                            blocks.bundle_input.cancel();
                            blocks.bundle_input.drag = Some(Drag {
                                ids: Vec::new(),
                                offset: point(px(0.), px(0.)),
                                origin: position,
                                cursor: position,
                                region: inset(editor, px(EDITOR_INSET)),
                                sweep: true,
                            });
                        }
                        Press::Group {
                            ids,
                            offset,
                            lo,
                            hi,
                        } => {
                            blocks.bundle_input.cancel();
                            blocks.bundle.selected = ids.clone();
                            if click_count == 2 {
                                blocks.bundle.restore(&ids);
                                unpin = true;
                            } else {
                                blocks.bundle_input.pick_center = Some(position);
                                blocks.bundle_input.drag = Some(Drag {
                                    ids,
                                    offset,
                                    origin: position,
                                    cursor: position,
                                    region: center_region(editor, lo, hi),
                                    sweep: false,
                                });
                            }
                        }
                    }
                    if unpin {
                        app.persist_wire_layout(cx);
                    }
                    cx.notify();
                    true
                });
                if consumed {
                    cx.stop_propagation();
                    window.prevent_default();
                }
            }
        });

        window.on_mouse_event({
            let entity = entity.clone();
            move |event: &gpui::MouseMoveEvent, phase, _window: &mut Window, cx: &mut gpui::App| {
                if !phase.capture() {
                    return;
                }
                let position = event.position;
                entity.update(cx, |app, cx| {
                    let Some(pair) = app.reading_pair.as_mut() else {
                        return;
                    };
                    let Some(drag) = pair.anchors.blocks.bundle_input.drag.as_mut() else {
                        return;
                    };
                    drag.cursor = position;
                    cx.notify();
                });
            }
        });

        window.on_mouse_event({
            let overlay = self.clone();
            let entity = entity.clone();
            move |event: &gpui::MouseUpEvent, phase, window: &mut Window, cx: &mut gpui::App| {
                if !phase.capture() || event.button != MouseButton::Left {
                    return;
                }
                let position = event.position;
                let consumed = entity.update(cx, |app, cx| {
                    let Some(pair) = app.reading_pair.as_mut() else {
                        return false;
                    };
                    let blocks = &mut pair.anchors.blocks;
                    let Some(mut drag) = blocks.bundle_input.drag.take() else {
                        return false;
                    };
                    drag.cursor = position;
                    if drag.sweep && !drag.moved() {
                        // Tie armed: a click without movement toggles the wire
                        // whose drawn route crosses the pointer.
                        if let Some(id) = nearest_crossing(&overlay, position) {
                            toggle_selected(&mut blocks.bundle.selected, id);
                            blocks.bundle_input.pick_center = Some(position);
                        }
                    } else if drag.moved() {
                        if drag.sweep {
                            // Only wires whose drawn route really crosses the
                            // swept band join the bundle; frame edges never do.
                            let Some(rect) = drag.sweep_rect() else {
                                return true;
                            };
                            let ids = crossing_wires(&overlay, rect);
                            blocks.bundle.tying = false;
                            blocks.bundle.selected.clear();
                            blocks.bundle_input.pick_center = None;
                            if ids.len() >= 2 {
                                app.tool_effects.tie =
                                    Some((ids.clone(), std::time::Instant::now()));
                                blocks.bundle.bind(ids, rect.center());
                            }
                        } else if drag.ids.len() >= 2 {
                            app.tool_effects.tie =
                                Some((drag.ids.clone(), std::time::Instant::now()));
                            blocks.bundle.pin(drag.ids.clone(), drag.center());
                        }
                        app.persist_wire_layout(cx);
                    }
                    cx.notify();
                    true
                });
                if consumed {
                    cx.stop_propagation();
                    window.prevent_default();
                }
            }
        });

        window.on_mouse_event({
            let entity = entity.clone();
            move |event: &gpui::MouseExitEvent, phase, _window: &mut Window, cx: &mut gpui::App| {
                if !phase.capture() || event.pressed_button.is_some() {
                    return;
                }
                entity.update(cx, |app, cx| {
                    let Some(pair) = app.reading_pair.as_mut() else {
                        return;
                    };
                    if pair.anchors.blocks.bundle_input.cancel() {
                        cx.notify();
                    }
                });
            }
        });
    }
}

/// Wires that may join a bundle and whose drawn route crosses `rect`. Shared by
/// the vertical sweep and by tie-armed clicks, so both use the same
/// eligibility: an omitted (hidden or detoured) stroke is not a sweepable
/// route, and an indirect routed path is still selectable by its drawn route.
fn crossing_wires(overlay: &Overlay, rect: Bounds<Pixels>) -> Vec<String> {
    overlay
        .wires
        .iter()
        .filter(|wire| !overlay.is_frame_link(wire))
        .filter(|wire| !matches!(wire.stroke, density::Stroke::Omitted))
        .filter(|wire| overlay.route(wire).crosses(rect))
        .map(|wire| wire.id.clone())
        .collect()
}

/// The closest bundle-eligible wire whose route crosses a square of radius
/// 1..=7 px around `cursor`; the first wire of the smallest square wins.
fn nearest_crossing(overlay: &Overlay, cursor: Point<Pixels>) -> Option<String> {
    for radius in 1..=7 {
        let r = radius as f32;
        let square = Bounds::new(
            point(cursor.x - px(r), cursor.y - px(r)),
            gpui::size(px(r * 2.), px(r * 2.)),
        );
        if let Some(id) = crossing_wires(overlay, square).into_iter().next() {
            return Some(id);
        }
    }
    None
}

/// Toggle one wire in the tie selection, keeping the selection order.
fn toggle_selected(selected: &mut Vec<String>, id: String) {
    match selected.iter().position(|held| held == &id) {
        Some(at) => {
            selected.remove(at);
        }
        None => selected.push(id),
    }
}

fn hovered_handle(overlay: &Overlay, position: Point<Pixels>, window: &Window) -> Option<usize> {
    let mut sweep = None;
    for (index, hitbox) in &overlay.bundle_handles {
        if !hitbox.is_hovered_at(position, window) {
            continue;
        }
        if *index == usize::MAX {
            sweep = Some(usize::MAX);
        } else {
            return Some(*index);
        }
    }
    sweep
}

/// Horizontal center range for a bundle: right of every paper port, left of
/// every code port, so the chip cannot be dropped on top of them.
fn clamp_columns(overlay: &Overlay, ids: &[String]) -> Option<(Pixels, Pixels)> {
    let mut lo: Option<Pixels> = None;
    let mut hi: Option<Pixels> = None;
    for wire in &overlay.wires {
        if !ids.iter().any(|id| id == &wire.id) {
            continue;
        }
        let paper = overlay.ports.get(wire.paper)?;
        let code = overlay.ports.get(wire.code)?;
        let left = paper.center.x + px(CHIP_GAP);
        let right = code.center.x - px(CHIP_GAP);
        lo = Some(match lo {
            Some(value) if value > left => value,
            _ => left,
        });
        hi = Some(match hi {
            Some(value) if value < right => value,
            _ => right,
        });
    }
    let lo = lo?;
    let hi = hi?;
    Some((lo, if hi < lo { lo } else { hi }))
}

fn center_region(editor: Bounds<Pixels>, lo: Pixels, hi: Pixels) -> Bounds<Pixels> {
    let height = editor.size.height - px(EDITOR_INSET * 2.);
    Bounds::new(
        point(lo, editor.origin.y + px(EDITOR_INSET)),
        gpui::size(hi - lo, if height < px(0.) { px(0.) } else { height }),
    )
}

fn inset(bounds: Bounds<Pixels>, by: Pixels) -> Bounds<Pixels> {
    let width = bounds.size.width - by - by;
    let height = bounds.size.height - by - by;
    Bounds::new(
        point(bounds.origin.x + by, bounds.origin.y + by),
        gpui::size(
            if width < px(0.) { px(0.) } else { width },
            if height < px(0.) { px(0.) } else { height },
        ),
    )
}

fn clamp_point(value: Point<Pixels>, region: Bounds<Pixels>) -> Point<Pixels> {
    let left = region.origin.x;
    let right = region.origin.x + region.size.width;
    let top = region.origin.y;
    let bottom = region.origin.y + region.size.height;
    point(
        clamp_axis(value.x, left, right),
        clamp_axis(value.y, top, bottom),
    )
}

fn clamp_axis(value: Pixels, low: Pixels, high: Pixels) -> Pixels {
    if value < low {
        low
    } else if value > high {
        high
    } else {
        value
    }
}

fn paint_padlock(window: &mut Window, origin: Point<Pixels>) {
    let color = gpui::rgb(0x465e55);
    // A hollow shackle (bar plus two posts) over a solid 7x5 body.
    let parts: [(f32, f32, f32, f32); 4] = [
        (1., 0., 5., 1.),
        (1., 1., 1., 2.),
        (5., 1., 1., 2.),
        (0., 3., 7., 5.),
    ];
    for (x, y, w, h) in parts {
        window.paint_quad(gpui::fill(
            Bounds::new(
                point(origin.x + px(x), origin.y + px(y)),
                gpui::size(px(w), px(h)),
            ),
            color,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::toggle_selected;

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn toggling_nonadjacent_ids_adds_and_removes_in_place() {
        let mut selected = ids(&["a", "b", "c"]);
        toggle_selected(&mut selected, "c".to_owned());
        assert_eq!(selected, ids(&["a", "b"]));
        toggle_selected(&mut selected, "a".to_owned());
        assert_eq!(selected, ids(&["b"]));
        toggle_selected(&mut selected, "a".to_owned());
        assert_eq!(selected, ids(&["b", "a"]));
        toggle_selected(&mut selected, "c".to_owned());
        assert_eq!(selected, ids(&["b", "a", "c"]));
    }
}
