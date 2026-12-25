use std::collections::BTreeMap;

use super::*;
use geometry::{Geometry, Handle};
use heron_app::PdfAreaEdit;

mod commit;
mod geometry;
mod handles;
#[cfg(test)]
mod tests;

struct Drag {
    geometry: Geometry,
    plan: PdfAreaEdit,
    editor: editor::drag::Cache,
    ports: RefCell<routing::PortCache>,
    spread: RefCell<blocks::SpreadCache>,
    wires: RefCell<blocks::WirePaths>,
    _observers: [gpui::Subscription; 2],
}

enum Phase {
    Dragging(Box<Drag>),
    Verifying,
    Saving,
}

pub(super) struct Adjustment {
    region: Arc<str>,
    epoch: u64,
    pressed: Instant,
    activate_on_click: bool,
    phase: Phase,
    pub(super) preview: BTreeMap<String, PageArea>,
}

impl Adjustment {
    fn drag(&self) -> Option<&Drag> {
        match &self.phase {
            Phase::Dragging(drag) => Some(drag),
            _ => None,
        }
    }

    pub(super) fn dragging(&self) -> bool {
        self.drag().is_some()
    }

    /// 正在被拖的那个框：把手要跟着它画，而不是跟着选中项。
    pub(super) fn region(&self) -> &str {
        &self.region
    }

    pub(super) fn saving(&self) -> bool {
        matches!(self.phase, Phase::Saving)
    }

