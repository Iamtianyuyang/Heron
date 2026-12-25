use std::cell::RefCell;
use std::sync::Arc;

use gpui::{div, prelude::*, px, rgb, rgba, BoxShadow, Div, FontFeatures};

pub(in crate::app) const GRID: f32 = 4.;
pub(in crate::app) const TOPBAR_HEIGHT: f32 = 12. * GRID;
pub(in crate::app) const SIDEBAR_WIDTH: f32 = 56. * GRID;
pub(in crate::app) const INSPECTOR_WIDTH: f32 = 72. * GRID;
pub(in crate::app) const CONTROL_RADIUS: f32 = 2. * GRID;
pub(in crate::app) const CARD_RADIUS: f32 = 3. * GRID;
pub(in crate::app) const CAPTION: f32 = 12.;
pub(in crate::app) const BODY: f32 = 13.;
pub(in crate::app) const TITLE: f32 = 16.;

pub(in crate::app) const BG: u32 = 0xF6F7F9;
pub(in crate::app) const PANEL: u32 = 0xFFFFFF;
pub(in crate::app) const SIDEBAR: u32 = 0xF9FAFB;
pub(in crate::app) const TEXT: u32 = 0x181B21;
pub(in crate::app) const MUTED: u32 = 0x606775;
pub(in crate::app) const DISABLED: u32 = 0x939BA9;
pub(in crate::app) const ACCENT: u32 = 0x245BD7;
pub(in crate::app) const ACCENT_SOFT: u32 = 0xE8EEFF;
pub(in crate::app) const DANGER: u32 = 0xB42331;
pub(in crate::app) const BORDER_RGBA: u32 = 0x14213D1F;
pub(in crate::app) const OVERLAY_RGBA: u32 = 0xFCFDFEFA;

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
