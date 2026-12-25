use super::*;

pub(in crate::app::reading_pair::navigator) const INSET: f32 = 2. * tokens::GRID;
pub(super) const PAGE_GROUP: f32 = 26. * tokens::GRID;
#[allow(dead_code)]
pub(super) const PAGE_COUNTER: f32 = 13. * tokens::GRID;
#[allow(dead_code)]
pub(super) const ZOOM_GROUP: f32 = 27. * tokens::GRID;
pub(super) const FILE_MIN: f32 = 9. * tokens::GRID;
pub(super) const FILE_FULL: f32 = 56. * tokens::GRID;
pub(super) const ROUTE_MAX: f32 = 90. * tokens::GRID;
pub(super) const SEARCH_FROM: f32 = 280. * tokens::GRID;
pub(in crate::app::reading_pair::navigator) const STICKY: f32 = 9. * tokens::GRID;

/// 常驻栏只剩左簇（论文 + 页码）、右簇（关联 / 搜索 / 更多）与中间的提示位。
#[derive(Clone, Copy)]
pub(in crate::app::reading_pair::navigator) struct Slots {
    pub file: Pixels,
    pub search: bool,
    pub inline_resume: bool,
}

impl Slots {
    fn resolve(width: Pixels) -> Self {
        let grow = ((width - px(186. * tokens::GRID)) * 0.6).max(px(0.));
        Self {
            file: (px(FILE_MIN) + grow).min(px(FILE_FULL)),
            search: width >= px(SEARCH_FROM),
            inline_resume: width >= px(400. * tokens::GRID),
        }
    }
}

impl HeronApp {
    pub(in crate::app::reading_pair::navigator) fn pair_slots(&self, width: Pixels) -> Slots {
        Slots::resolve(width)
    }
}
