use std::cell::RefCell;
use std::sync::Arc;

use gpui::{div, prelude::*, px, rgb, rgba, BoxShadow, Div, FontFeatures};

pub(crate) const GRID: f32 = 4.;
pub(crate) const TOPBAR_HEIGHT: f32 = 10. * GRID;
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
pub(crate) const CODE_TOP_PAD: f32 = 6.;
pub(crate) const CODE_BOTTOM_PAD: f32 = 12.;

/// Source row pitch for a code size. The paired reading pane ramps the
/// source type up in half-point steps, and 设置 → 通用 lets the code editor
/// go up to 20; the leading grows with the type so ascenders and descenders
/// keep their room. Steps stay whole DIP on the [`CODE_LINE`] grid.
pub(crate) fn source_leading(size: f32) -> f32 {
    if size >= 20. {
        28.
    } else if size >= 18. {
        26.
    } else if size >= 16. {
        24.
    } else if size >= 14.5 {
        22.
    } else if size >= 14. {
        21.
    } else {
        CODE_LINE
    }
}
/// Paper type size taken from the PDF's own body text. `em` is the body size
/// in page units and `page_height` the rendered page height in DIP, so the
/// current zoom enters through the page geometry instead of a separate factor.
/// 1.4× leading suits CJK glyphs, whose square forms need more room than
/// Latin, and the 6 DIP floor keeps strokes legible on a thumbnail-sized page.
pub(crate) fn paper_font(em: f32, page_height: f32) -> f32 {
    (em * page_height).max(6.)
}

/// Row pitch for [`paper_font`] type. The 1.4× ratio gives CJK glyphs their
/// room while Latin descenders still clear the next row; rounding up keeps
/// every row on the same pixel boundary as the code grid.
pub(crate) fn paper_leading(font: f32) -> f32 {
    (font * 1.4).ceil()
}
// 行高 / 页内页头 / 状态栏，全部是 GRID(4) 的倍数。
pub(crate) const ROW_COMPACT: f32 = 6. * GRID;
pub(crate) const ROW: f32 = 8. * GRID;
pub(crate) const BAR: f32 = 10. * GRID;
pub(crate) const PAGE_PAD: f32 = 4. * GRID;
pub(crate) const SECTION_GAP: f32 = 3. * GRID;
pub(crate) const STATUS_BAR: f32 = 7. * GRID;

/// GPUI paints in DIP. Snap a horizontal DIP position to a whole physical
/// pixel so a thin rule keeps its weight instead of covering two device
/// pixels. A native window always reports a positive scale factor.
pub(crate) fn snap_to_pixel(value: gpui::Pixels, scale: f32) -> gpui::Pixels {
    px((f32::from(value) * scale).round() / scale)
}

pub(crate) const BG: u32 = 0xF6F6F5;
pub(crate) const PANEL: u32 = 0xFFFFFF;
/// Neutral floating-sheet fill shared by cards, menus and their tests.
pub(crate) const SHEET: u32 = 0xFCFCFB;
/// The paper needs a visible edge against its surrounding reading surface.
pub(crate) const PAPER_DESK: u32 = 0xE9EAE8;
pub(crate) const CODE_RAIL: u32 = 0xF8F8F7;
pub(crate) const SIDEBAR: u32 = 0xF7F7F6;
pub(crate) const NAV_SELECTED: u32 = 0xE3E5E2;
pub(crate) const TEXT: u32 = 0x222421;
// Neutral wire endpoints and the unassigned wire use the same steel gray.
pub(crate) const MUTED: u32 = 0x60635F;
pub(crate) const DISABLED: u32 = 0x797D78;
pub(crate) const ACCENT: u32 = 0x383A37;
pub(crate) const ACCENT_HOVER: u32 = 0x20221F;
pub(crate) const ACCENT_SOFT: u32 = 0xECEEEB;
pub(crate) const DANGER: u32 = 0xAB2638;
pub(crate) const DANGER_SOFT: u32 = 0xFDECEF;
pub(crate) const LINE: u32 = 0xDCDDD9;
// 状态色与 DANGER 同族深色；只用于状态文字与左缘标记，不做大色块。
pub(crate) const WARN: u32 = 0xB45309;
pub(crate) const OK: u32 = 0x0F766E;
pub(crate) const BORDER_RGBA: u32 = 0x2224211F;
pub(crate) const OVERLAY_RGBA: u32 = (PANEL << 8) | 0xff;
// 八位 RRGGBBAA：warn 8% / 墨色 6% hover / 编辑器当前行 / diff 增删底。
pub(crate) const WARN_SOFT: u32 = 0xB4530914;
// 未保存徽标 hover（WARN 12%）。
pub(crate) const WARN_HOVER: u32 = 0xB453091F;
pub(crate) const HOVER_RGBA: u32 = 0x22242110;
pub(crate) const CURRENT_LINE: u32 = 0xF4F5F3;
pub(crate) const DIFF_ADD_RGBA: u32 = 0x0F766E14;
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
        BoxShadow::new(px(0.), px(-1.), rgba(0x2224210C).into())
            .blur_radius(px(2.))
            .inset(),
    ]
}

