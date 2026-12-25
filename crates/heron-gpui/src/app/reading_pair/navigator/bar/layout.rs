use super::*;

pub(in crate::app::reading_pair::navigator) const INSET: f32 = 2. * tokens::GRID;
pub(super) const PAGE_GROUP: f32 = 26. * tokens::GRID;
pub(super) const PAGE_COUNTER: f32 = 13. * tokens::GRID;
pub(super) const ZOOM_GROUP: f32 = 27. * tokens::GRID;
pub(super) const FILE_MIN: f32 = 9. * tokens::GRID;
pub(super) const FILE_FULL: f32 = 56. * tokens::GRID;
pub(super) const ROUTE_MAX: f32 = 90. * tokens::GRID;
pub(super) const COMPACT_TOOLS: f32 = 250. * tokens::GRID;
pub(super) const SEARCH_FROM: f32 = 280. * tokens::GRID;
pub(super) const STICKY: f32 = 9. * tokens::GRID;

#[derive(Clone, Copy)]
pub(in crate::app::reading_pair::navigator) struct Slots {
    pub file: Pixels,
    pub search: bool,
    pub annotate: bool,
    pub density: bool,
    pub inline_resume: bool,
}

impl Slots {
    fn resolve(width: Pixels) -> Self {
        let grow = ((width - px(186. * tokens::GRID)) * 0.6).max(px(0.));
        Self {
            file: (px(FILE_MIN) + grow).min(px(FILE_FULL)),
            search: width >= px(SEARCH_FROM),
            annotate: width >= px(COMPACT_TOOLS),
            density: width >= px(COMPACT_TOOLS),
            inline_resume: width >= px(400. * tokens::GRID),
        }
    }
}

impl HeronApp {
    pub(in crate::app::reading_pair::navigator) fn pair_slots(&self, width: Pixels) -> Slots {
        let mut slots = Slots::resolve(width);
        slots.density = slots.density || self.editing_paper_note();
        slots
    }
}