    pub(super) fn hint(&self) -> &'static str {
        match self.drag().map(|drag| drag.geometry.handle) {
            Some(Handle::Move) => "移动选框及子框 · 松手保存，Esc 取消",
            Some(Handle::Corner { .. }) => "调整选框 · 松手保存，Esc 取消",
            Some(Handle::Edge { .. }) => "调整选框 · 松手保存，Esc 取消",
            None if self.saving() => "正在保存选框，请稍候",
            None => "正在核对论文 · Esc 取消",
        }
    }

    fn update(&mut self, position: Point<Pixels>) -> Result<(), String> {
        let Phase::Dragging(drag) = &self.phase else {
            return Ok(());
        };
        let target = drag.geometry.target(position);
        if target == drag.geometry.original {
            self.preview.clear();
        } else if self.preview.get(self.region.as_ref()) != Some(&target) {
            self.preview = drag
                .plan
                .preview(&target)
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}

impl HeronApp {
    pub(in crate::app) fn frame_editor_cache(&self) -> Option<&editor::drag::Cache> {
        Some(&self.frame_drag()?.editor)
    }

    pub(super) fn frame_wire_paths(&self) -> Option<&RefCell<blocks::WirePaths>> {
        Some(&self.frame_drag()?.wires)
    }

    pub(super) fn frame_paper_ports(&self) -> Option<&RefCell<routing::PortCache>> {
        Some(&self.frame_drag()?.ports)
    }

    pub(super) fn frame_paper_spread(&self) -> Option<&RefCell<blocks::SpreadCache>> {
        Some(&self.frame_drag()?.spread)
    }

    fn frame_drag(&self) -> Option<&Drag> {
        self.reading_pair
            .as_ref()?
            .anchors
            .adjustment
            .as_ref()?
            .drag()
    }

    pub(super) fn begin_adjustment(
        &mut self,
        layout: PageLayout,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((handle, area, region)) = self.frame_handle_at(layout, position) else {
            return false;
        };
        self.start_adjustment(layout, handle, area, region, position, false, window, cx)
    }

    pub(super) fn begin_frame_move(
        &mut self,
        layout: PageLayout,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(id) = self.paper_block_at(layout, position) else {
            return false;
        };
        let Some(area) = self
            .page_frames()
            .find(|(area, region_id, _)| *region_id == id && layout.area(area).contains(&position))
            .map(|(area, _, _)| area.clone())
        else {
            return false;
        };
        if (self.selected_region.as_deref() != Some(id.as_str()) || self.selected_link.is_some())
            && !self.select_region_in_memory(&id, cx)
            && (self.selected_region.as_deref() != Some(id.as_str())
                || self.selected_link.is_some())
        {
            return true;
        }
        self.start_adjustment(layout, Handle::Move, area, id, position, true, window, cx);
        true
    }

    #[allow(clippy::too_many_arguments)] // debt: 参数聚合后再去掉
    fn start_adjustment(
        &mut self,
        layout: PageLayout,
        handle: Handle,
        area: PageArea,
        region: String,
        position: Point<Pixels>,
        activate_on_click: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self
            .reading_pair
            .as_ref()
            .is_some_and(|pair| pair.anchors.adjustment.is_some())
        {
            return true;
        }
        let Some(session) = &self.session else {
            return true;
        };
        let plan = match session.begin_pdf_area_edit(&region, &area) {
            Ok(plan) => plan,
            Err(error) => {
                self.status = Status {
                    tone: Tone::Warn,
                    message: error.to_string(),
                };
                cx.notify();
                return true;
            }
        };
        let geometry = Geometry::new(
            layout.page,
            handle,
            position,
            area,
            plan.parent_area(),
            plan.children(),
        );
        let observers = [
            cx.observe_window_activation(window, |app, window, cx| {
                if !window.is_window_active() {
                    app.cancel_paper_box(cx);
                }
            }),
            cx.observe_window_bounds(window, |app, _, cx| {
                app.cancel_paper_box(cx);
            }),
        ];
        if let Some(pair) = &mut self.reading_pair {
            pair.anchors.adjustment = Some(Adjustment {
                epoch: pair.anchors.motion.epoch,
                pressed: cx.background_executor().now(),
                activate_on_click,
                region: region.into(),
                preview: BTreeMap::new(),
                phase: Phase::Dragging(Box::new(Drag {
                    geometry,
                    plan,
                    editor: editor::drag::Cache::default(),
                    ports: RefCell::default(),
                    spread: RefCell::default(),
                    wires: RefCell::default(),
                    _observers: observers,
                })),
            });
            self.status.clear_paper_cancellation();
        }
        window.focus(&self.root_focus, cx);
        cx.notify();
        true
    }

    fn update_adjustment(&mut self, position: Point<Pixels>, finish: bool, cx: &mut Context<Self>) {
        let Some(pair) = &mut self.reading_pair else {
            return;
        };
        let Some(edit) = &mut pair.anchors.adjustment else {
            return;
        };
        let Some(drag) = edit.drag() else { return };
        if pair
            .anchors
            .layout
            .get()
            .is_none_or(|layout| layout.page != drag.geometry.page)
        {
            self.cancel_paper_box(cx);
            return;
        }
        cx.notify();
        if let Err(message) = edit.update(position) {
            self.status = Status {
                tone: Tone::Warn,
                message,
            };
            if finish {
                pair.anchors.adjustment = None;
            }
            return;
        }
        if finish {
            let Some(target) = edit.preview.get(edit.region.as_ref()).cloned() else {
                let activate = edit.activate_on_click;
                let id = edit.region.to_string();
                pair.anchors.adjustment = None;
                if activate {
                    self.activate_block_port(&id, true, position, false, cx);
                }
                return;
            };
            let Phase::Dragging(drag) = std::mem::replace(&mut edit.phase, Phase::Verifying) else {
                return;
            };
            let id = edit.region.clone();
            self.verify_frame_change(id, drag.plan, target, cx);
        }
    }

    pub(super) fn capture_page_drag(entity: Entity<Self>, window: &mut Window) {
        let moving = entity.clone();
        window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _window, cx| {
            if !phase.capture() {
                return;
            }
            let app = moving.read(cx);
            if app.frame_drag().is_some() {
                moving.update(cx, |app, cx| {
                    if event.pressed_button == Some(MouseButton::Left) {
                        #[cfg(debug_assertions)]
                        if let Some(probe) = app.drag_cache_probe() {
                            probe.moves.inc();
                            if _window.is_window_hovered() {
                                probe.moves_hovered.inc();
                            }
                        }
                        app.update_adjustment(event.position, false, cx);
                    } else {
                        app.cancel_paper_box(cx);
                    }
                });
                cx.stop_propagation();
            } else if app
                .reading_pair
                .as_ref()
                .is_some_and(|pair| pair.margins.dragging())
            {
                moving.update(cx, |app, cx| app.move_margin_card(event, cx));
                cx.stop_propagation();
            }
        });
        window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
            if phase.capture() && entity.read(cx).frame_drag().is_some() {
                entity.update(cx, |app, cx| {
                    if event.button == MouseButton::Left {
                        app.update_adjustment(event.position, true, cx);
                    } else {
                        app.cancel_paper_box(cx);
                    }
                });
                cx.stop_propagation();
            }
        });
    }
}
