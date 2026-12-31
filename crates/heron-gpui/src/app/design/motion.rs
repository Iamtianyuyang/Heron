use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, App, ElementId, IntoElement, SpringAnimation, SpringConfig,
    SpringPlayback, Window,
};
use gpui_component::animation::cubic_bezier;

#[cfg(test)]
mod tests;

const ROW_LIMIT: usize = 8;
const ROW_DELAY: Duration = Duration::from_millis(16);
const ROW_DURATION: Duration = Duration::from_millis(160);

/// A restrained fade used when a region's content is replaced in place.
/// The element keeps its layout slot; only opacity animates.
pub(in crate::app) fn appear<E: IntoElement + gpui::Styled + 'static>(
    element: E,
    id: impl Into<ElementId>,
    cx: &App,
) -> gpui::AnyElement {
    if cx.reduce_motion() {
        return element.into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(ROW_DURATION).with_easing(cubic_bezier(0.16, 1., 0.3, 1.)),
            |el, t| el.opacity(0.65 + 0.35 * t),
        )
        .into_any_element()
}

pub(super) fn spring(target: f32, animate: bool) -> SpringAnimation<f32> {
    let spring = SpringAnimation::new(SpringConfig::new(360., 32., 1.)).to(target);
    if animate {
        spring
    } else {
        spring.playback(SpringPlayback::Completed)
    }
}

#[derive(Default)]
pub(in crate::app) struct Entrance {
    start: Option<Instant>,
    rows: Vec<ElementId>,
    done: bool,
}

impl Entrance {
    pub(in crate::app) fn sample(
        &mut self,
        visible: &[ElementId],
        window: &Window,
        cx: &App,
    ) -> [f32; ROW_LIMIT] {
        let animate = !cx.reduce_motion() && window.is_visible();
        let values = self.advance(visible, cx.background_executor().now(), animate);
        if self.start.is_some() && !self.done {
            window.request_animation_frame();
        }
        values
    }

    fn advance(&mut self, visible: &[ElementId], now: Instant, animate: bool) -> [f32; ROW_LIMIT] {
        let mut values = [1.; ROW_LIMIT];
        if self.done || (self.start.is_none() && visible.is_empty()) {
            return values;
        }
        let visible = &visible[..visible.len().min(ROW_LIMIT)];
        if self.start.is_none() {
            self.rows.extend_from_slice(visible);
        }
        let elapsed = now.saturating_duration_since(*self.start.get_or_insert(now));
        let end = ROW_DURATION + ROW_DELAY * visible.len().saturating_sub(1) as u32;
        if !animate || self.rows.as_slice() != visible || elapsed >= end {
            self.done = true;
            self.rows.clear();
            return values;
        }
        let ease = cubic_bezier(0.16, 1., 0.3, 1.);
        for (rank, value) in values.iter_mut().take(visible.len()).enumerate() {
            let local = elapsed.saturating_sub(ROW_DELAY * rank as u32);
            *value = ease(local.as_secs_f32() / ROW_DURATION.as_secs_f32());
        }
        values
    }
}
