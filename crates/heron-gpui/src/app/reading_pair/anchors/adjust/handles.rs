use super::geometry::FrameEdge;
use super::*;
use gpui::{CursorStyle, Hitbox, HitboxBehavior};

mod placement;
#[cfg(test)]
mod tests;

/// 悬停判定的外扩量：把手方块本身 7px，再给指针一点余量。
const HANDLE_HALO: f32 = 8.;

fn hit(bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    let mut target = bounds.dilate(px(2.5));
    if target.size.height < px(12.) {
        target.origin.y = bounds.center().y - px(6.);
        target.size.height = px(12.);
    }
    target
}

fn square_at(center: Point<Pixels>, extent: f32) -> Bounds<Pixels> {
    let half = px(extent * 0.5);
    Bounds::new(center - point(half, half), size(px(extent), px(extent)))
}

impl Handle {
    fn cursor(self, dragging: bool) -> CursorStyle {
        match self {
            Self::Move if dragging => CursorStyle::ClosedHand,
            Self::Move => CursorStyle::OpenHand,
            Self::Corner { left, top } if left == top => CursorStyle::ResizeUpLeftDownRight,
            Self::Corner { .. } => CursorStyle::ResizeUpRightDownLeft,
            Self::Edge {
                side: FrameEdge::Left | FrameEdge::Right,
            } => CursorStyle::ResizeLeftRight,
            Self::Edge {
                side: FrameEdge::Top | FrameEdge::Bottom,
            } => CursorStyle::ResizeUpDown,
        }
    }

    pub(super) fn controls(
        app: &HeronApp,
        frame: Bounds<Pixels>,
        layout: PageLayout,
    ) -> Vec<(Self, Bounds<Pixels>)> {
        let mut controls = Self::base_controls(app, frame, layout);
        let grip = controls[0].1;
        let target = hit(grip);
        if let Some(center) = app
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.blocks.selected_port.get())
            .filter(|center| target.dilate(px(6.)).contains(center))
        {
            let offset = point(px(6.), px(6.));
            let mut obstacles = vec![Bounds::from_corners(center - offset, center + offset)];
            obstacles.extend(controls[1..].iter().map(|(_, bounds)| *bounds));
            app.reserve_margin_cards(layout.page, &mut obstacles);
            controls[0].1 = placement::place(grip, frame, layout.visible, &mut obstacles);
            return controls;
        }
        let mut covering = None;
        let mut count = 0;
        app.visit_margin_cards(layout.page, |card| {
            count += 1;
            if target.intersects(&card) {
                covering = Some(card);
            }
        });
        let Some(card) = covering else {
            return controls;
        };
        let mut local = controls
            .iter()
            .map(|(_, bounds)| *bounds)
            .collect::<Vec<_>>();
        local[0] = card;
        let mut all = Vec::new();
        let obstacles = if count == 1 {
            &mut local[..]
        } else {
            all.reserve(count + 4);
            app.reserve_margin_cards(layout.page, &mut all);
            all.extend_from_slice(&local[1..]);
            &mut all[..]
        };
        controls[0].1 = placement::place(grip, frame, layout.visible, obstacles);
        controls
    }

    fn base_controls(
        app: &HeronApp,
        frame: Bounds<Pixels>,
        layout: PageLayout,
    ) -> Vec<(Self, Bounds<Pixels>)> {
        let visible = layout.page;
        let corner = |left: bool, top: bool| {
            let raw_x = if left { frame.left() } else { frame.right() };
            let raw_y = if top { frame.top() } else { frame.bottom() };
            let center = point(
                raw_x
                    .max(visible.left() + px(4.))
                    .min(visible.right() - px(4.)),
                raw_y
                    .max(visible.top() + px(4.))
                    .min(visible.bottom() - px(4.)),
            );
            (Self::Corner { left, top }, square_at(center, 7.))
        };
        let middle = frame
            .center()
            .x
            .max(visible.left() + px(12.))
            .min(visible.right() - px(12.));
        let clearance = if frame.size.width < px(36.) {
            px(20.)
        } else {
            px(13.)
        };
        let top = if frame.top() >= visible.top() + clearance {
            frame.top() - clearance
        } else {
            frame.top() + px(2.)
        };
        let grip = Bounds::new(point(middle - px(12.), top), size(px(24.), px(10.)));
        let mut controls = vec![
            (Self::Move, grip),
            corner(true, true),
            corner(false, true),
            corner(true, false),
            corner(false, false),
        ];
        if frame.size.height >= px(64.) {
            let raw_cy = frame.center().y;
            let right_y = (raw_cy + px(22.))
                .max(visible.top() + px(8.))
                .min(visible.bottom() - px(8.));
            let left_y = (raw_cy - px(22.))
                .max(visible.top() + px(8.))
                .min(visible.bottom() - px(8.));
            if (right_y - raw_cy).abs() >= px(12.) {
                let x = frame.right().clamp(visible.left(), visible.right());
                controls.push((
                    Self::Edge {
                        side: FrameEdge::Right,
                    },
                    square_at(point(x, right_y), 7.),
                ));
            }
            if (left_y - raw_cy).abs() >= px(12.) {
                let x = frame.left().clamp(visible.left(), visible.right());
                controls.push((
                    Self::Edge {
                        side: FrameEdge::Left,
                    },
                    square_at(point(x, left_y), 7.),
                ));
            }
        }
        if frame.size.width >= px(120.) {
            let raw_cx = frame.center().x;
            let top_x = (raw_cx + px(22.))
                .max(visible.left() + px(8.))
                .min(visible.right() - px(8.));
            let bottom_x = (raw_cx - px(22.))
                .max(visible.left() + px(8.))
                .min(visible.right() - px(8.));
            if (top_x - raw_cx).abs() >= px(18.) {
                let y = frame.top().clamp(visible.top(), visible.bottom());
                controls.push((
                    Self::Edge {
                        side: FrameEdge::Top,
                    },
                    square_at(point(top_x, y), 7.),
                ));
            }
            if (bottom_x - raw_cx).abs() >= px(18.) {
                let y = frame.bottom().clamp(visible.top(), visible.bottom());
                controls.push((
                    Self::Edge {
                        side: FrameEdge::Bottom,
                    },
                    square_at(point(bottom_x, y), 7.),
                ));
            }
        }
        placement::avoid_print(app, layout, frame, &mut controls);
        controls
    }
}

