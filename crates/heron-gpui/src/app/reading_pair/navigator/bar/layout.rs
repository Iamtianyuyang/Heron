use super::*;

pub(in crate::app::reading_pair::navigator) const INSET: f32 = 2. * tokens::GRID;
pub(super) const PAGE_GROUP: f32 = 26. * tokens::GRID;
#[allow(dead_code)]
pub(super) const PAGE_COUNTER: f32 = 13. * tokens::GRID;
#[allow(dead_code)]
pub(super) const ZOOM_GROUP: f32 = 27. * tokens::GRID;
// Leave 120px for the path after the label, unsaved mark and inner padding.
pub(super) const FILE_MIN: f32 = 44. * tokens::GRID;
pub(super) const FILE_FULL: f32 = 56. * tokens::GRID;
pub(super) const ROUTE_MAX: f32 = 90. * tokens::GRID;
const PROJECT_ACTIONS_AND_ROUTE: f32 = 212. * tokens::GRID;
pub(in crate::app::reading_pair::navigator) const STICKY: f32 = 9. * tokens::GRID;

/// 常驻栏只剩左簇（论文 + 页码）、右簇（关联 / 搜索 / 更多）与中间的提示位。
#[derive(Clone, Copy)]
pub(in crate::app::reading_pair::navigator) struct Slots {
    pub file: Pixels,
}

impl HeronApp {
    pub(in crate::app::reading_pair::navigator) fn pair_slots(&self, width: Pixels) -> Slots {
        let extra = if self.custom_title_bar() {
            crate::app::chrome::CONTROLS_WIDTH
        } else {
            0.
        } + if self.has_parked_source_drafts() {
            60.
        } else {
            0.
        };
        let grow = ((width - px(PROJECT_ACTIONS_AND_ROUTE + extra)) * 0.6).max(px(0.));
        let needs_route = self
            .reading_pair
            .as_ref()
            .is_some_and(|pair| pair.navigator.current.is_some());
        let reserve = if width < px(1120.) && (needs_route || self.paper_draft_ready()) {
            80.
        } else {
            FILE_MIN
        };
        Slots {
            file: (px(reserve) + grow).min(px(FILE_FULL)),
        }
    }
}
