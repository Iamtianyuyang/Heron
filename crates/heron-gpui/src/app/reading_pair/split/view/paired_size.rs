use crate::app::design::tokens;

/// Reference pane width where the paired source stops using [`tokens::CODE`].
pub(super) const PAIRED_NARROW: f32 = 800.;
/// Reference pane width that earns the largest paired source type.
pub(super) const PAIRED_WIDE: f32 = 1100.;
/// Largest paired source size.
pub(super) const PAIRED_MAX: f32 = 15.;
/// Half-point ramp so a resize settles instead of jittering.
pub(super) const PAIRED_STEP: f32 = 0.5;

/// Maps a reference pane width to the paired source size. The narrower of the
/// reference and the available source width decides, so an oversized PDF pane
/// cannot widen type the source column cannot hold. Below 800 DIP the default
/// 12.5 stays; from 800 to 1100 it ramps in half points to the 15 cap.
pub(super) fn paired_code_size_for(reference: f32, available: f32) -> f32 {
    let width = reference.min(available).max(0.);
    let ratio = ((width - PAIRED_NARROW) / (PAIRED_WIDE - PAIRED_NARROW)).clamp(0., 1.);
    let steps = ((ratio * (PAIRED_MAX - tokens::CODE)) / PAIRED_STEP).round();
    (tokens::CODE + steps * PAIRED_STEP).clamp(tokens::CODE, PAIRED_MAX)
}