struct Control {
    handle: Handle,
    bounds: Bounds<Pixels>,
    hitbox: Hitbox,
    color: u32,
    /// 只是悬停出来的把手，不是选中态：描边用 hover 色，不上选中色。
    hover: bool,
    pressed: Option<Instant>,
}

impl Control {
    fn paint(self, window: &mut Window, now: Instant, reduced: bool) {
        window.set_cursor_style(self.handle.cursor(false), &self.hitbox);
        if self.bounds.size.height <= px(3.) {
            // 静止的发丝边保留色相，只降不透明度，不抢选中框。
            let idle = self.pressed.is_none() && !self.hitbox.is_hovered(window) && !self.hover;
            let ink = if idle {
                rgba((self.color << 8) | 0x98)
            } else {
                rgb(self.color)
            };
            window.paint_quad(fill(self.bounds, ink).corner_radii(px(1.)));
            return;
        }
        let grip = self.handle == Handle::Move;
        let mut background = rgb(PANEL);
        let mut ink = rgb(self.color);
        let mut border = rgb(self.color);
        if let Some(start) = self.pressed {
            let progress = motion::progress(start, now, motion::PRESS).filter(|_| !reduced);
            if progress.is_some() {
                window.request_animation_frame();
            }
            let amount = progress.map_or(1., motion::ease);
            background = rgba((self.color << 8) | (180. + 75. * amount) as u32);
            ink = rgb(PANEL);
        } else if self.hitbox.is_hovered(window) {
            background = rgb(ACCENT_SOFT);
        } else if self.hover {
            // 悬停出来的把手：描边用 hover 色，不上选中色、不抢当前选中项。
            border = rgb(ACCENT);
            ink = rgb(MUTED);
        } else if grip {
            // 静止的移动把手：中性灰，不借用选中色。
            ink = rgb(MUTED);
            border = rgba(tokens::BORDER_RGBA);
        } else {
            // 静止的角/边描边：保留色相，只降不透明度。
            border = rgba((self.color << 8) | 0x98);
        }
        window.paint_quad(
            fill(self.bounds, background)
                .border_color(border)
                .border_widths(px(if grip { 1. } else { 1.5 }))
                .corner_radii(px(if grip { 4. } else { 1.5 })),
        );
        if grip {
            for offset in [-5., 0., 5.] {
                let start = self.bounds.center() + point(px(offset - 1.), px(-2.));
                window.paint_quad(fill(Bounds::new(start, size(px(2.), px(4.))), ink));
            }
        }
    }
}

