use std::cell::RefCell;
use std::sync::Arc;

use gpui::{div, prelude::*, px, rgb, rgba, BoxShadow, Div, FontFeatures};

pub(crate) const GRID: f32 = 4.;
pub(crate) const TOPBAR_HEIGHT: f32 = 12. * GRID;
pub(crate) const SIDEBAR_WIDTH: f32 = 56. * GRID;
pub(crate) const INSPECTOR_WIDTH: f32 = 72. * GRID;
pub(crate) const CONTROL_RADIUS: f32 = 2. * GRID;
pub(crate) const CARD_RADIUS: f32 = 3. * GRID;
pub(crate) const CAPTION: f32 = 12.;
pub(crate) const BODY: f32 = 13.;
pub(crate) const TITLE: f32 = 16.;
// 等宽代码正文与行高成对，是字号阶梯的唯一例外（p4-slice-plan.md §3.4）。
pub(crate) const CODE: f32 = 12.5;
pub(crate) const CODE_LINE: f32 = 20.;
pub(crate) const CODE_GUTTER: f32 = 60.;
// 编辑器上下内边距：值照抄旧 EDITOR_*，S1 只搬位置。
pub(crate) const CODE_TOP_PAD: f32 = 6.;
pub(crate) const CODE_BOTTOM_PAD: f32 = 12.;
// 行高 / 页内页头 / 状态栏，全部是 GRID(4) 的倍数。
#[allow(dead_code)] // S0 只定义；调用点随 S2/S8 迁移
pub(crate) const ROW_COMPACT: f32 = 6. * GRID;
#[allow(dead_code)] // S0 只定义；调用点随 S2/S3 迁移
pub(crate) const ROW: f32 = 8. * GRID;
#[allow(dead_code)] // S0 只定义；调用点随 S3/S8 迁移
pub(crate) const BAR: f32 = 10. * GRID;
#[allow(dead_code)] // S0 只定义；调用点随 S3 迁移
pub(crate) const PAGE_PAD: f32 = 4. * GRID;
#[allow(dead_code)] // S0 只定义；调用点随 S3 迁移
pub(crate) const SECTION_GAP: f32 = 3. * GRID;
#[allow(dead_code)] // S0 只定义；调用点随 S8 迁移
pub(crate) const STATUS_BAR: f32 = 7. * GRID;

pub(crate) const BG: u32 = 0xF6F8FC;
pub(crate) const PANEL: u32 = 0xFFFFFF;
/// The paper needs a visible edge against its surrounding reading surface.
pub(crate) const PAPER_DESK: u32 = 0xE9EDF3;
pub(crate) const CODE_RAIL: u32 = 0xF7F9FC;
pub(crate) const SIDEBAR: u32 = 0xF5F7FA;
pub(crate) const TEXT: u32 = 0x18243B;
// Neutral wire endpoints and the unassigned wire use the same steel gray.
pub(crate) const MUTED: u32 = 0x606775;
pub(crate) const DISABLED: u32 = 0x75839A;
pub(crate) const ACCENT: u32 = 0x334EB5;
pub(crate) const ACCENT_HOVER: u32 = 0x263F9B;
pub(crate) const ACCENT_SOFT: u32 = 0xE5ECFC;
pub(crate) const DANGER: u32 = 0xAB2638;
pub(crate) const DANGER_SOFT: u32 = 0xFDECEF;
pub(crate) const LINE: u32 = 0xD9DFEA;
// 状态色与 DANGER 同族深色；只用于状态文字与左缘标记，不做大色块。
pub(crate) const WARN: u32 = 0xB45309;
pub(crate) const OK: u32 = 0x0F766E;
pub(crate) const BORDER_RGBA: u32 = 0x14213D1F;
pub(crate) const OVERLAY_RGBA: u32 = 0xFCFDFEFA;
// 八位 RRGGBBAA：warn 8% / 墨色 6% hover / 编辑器当前行 / diff 增删底。
#[allow(dead_code)] // S0 只定义；调用点随 S1 迁移
pub(crate) const WARN_SOFT: u32 = 0xB4530914;
// 未保存徽标 hover（WARN 12%）。
pub(crate) const WARN_HOVER: u32 = 0xB453091F;
#[allow(dead_code)] // S0 只定义；调用点随 S1/S2 迁移
pub(crate) const HOVER_RGBA: u32 = 0x14213D0F;
pub(crate) const CURRENT_LINE: u32 = 0xF7FAFF;
#[allow(dead_code)] // S0 只定义；调用点随 S4 迁移
pub(crate) const DIFF_ADD_RGBA: u32 = 0x0F766E14;
#[allow(dead_code)] // S0 只定义；调用点随 S4 迁移
pub(crate) const DIFF_DEL_RGBA: u32 = 0xB4233114;