pub(in crate::app) fn surface() -> Div {
    sheet(rgb(SHEET), Vec::from(highlights())).text_size(px(BODY))
}

pub(in crate::app) fn overlay() -> Div {
    let [top, bottom] = highlights();
    let depth = BoxShadow::new(px(0.), px(GRID), rgba(0x12161E14).into()).blur_radius(px(14.));
    sheet(rgba(OVERLAY_RGBA), vec![depth, top, bottom]).rounded(px(CONTROL_RADIUS))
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
    fn overlay_fill_is_opaque_panel() {
        assert_eq!(OVERLAY_RGBA & 0xff, 255);
        assert_eq!(OVERLAY_RGBA >> 8, PANEL);
    }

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
    fn snapped_coordinates_land_on_whole_physical_pixels() {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            for value in [-3.37, -0.75, -0.5, -0.24, 0., 0.1, 12.34, 17.96, 400.49] {
                let snapped = snap_to_pixel(gpui::px(value), scale);
                let physical = f32::from(snapped) * scale;
                let moved = (physical - value * scale).abs();
                assert!(
                    (physical - physical.round()).abs() < 1e-3,
                    "{value} DIP at {scale}x snapped to {physical} physical"
                );
                assert!(
                    moved <= 0.5 + 1e-3,
                    "{value} DIP at {scale}x moved {moved} physical pixels"
                );
            }
        }
    }

    #[test]
    fn source_leading_steps_only_when_paired_type_grows() {
        assert_eq!(source_leading(CODE), CODE_LINE);
        for size in [12.5, 13., 13.5, 13.99] {
            assert_eq!(source_leading(size), 20., "{size}");
        }
        assert_eq!(source_leading(14.), 21.);
        assert_eq!(source_leading(14.5), 22.);
        assert_eq!(source_leading(15.), 22.);
        // Manual code sizes keep the same grid and stay above the type size.
        for (size, leading) in [(16., 24.), (18., 26.), (20., 28.)] {
            assert_eq!(source_leading(size), leading, "{size}");
            assert!(source_leading(size) > size);
        }
    }

    #[test]
    fn paper_font_tracks_zoom_and_floors_at_six() {
        // Zoom: the same page body scaled twice as tall paints twice the type.
        assert_eq!(paper_font(0.0078125, 1024.), 8.);
        assert_eq!(paper_font(0.0078125, 2048.), 16.);
        assert_eq!(paper_font(0.0078125, 1536.), 12.);
        // Minimum: a thumbnail-sized page keeps the 6 DIP floor.
        assert_eq!(paper_font(0.0078125, 512.), 6.);
        assert_eq!(paper_font(0.001, 100.), 6.);
    }

    #[test]
    fn paper_leading_rounds_fractional_type_up() {
        assert_eq!(paper_leading(10.), 14.);
        assert_eq!(paper_leading(12.5), 18.);
        assert_eq!(paper_leading(12.9), 19.);
        assert_eq!(paper_leading(18.), 26.);
        assert_eq!(paper_leading(6.), 9.);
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