pub(in crate::app::reading_pair::anchors) struct FrameControls {
    controls: Vec<Control>,
    interrupted: bool,
}

impl FrameControls {
    pub(in crate::app::reading_pair::anchors) fn visible(
        &self,
        app: &HeronApp,
        _: &mut Window,
    ) -> bool {
        if app.frame_drag().is_some() {
            return true;
        }
        !app.paper_box_active()
            && !app.paper_gesture_active()
            && !app.pair_menu_open()
            && !app.choosing_stroke()
            && !app.research_copy_open()
    }

    pub(in crate::app::reading_pair::anchors) fn paint(
        self,
        window: &mut Window,
        now: Instant,
        reduced: bool,
    ) {
        for control in self.controls {
            control.paint(window, now, reduced || self.interrupted);
        }
    }
}

impl HeronApp {
    pub(in crate::app::reading_pair::anchors) fn reserve_frame_controls(
        &self,
        layout: PageLayout,
        occupied: &mut Vec<Bounds<Pixels>>,
    ) {
        if let Some((area, _, _)) = self
            .selected_frame(layout)
            .filter(|(_, id, _)| !self.has_reading_label(id))
        {
            occupied.extend(
                Handle::controls(self, layout.area(area), layout)
                    .into_iter()
                    .map(|(_, bounds)| bounds.dilate(px(3.))),
            );
        }
    }

    fn selected_frame(&self, layout: PageLayout) -> Option<(&PageArea, &str, u32)> {
        let selected = self.selected_region.as_deref()?;
        if !self.frame_handles_ready() {
            return None;
        }
        self.page_frames()
            .find(|(area, id, _)| *id == selected && layout.area(area).intersects(&layout.visible))
    }

    /// 把手什么时候可以出现：草稿、待写队列、批注编辑、研究复制这些会吃掉指针的
    /// 状态里不给把手，否则拖角会跟它们抢手势。
    fn frame_handles_ready(&self) -> bool {
        let Some(anchors) = self.reading_pair.as_ref().map(|pair| &pair.anchors) else {
            return false;
        };
        anchors.draft.is_none()
            && anchors.paper_queue.is_none()
            && !self.editing_paper_note()
            && !self.research_copy_open()
    }

    /// 指针附近能拿到把手的框，最内层优先（S3 规格：悬停优先、选中兜底）。
    fn hovered_frames(
        &self,
        layout: PageLayout,
        position: Point<Pixels>,
    ) -> Vec<(&PageArea, &str, u32)> {
        if !layout.visible.contains(&position) || !self.frame_handles_ready() {
            return Vec::new();
        }
        let mut frames: Vec<_> = self
            .page_frames()
            .filter(|(area, _, _)| {
                let bounds = layout.area(area);
                if !bounds.intersects(&layout.visible) {
                    return false;
                }
                if bounds.dilate(px(HANDLE_HALO)).contains(&position) {
                    return true;
                }
                // Bridge the small gap between an unselected frame and a
                // grip moved into its margin. Distant frames need no ink work.
                if !bounds.dilate(px(40.)).contains(&position) {
                    return false;
                }
                let grip = Handle::controls(self, bounds, layout)[0].1;
                hit(grip).dilate(px(6.)).contains(&position)
            })
            .collect();
        frames.sort_by_key(|(area, _, _)| {
            u64::from(area.right.saturating_sub(area.left))
                * u64::from(area.bottom.saturating_sub(area.top))
        });
        frames
    }

    fn handle_at(
        &self,
        layout: PageLayout,
        area: &PageArea,
        position: Point<Pixels>,
    ) -> Option<Handle> {
        let targets = Handle::controls(self, layout.area(area), layout);
        targets
            .iter()
            .filter(|(handle, _)| *handle != Handle::Move)
            .find(|(_, bounds)| hit(*bounds).contains(&position))
            .or_else(|| {
                targets
                    .iter()
                    .filter(|(handle, _)| *handle == Handle::Move)
                    .find(|(_, bounds)| hit(*bounds).contains(&position))
            })
            .map(|(handle, _)| *handle)
    }

    pub(in crate::app::reading_pair::anchors) fn hits_adjustment(
        &self,
        layout: PageLayout,
        position: Point<Pixels>,
    ) -> bool {
        self.frame_handle_at(layout, position).is_some()
    }

