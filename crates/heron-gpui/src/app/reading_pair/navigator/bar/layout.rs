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
pub(super) const ROUTE_MAX: f32 = 176. * tokens::GRID;
pub(in crate::app::reading_pair::navigator) const STICKY: f32 = 9. * tokens::GRID;

#[derive(Clone, Copy)]
pub(super) struct Header {
    pub file: Pixels,
    pub title: Pixels,
    pub space: Pixels,
    pub detail: bool,
    pub symbol: bool,
}

impl Header {
    pub fn new(width: Pixels, file_start: Pixels, seam: Option<Pixels>) -> Self {
        let normal = px(if width < px(1200.) {
            FILE_MIN
        } else {
            FILE_FULL
        });
        let Some(seam) = seam else {
            return Self {
                file: normal,
                title: px(0.),
                space: px(0.),
                detail: true,
                symbol: true,
            };
        };
        // Two 4px gaps separate the file, pager and route. The centre of the
        // route marker is 4 + 18/2 pixels after the passage button.
        let available = seam - file_start - px(PAGE_GROUP + 2. * tokens::GRID + 13.);
        // When the sidebar returns, aim for 156 on the filename by trading up
        // to 24 from the passage. Tight splits keep the original 132 minimum,
        // and ample splits leave the file at its full width.
        let file = normal
            .min((available - px(156.)).max((available - px(132.)).clamp(px(132.), px(156.))));
        // Keep the identifier before spending the remaining pixels on the
        // decorative code glyph and source label. Use the live split, since
        // resizing either side can invert the usual window-size assumptions.
        let source = width - seam;
        let symbol = source >= px(448.);
        let detail = source >= px(688.);
        let title = (available - file).clamp(px(60.), px(204.));
        let space = (available - file - title).max(px(0.));
        Self {
            file,
            title,
            space,
            detail,
            symbol,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_returns_to_156_on_sidebar_break_and_keeps_132_at_tight_split() {
        let returned = Header::new(px(1120.), px(224.), Some(px(637.)));
        assert_eq!(returned.file, px(156.));
        assert_eq!(returned.title, px(132.));

        let tight = Header::new(px(1120.), px(224.), Some(px(600.)));
        assert_eq!(tight.file, px(132.));

        let ample = Header::new(px(1440.), px(224.), Some(px(900.)));
        assert_eq!(ample.file, px(224.));
    }
}
