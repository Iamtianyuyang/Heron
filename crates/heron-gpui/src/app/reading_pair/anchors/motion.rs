use super::*;
use gpui_component::animation::cubic_bezier;

pub(super) const PRESS: Duration = Duration::from_millis(100);
pub(super) const SETTLE: Duration = Duration::from_millis(155);
pub(super) const CONFIRM: Duration = Duration::from_millis(190);
pub(super) const PARAMETER: Duration = Duration::from_millis(340);
const TRAVEL: Duration = Duration::from_millis(210);

// Effects belong to one input sequence. A late write may still succeed after an
// interrupt, but it must never replay feedback over a different selection.
#[derive(Default)]
pub(super) struct Motion {
    pub(super) epoch: u64,
    observers: Option<[gpui::Subscription; 2]>,
    trace: Option<(String, bool, Instant)>,
    settled: Option<(Arc<str>, Instant)>,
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
        if self.center_view != CenterView::Document || pair.tool == PdfTool::Text {
            pair.anchors.interrupt_motion();
            return;
        }
        if pair.anchors.motion.observers.is_none() {
            pair.anchors.motion.observers = Some([
                cx.observe_window_activation(window, |app, _, cx| app.interrupt_pair_motion(cx)),
                cx.observe_window_bounds(window, |app, _, cx| app.interrupt_pair_motion(cx)),
            ]);
        }
        if pair.anchors.cue.as_ref().is_some_and(|(id, start)| {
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