    /// 角/边 resize 把手（不含框体移动把手 Move）：用于线命中让位，符合「线 > 框体」。
    pub(in crate::app::reading_pair::anchors) fn hits_resize_handle(
        &self,
        position: Point<Pixels>,
    ) -> bool {
        self.reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.layout.get())
            .and_then(|layout| self.frame_handle_at(layout, position))
            .is_some_and(|(handle, _, _)| !matches!(handle, Handle::Move))
    }

    pub(in crate::app) fn hits_frame_adjustment(&self, position: Point<Pixels>) -> bool {
        self.reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.layout.get())
            .is_some_and(|layout| self.hits_adjustment(layout, position))
    }

    /// 悬停优先、选中兜底：未选中的框在指针靠近时也有把手，最内层赢。
    pub(super) fn frame_handle_at(
        &self,
        layout: PageLayout,
        position: Point<Pixels>,
    ) -> Option<(Handle, PageArea, String)> {
        let hovered = self.hovered_frames(layout, position);
        for (area, region, _) in hovered {
            if let Some(handle) = self.handle_at(layout, area, position) {
                return Some((handle, area.clone(), region.to_owned()));
            }
        }
        let (area, region, _) = self.selected_frame(layout)?;
        self.handle_at(layout, area, position)
            .map(|handle| (handle, area.clone(), region.to_string()))
    }

    /// 画哪一副把手：正在拖的框 > 指针悬停的框 > 选中的框。
    fn controls_frame(
        &self,
        layout: PageLayout,
        window: &mut Window,
    ) -> Option<(&PageArea, &str, u32)> {
        if let Some(region) = self
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.adjustment.as_ref())
            .map(|adjustment| adjustment.region())
        {
            if let Some(frame) = self.page_frames().find(|(_, id, _)| *id == region) {
                return Some(frame);
            }
        }
        let hovered = self
            .hovered_frames(layout, window.mouse_position())
            .into_iter()
            .next();
        // A selected word can be smaller than its four corner grips.
        // Keep those editing controls on hover, clear of the reading cue.
        let selected = self
            .selected_frame(layout)
            .filter(|(_, id, _)| !self.has_reading_label(id));
        hovered.or(selected)
    }

    pub(in crate::app::reading_pair::anchors) fn frame_controls(
        &self,
        layout: PageLayout,
        window: &mut Window,
    ) -> Option<FrameControls> {
        let (area, region, color) = self.controls_frame(layout, window)?;
        let is_selected = self.selected_region.as_deref() == Some(region);
        let anchors = &self.reading_pair.as_ref()?.anchors;
        let edit = anchors.adjustment.as_ref();
        let interrupted = edit.is_some_and(|edit| edit.epoch != anchors.motion.epoch);
        let pressed =
            edit.and_then(|edit| edit.drag().map(|drag| (drag.geometry.handle, edit.pressed)));
        let frame = layout.area(area);
        let targets = Handle::controls(self, frame, layout);
        let check_stickies = self.collecting_sticky_obstacles();
        let controls = targets
            .into_iter()
            .map(|(handle, bounds)| {
                let hitbox = window.insert_hitbox(hit(bounds), HitboxBehavior::Normal);
                if check_stickies {
                    self.record_sticky_obstacle(
                        hitbox.bounds.intersect(&hitbox.content_mask.bounds),
                    );
                }
                Control {
                    handle,
                    bounds,
                    hitbox,
                    color,
                    hover: !is_selected,
                    pressed: pressed
                        .filter(|(selected, _)| *selected == handle)
                        .map(|(_, start)| start),
                }
            })
            .collect();
        Some(FrameControls {
            controls,
            interrupted,
        })
    }

    pub(in crate::app::reading_pair::anchors) fn set_frame_drag_cursor(&self, window: &mut Window) {
        if let Some(drag) = self.frame_drag() {
            window.set_window_cursor_style(drag.geometry.handle.cursor(true));
            return;
        }
        if !self.paper_box_active() {
            let position = window.mouse_position();
            if let Some(layout) = self
                .reading_pair
                .as_ref()
                .and_then(|pair| pair.anchors.layout.get())
                .filter(|layout| layout.visible.contains(&position))
            {
                if self.frame_handle_at(layout, position).is_none()
                    && self.paper_block_at(layout, position).is_some()
                {
                    window.set_window_cursor_style(CursorStyle::OpenHand);
                }
            }
        }
    }
}
