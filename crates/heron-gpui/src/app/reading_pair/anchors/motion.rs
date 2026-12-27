use super::*;
use crate::app::reading_pair::anchors::blocks::Route;
use gpui_component::animation::cubic_bezier;

pub(super) const PRESS: Duration = Duration::from_millis(100);
pub(super) const SETTLE: Duration = Duration::from_millis(155);
pub(super) const CONFIRM: Duration = Duration::from_millis(190);
pub(super) const PARAMETER: Duration = Duration::from_millis(340);
pub(super) const TRAVEL: Duration = Duration::from_millis(210);

/// 断线回缩 / 撤销拉出的一次性动画：210ms 内把线收进（或从）论文端口拉出。
/// `route` 为 None 表示撤销方向——线已经在 registry 里了，下一帧绘制时补上几何。
pub(super) struct Retract {
    pub(super) id: String,
    pub(super) route: Option<Route>,
    pub(super) color: u32,
    pub(super) start: Instant,
    /// true = 撤销方向（从端口拉出）；false = 断开方向（回缩进端口）。
    pub(super) outward: bool,
}

// Effects belong to one input sequence. A late write may still succeed after an
// interrupt, but it must never replay feedback over a different selection.
#[derive(Default)]
pub(super) struct Motion {
    pub(super) epoch: u64,
    observers: Option<[gpui::Subscription; 2]>,
    trace: Option<(String, bool, Instant)>,
    settled: Option<(Arc<str>, Instant)>,
    pub(super) retract: std::cell::RefCell<Option<Retract>>,
    /// 最近被动过的那条线 + 动画播放时它是否还在 registry 里：撤销/重做时
    /// 只有「在线与不在线之间翻转」才播，别的撤销不会借着它乱动（design §四.3）。
    pub(super) last_dropped: Option<(String, bool)>,
}

pub(super) fn progress(start: Instant, now: Instant, duration: Duration) -> Option<f32> {
    let elapsed = now.saturating_duration_since(start);
    (elapsed < duration).then(|| elapsed.as_secs_f32() / duration.as_secs_f32())
}

pub(super) fn ease(t: f32) -> f32 {
    cubic_bezier(0.16, 1., 0.3, 1.)(t)
}

impl Motion {
    fn interrupt(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.trace = None;
        self.settled = None;
        *self.retract.borrow_mut() = None;
    }

    pub(super) fn confirm_link(&mut self, epoch: u64, id: &str, from_paper: bool, now: Instant) {
        if epoch == self.epoch {
            self.trace = Some((id.to_owned(), from_paper, now));
        }
    }

    pub(super) fn travel(&self, id: &str, now: Instant) -> Option<f32> {
        let (link, forward, start) = self.trace.as_ref()?;
        if id != link {
            return None;
        }
        let t = progress(*start, now, TRAVEL)?;
        Some(if *forward { t } else { 1. - t })
    }

    pub(super) fn trace_position(&self, id: &str, now: Instant) -> Option<f32> {
        let t = self.travel(id, now)?;
        let (_, forward, _) = self.trace.as_ref()?;
        Some(if *forward { ease(t) } else { 1. - ease(1. - t) })
    }

    pub(super) fn confirm_frame(&mut self, epoch: u64, id: Arc<str>, now: Instant) {
        if epoch == self.epoch {
            self.settled = Some((id, now));
        }
    }

    pub(super) fn settle(&self, region: &str, now: Instant) -> Option<f32> {
        let (id, start) = self.settled.as_ref()?;
        if id.as_ref() != region {
            return None;
        }
        progress(*start, now, SETTLE)
    }

    /// 断开：线已经不在 registry 里了，几何取自它最后一次绘制时的 route。
    pub(super) fn begin_retract(&mut self, id: &str, route: &Route, color: u32, now: Instant) {
        *self.retract.borrow_mut() = Some(Retract {
            id: id.to_owned(),
            route: Some(route.clone()),
            color,
            start: now,
            outward: false,
        });
        self.last_dropped = Some((id.to_owned(), false));
    }