fn sheet(background: gpui::Rgba, shadows: Vec<BoxShadow>) -> Div {
    div()
        .bg(background)
        .text_color(rgb(TEXT))
        .rounded(px(CARD_RADIUS))
        .border_1()
        .border_color(rgba(BORDER_RGBA))
        .shadow(shadows)
}

fn highlights() -> [BoxShadow; 2] {
    [
        BoxShadow::new(px(0.), px(1.), rgba(0xFFFFFFCC).into()).inset(),
        BoxShadow::new(px(0.), px(-1.), rgba(0x14213D0C).into())
            .blur_radius(px(2.))
            .inset(),
    ]
}

pub(in crate::app) fn surface() -> Div {
    sheet(rgb(0xFCFDFE), Vec::from(highlights())).text_size(px(BODY))
}

pub(in crate::app) fn overlay() -> Div {
    let [top, bottom] = highlights();
    let depth = BoxShadow::new(px(0.), px(GRID), rgba(0x12161E14).into()).blur_radius(px(14.));
    sheet(rgba(OVERLAY_RGBA), vec![depth, top, bottom])
}

pub(in crate::app) struct Numerals {
    inherited: FontFeatures,
    tabular: FontFeatures,
    gutter_override: RefCell<Option<(FontFeatures, FontFeatures)>>,
}

impl Numerals {
    pub(in crate::app) fn new(inherited: FontFeatures) -> Self {
        let tabular = tnum(&inherited);
        Self {
            inherited,
            tabular,
            gutter_override: RefCell::default(),
        }
    }

    pub(in crate::app) fn inherit(&mut self, features: FontFeatures) {
        if self.inherited != features {
            *self = Self::new(features);
        }
    }

    pub(in crate::app) fn features(&self) -> FontFeatures {
        self.tabular.clone()
    }

    pub(in crate::app) fn gutter(&self, mut font: gpui::Font) -> gpui::Font {
        font.features = if font.features == self.inherited {
            self.features()
        } else {
            let mut cached = self.gutter_override.borrow_mut();
            match cached.as_ref() {
                Some((source, merged)) if *source == font.features => merged.clone(),
                _ => {
                    let merged = tnum(&font.features);
                    *cached = Some((font.features.clone(), merged.clone()));
                    merged
                }
            }
        };
        font
    }
}

pub(in crate::app) fn tnum(features: &FontFeatures) -> FontFeatures {
    let mut merged = features.clone();
    let tags = Arc::make_mut(&mut merged.0);
    tags.retain(|(tag, _)| tag != "pnum" && tag != "tnum");
    tags.push(("tnum".into(), 1));
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floating_sheets_keep_card_highlights_and_add_one_drop_shadow() {
        let mut card = surface();
        let mut menu = overlay();
        let card_shadows = card.style().box_shadow.as_deref().unwrap();
        let menu_shadows = menu.style().box_shadow.as_deref().unwrap();
        let (depth, insets) = menu_shadows.split_first().unwrap();
        assert!(!depth.inset);
        assert_eq!(depth.offset.y, px(4.));
        assert_eq!(depth.blur_radius, px(14.));
        assert_eq!(insets, card_shadows);
        assert_eq!(insets.len(), 2);
        assert!(insets.iter().all(|shadow| shadow.inset));
        assert_eq!(insets[0].offset.y, px(1.));
        assert_eq!(insets[1].offset.y, px(-1.));
    }

    #[test]
    fn counters_share_features_until_inheritance_changes() {
        let base = FontFeatures::disable_ligatures();
        let mut numbers = Numerals::new(base.clone());
        let first = numbers.features();
        numbers.inherit(FontFeatures::disable_ligatures());
        assert!(Arc::ptr_eq(&first.0, &numbers.features().0));
        let mut body = gpui::font("Cascadia Mono");
        body.features = base.clone();
        let gutter = numbers.gutter(body.clone());
        assert!(Arc::ptr_eq(&first.0, &gutter.features.0));
        assert_eq!(body.features, base);
        numbers.inherit(FontFeatures::default());
        assert_eq!(numbers.features().is_calt_enabled(), None);
        let local = numbers.gutter(body.clone());
        assert_eq!(local, gutter);
        assert!(Arc::ptr_eq(
            &local.features.0,
            &numbers.gutter(body.clone()).features.0
        ));
        body.features = tnum(&base);
        assert_eq!(gutter, body);
    }

    #[test]
    fn tabular_digits_preserve_other_features_and_the_original() {
        let original = FontFeatures(Arc::new(vec![
            ("calt".into(), 0),
            ("tnum".into(), 0),
            ("pnum".into(), 1),
        ]));
        let merged = tnum(&original);
        let expected = [(String::from("calt"), 0), (String::from("tnum"), 1)];
        assert_eq!(merged.tag_value_list(), &expected);
        assert_eq!(tnum(&merged), merged);
        assert_eq!(original.tag_value_list().len(), 3);
    }
}
