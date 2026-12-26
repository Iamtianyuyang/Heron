use super::*;

pub(in crate::app::reading_pair::navigator) const INSET: f32 = 2. * tokens::GRID;
pub(super) const PAGE_GROUP: f32 = 26. * tokens::GRID;
#[allow(dead_code)]
pub(super) const PAGE_COUNTER: f32 = 13. * tokens::GRID;
#[allow(dead_code)]
pub(super) const ZOOM_GROUP: f32 = 27. * tokens::GRID;
// Keep the page controls stationary when the selection or note changes.
pub(super) const FILE_MIN: f32 = 44. * tokens::GRID;
pub(super) const FILE_FULL: f32 = 56. * tokens::GRID;
pub(super) const ROUTE_MAX: f32 = 104. * tokens::GRID;
pub(in crate::app::reading_pair::navigator) const STICKY: f32 = 9. * tokens::GRID;