    /// 撤销断线：线刚回到 registry，几何要等下一帧绘制时补。
    pub(super) fn begin_retract_out(&mut self, id: &str, now: Instant) {
        *self.retract.borrow_mut() = Some(Retract {
            id: id.to_owned(),
            route: None,
            color: 0,
            start: now,
            outward: true,
        });
    }

    /// 撤销方向的几何补全：绘制到自己那条线时把当前 route/色调交给动画。
    pub(super) fn adopt_retract(&self, id: &str, route: &Route, color: u32) {
        let Ok(mut slot) = self.retract.try_borrow_mut() else {
            return;
        };
        let Some(retract) = slot.as_mut() else {
            return;
        };
        if retract.outward && retract.route.is_none() && retract.id == id {
            retract.route = Some(route.clone());
            retract.color = color;
        }
    }
}

impl PageAnchors {
    pub(super) fn interrupt_motion(&mut self) {
        self.motion.interrupt();
        self.cue = None;
        self.blocks.refusal = None;
        let held = self.blocks.dragging();
        self.blocks.callout.get_mut().interrupt(held);
    }
}

impl HeronApp {
    /// 最近断开/重做掉的那条线，以及播放时它是否还在（撤销/重做靠这两点判方向）。
    pub(in crate::app) fn dropped_wire(&self) -> Option<(String, bool)> {
        self.reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.motion.last_dropped.clone())
    }

    pub(in crate::app) fn mark_dropped_wire_visible(&mut self, visible: bool) {
        if let Some(pair) = &mut self.reading_pair {
            if let Some((id, _)) = pair.anchors.motion.last_dropped.take() {
                pair.anchors.motion.last_dropped = Some((id, visible));
            }
        }
    }

    /// 撤销断线：把线从论文端口按原方向拉出来（design/s3 §四.3）。
    pub(in crate::app) fn begin_dropped_wire_retract_out(
        &mut self,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        if let Some(pair) = &mut self.reading_pair {
            pair.anchors.motion.begin_retract_out(id, now);
        }
        cx.notify();
    }

    pub(in crate::app) fn interrupt_pair_motion(&mut self, cx: &mut Context<Self>) {
        if let Some(pair) = &mut self.reading_pair {
            let anchors = &mut pair.anchors;
            if anchors.motion.trace.is_some()
                || anchors.motion.settled.is_some()
                || anchors.cue.is_some()
                || anchors.blocks.refusal.is_some()
                || anchors.blocks.callout.get_mut().visible()
            {
                cx.notify();
            }
            pair.anchors.interrupt_motion();
        }
    }

    pub(in crate::app) fn prepare_pair_motion(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.discard_stale_reveal();
        let Some(pair) = &mut self.reading_pair else {
            return;
        };
        if self.center_view != CenterView::Document {
            pair.anchors.interrupt_motion();
            return;
        }
        if pair.anchors.motion.observers.is_none() {
            pair.anchors.motion.observers = Some([
                cx.observe_window_activation(window, |app, _, cx| app.interrupt_pair_motion(cx)),
                cx.observe_window_bounds(window, |app, _, cx| app.interrupt_pair_motion(cx)),
            ]);
        }
        if pair.anchors.cue.as_ref().is_some_and(|(id, start, _)| {
            self.selected_link.as_ref() != Some(id)
                || progress(*start, cx.background_executor().now(), PARAMETER).is_none()
        }) {
            pair.anchors.cue = None;
        }
        if cx.reduce_motion() {
            pair.anchors.motion.interrupt();
            pair.anchors.cue = None;
        }
    }

    pub(super) fn capture_motion_scroll(entity: Entity<Self>, window: &mut Window) {
        window.on_mouse_event(move |_: &gpui::ScrollEvent, phase, _, cx| {
            if phase.capture() {
                entity.update(cx, Self::interrupt_pair_motion);
            }
        });
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::app::reading_pair::anchors) fn frame(
        view: &mut gpui::VisualTestContext,
        millis: u64,
    ) -> usize {
        view.executor().advance_clock(Duration::from_millis(millis));
        let callbacks = view.update(|window, cx| window.simulate_next_frame(cx));
        view.run_until_parked();
        callbacks
    }

    pub(in crate::app::reading_pair::anchors) fn assert_idle(view: &mut gpui::VisualTestContext) {
        assert_eq!(frame(view, 16), 0);
        assert_eq!(frame(view, 16), 0);
    }

    #[test]
    fn travel_is_directional_bounded_and_owned_by_the_committed_selection() {
        let now = Instant::now();
        let mut motion = Motion::default();
        for (forward, start) in [(true, 0.), (false, 1.)] {
            motion.confirm_link(motion.epoch, "link", forward, now);
            assert_eq!(motion.travel("link", now), Some(start));
            assert_eq!(motion.travel("other", now), None);
            assert_eq!(motion.travel("link", now + TRAVEL / 2), Some(0.5));
            assert_eq!(motion.travel("link", now + TRAVEL), None);
        }
    }

    #[test]
    fn trace_eases_from_the_initiating_end_and_stops_on_interrupt_or_deadline() {
        let now = Instant::now();
        let mut motion = Motion::default();
        for forward in [true, false] {
            motion.confirm_link(motion.epoch, "link", forward, now);
            let at = |elapsed| motion.trace_position("link", now + elapsed);
            assert_eq!(at(Duration::ZERO), Some(if forward { 0. } else { 1. }));
            let mid = at(TRAVEL / 2).unwrap();
            let distance = if forward { mid } else { 1. - mid };
            assert!((0.95..0.99).contains(&distance));
            assert_eq!(at(TRAVEL), None);
            motion.interrupt();
            assert_eq!(motion.trace_position("link", now), None);
        }
    }

    /// S3b ③：断开是从端口回缩，撤销是从同一个端口拉出，两端都受 210ms 与同一张几何约束。
    #[test]
    fn retract_runs_both_directions_over_the_same_geometry_and_clears_on_interrupt() {
        let now = Instant::now();
        let route = Route::direct(point(px(10.), px(20.)), point(px(300.), px(400.)));
        let mut motion = Motion::default();
        motion.begin_retract("lnk", &route, 0x123456, now);
        {
            let into = motion.retract.borrow();
            let into = into.as_ref().expect("disconnect retracts immediately");
            assert!(!into.outward);
            assert!(into.route.is_some(), "断开时几何只能来自离线前的快照");
        }
        assert_eq!(
            motion
                .last_dropped
                .as_ref()
                .map(|(id, present)| (id.as_str(), *present)),
            Some(("lnk", false))
        );

        // 撤销方向：线回来了，几何等下一帧补。
        motion.begin_retract_out("lnk", now);
        assert!(motion.retract.borrow().as_ref().unwrap().route.is_none());
        assert!(motion.retract.borrow().as_ref().unwrap().outward);
        motion.adopt_retract("other", &route, 1);
        assert!(
            motion.retract.borrow().as_ref().unwrap().route.is_none(),
            "别的线不许把几何塞进来"
        );
        motion.adopt_retract("lnk", &route, 0x654321);
        assert_eq!(
            motion.retract.borrow().as_ref().unwrap().color,
            0x654321,
            "撤销方向要用当前线色补上几何与色调"
        );
        // 半程也要画得出来（回缩比例 0.5 时有内容），到头则什么都不画。
        assert!(route.up_to(0.5, 1.25).is_some());
        assert!(route.up_to(0., 1.25).is_none());
        assert!(route.up_to(1., 1.25).is_some());
        motion.interrupt();
        assert!(motion.retract.borrow().is_none(), "新输入要打断回缩");
    }

    #[test]
    fn new_input_cancels_in_flight_and_late_confirmations() {
        let now = Instant::now();
        let mut motion = Motion::default();
        let epoch = motion.epoch;
        motion.confirm_frame(epoch, "parent".into(), now);
        assert_eq!(motion.settle("parent", now), Some(0.));
        assert_eq!(motion.settle("child", now), None);
        assert_eq!(motion.settle("parent", now + SETTLE), None);
        motion.interrupt();
        motion.confirm_frame(epoch, "parent".into(), now);
        motion.confirm_link(epoch, "link", true, now);
        assert_eq!(motion.travel("link", now), None);
        assert_eq!(motion.settle("parent", now), None);
    }
}
