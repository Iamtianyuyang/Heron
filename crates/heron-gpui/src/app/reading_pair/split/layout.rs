use super::*;
use crate::app::design::tokens;
use crate::app::pdf::zoom::reflow_offset;

const SPLIT_MIN: f32 = 896.;
const COMPACT_MIN: f32 = 580.;
const PAPER_PREFERRED: f32 = 400.;
const PAPER_MIN: f32 = 280.;
const SOURCE_MIN: f32 = 480.;
const SOURCE_MIN_COMPACT: f32 = 300.;
pub(super) const RESTORE_WIDTH: f32 = 32.;

pub(super) fn shared_aux(viewport: Pixels) -> bool {
    viewport < px(crate::app::mcp::MCP_DOCK_WIDTH + SPLIT_MIN + tokens::INSPECTOR_WIDTH)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Geometry {
    pub left: Pixels,
    pub width: Pixels,
    pub has_aux: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Columns {
    pub paper: Pixels,
    pub hidden: Option<CollapsedPane>,
}

/// Smallest manual strip a drag may settle on while both panes stay readable.
const GAP_MIN: f32 = 40.;

/// Room the strip may use before either pane drops below its minimum. The
/// automatic gap and a manual drag share this bound, so a resize re-clamps a
/// manual width instead of letting it squeeze a pane.
pub(super) fn gap_ceiling(width: Pixels, paper: Pixels) -> Pixels {
    let paper_room = (paper - px(1.) - px(PAPER_MIN)) * 2.;
    // The source pane keeps the floor the paper column reserved for it, so a
    // pair that is not compact still gets `SOURCE_MIN` after the wire gap is
    // split between the two panes.
    let source_min = if width < px(SPLIT_MIN) {
        px(SOURCE_MIN_COMPACT)
    } else {
        px(SOURCE_MIN)
    };
    let source_room = (width - paper - source_min) * 2.;
    paper_room.min(source_room).max(px(0.))
}

/// Neutral breathing room between the document and its source. The gap is
/// hidden with a collapsed pane or the triple table, takes at most 14% of the
/// pair width (capped at 260 DIP), and shrinks before either pane loses its
/// minimum, so a narrow window keeps both readable.
pub(super) fn wire_gap_for(
    width: Pixels,
    paper: Pixels,
    triple: bool,
    hidden: Option<CollapsedPane>,
) -> Pixels {
    if triple || hidden.is_some() {
        return px(0.);
    }
    let nominal = (width * 0.14).min(px(260.));
    nominal.min(gap_ceiling(width, paper))
}

/// Manual strip width from a grip drag: `preferred` is clamped to a 40 DIP
/// floor when the room allows one and to [`gap_ceiling`] so both panes keep
/// their minimums. A collapsed pane or the triple table leaves no strip.
pub(super) fn manual_gap_for(
    width: Pixels,
    paper: Pixels,
    preferred: Pixels,
    triple: bool,
    hidden: Option<CollapsedPane>,
) -> Pixels {
    if triple || hidden.is_some() {
        return px(0.);
    }
    let ceiling = gap_ceiling(width, paper);
    preferred.max(px(GAP_MIN).min(ceiling)).min(ceiling)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Inspector {
    #[default]
    Hidden,
    Docked,
    Drawer,
}

struct Panels {
    geometry: Geometry,
    compact: bool,
    inspector: Inspector,
}

impl Panels {
    fn resolve(
        viewport: Pixels,
        dock: bool,
        sidebar: Option<Pixels>,
        inspector: Option<bool>,
    ) -> Self {
        let reserved = if dock {
            px(crate::app::mcp::MCP_DOCK_WIDTH)
        } else {
            px(0.)
        };
        let available = (viewport - reserved).max(px(0.));
        let shared = dock && shared_aux(viewport);
        let room = (available - px(SPLIT_MIN)).max(px(0.));
        let preferred = sidebar.unwrap_or(px(tokens::SIDEBAR_WIDTH));
        let compact = room < preferred.min(px(tokens::SIDEBAR_WIDTH));
        let left = if compact {
            px(0.)
        } else {
            sidebar.unwrap_or_default().min(room)
        };
        let fits = room - left >= px(tokens::INSPECTOR_WIDTH);
        let (inspector, right) = match (inspector, fits, shared) {
            (None, _, _) | (Some(false), _, _) => (Inspector::Hidden, px(0.)),
            (Some(true), _, true) => (Inspector::Hidden, px(0.)),
            (Some(true), true, false) => (Inspector::Docked, px(tokens::INSPECTOR_WIDTH)),
            (Some(true), false, false) => (Inspector::Drawer, px(tokens::INSPECTOR_WIDTH)),
        };
        let left = if inspector == Inspector::Drawer {
            left.min((available - right - px(COMPACT_MIN)).max(px(0.)))
        } else {
            left
        };
        Self {
            geometry: Geometry {
                left,
                width: (available - left - right).max(px(0.)),
                has_aux: dock || right > px(0.),
            },
            compact,
            inspector,
        }
    }
}

impl Geometry {
    pub(super) fn workspace(
        view: gpui::Size<Pixels>,
        dock: bool,
        pair: &mut ReadingPair,
        sidebar: Option<Pixels>,
        dragging: bool,
    ) -> Self {
        let preferred = sidebar.unwrap_or(px(tokens::SIDEBAR_WIDTH));
        let previous = pair.split.inspector;
        let inspector = if pair.split.drawer {
            Some(false)
        } else if dragging {
            Some(previous != Inspector::Hidden)
        } else {
            pair.split.inspector_preference
        };
        let panels = Panels::resolve(
            view.width,
            dock,
            pair.sidebar_open.then_some(preferred),
            inspector,
        );
        pair.split.compact = panels.compact;
        pair.split.drawer &= panels.compact;
        pair.split.inspector = if pair.split.drawer {
            Inspector::Hidden
        } else {
            panels.inspector
        };
        panels.geometry
    }

    pub(super) fn single(self) -> bool {
        self.width > px(0.) && self.width < px(if self.has_aux { COMPACT_MIN } else { SPLIT_MIN })
    }

    pub(super) fn paper(self, ratio: f32) -> Pixels {
        if self.width < px(SPLIT_MIN) {
            let upper = (self.width - px(SOURCE_MIN_COMPACT)).max(px(0.));
            let floor = px(PAPER_MIN).min(upper);
            return (self.width * ratio.clamp(0.1, 0.9)).clamp(floor, upper);
        }
        let upper = (self.width - px(SOURCE_MIN)).max(px(0.));
        (self.width * ratio.clamp(0.1, 0.9)).clamp(px(PAPER_PREFERRED).min(upper), upper)
    }

    pub(super) fn target(self, position: Pixels, preferred: f32) -> SplitLayout {
        let ratio = (position - self.left) / self.width;
        let collapsed = if ratio < 0.1 {
            Some(CollapsedPane::Paper)
        } else if ratio > 0.9 {
            Some(CollapsedPane::Source)
        } else {
            None
        };
        SplitLayout {
            ratio: if collapsed.is_some() {
                preferred
            } else {
                ratio
            },
            collapsed,
        }
    }
}

impl ReadingPair {
    pub(in crate::app) fn paper_pane_width(&self) -> Pixels {
        self.split.paper_width
    }
    pub(in crate::app) fn navigation_width(&self) -> Pixels {
        self.split.geometry.left
    }

    pub(in crate::app::reading_pair) fn source_start(&self) -> Pixels {
        self.navigation_width() + self.split.paper_width + self.split.wire_gap + px(1.)
    }

    pub(in crate::app) fn sidebar_room(&self) -> Option<Pixels> {
        let geometry = self.split.geometry;
        (!self.split.compact).then_some(geometry.left + geometry.width - px(SPLIT_MIN))
    }
}

impl Split {
    /// Strip width for this frame. A live grip drag previews its clamped width;
    /// a finished drag keeps the manual preference in this session only, and
    /// without one the automatic width is unchanged.
    pub(super) fn gap_for(
        &self,
        width: Pixels,
        paper: Pixels,
        triple: bool,
        hidden: Option<CollapsedPane>,
    ) -> Pixels {
        let manual = self
            .press
            .as_ref()
            .and_then(|press| press.gap_preview)
            .or(self.gap_width);
        match manual {
            Some(preferred) => manual_gap_for(width, paper, preferred, triple, hidden),
            None => wire_gap_for(width, paper, triple, hidden),
        }
    }

    pub(super) fn columns(&mut self, stored: SplitLayout, editing: bool) -> Columns {
        let hidden = if self.geometry.single() {
            Some(*self.fallback.get_or_insert_with(|| {
                stored.collapsed.unwrap_or(if editing {
                    CollapsedPane::Paper
                } else {
                    CollapsedPane::Source
                })
            }))
        } else {
            self.fallback = None;
            stored.collapsed
        };
        let ratio = self
            .press
            .as_ref()
            .and_then(|press| press.preview)
            .unwrap_or(stored.ratio);
        let paper = match hidden {
            Some(CollapsedPane::Paper) => px(0.),
            Some(CollapsedPane::Source) => self.geometry.width - px(RESTORE_WIDTH),
            None => self.geometry.paper(ratio),
        };
        Columns { paper, hidden }
    }

    pub(super) fn reflow_page(&mut self, paper: Pixels, scroll: &ScrollHandle, factor: f32) {
        if paper <= px(32.) {
            return;
        }
        let previous = std::mem::replace(&mut self.paper_width, paper);
        let previous = if previous == px(0.) {
            scroll.bounds().size.width
        } else {
            previous
        };
        if previous > px(0.) && previous != paper {
            let (width, offset) = self.press.as_ref().map_or_else(
                || (previous, scroll.offset()),
                |press| (press.pane_width, press.page_offset),
            );
            scroll.set_offset(reflow_offset(width, paper, offset, factor));
        }
    }
}

#[cfg(test)]
mod wire_gap_tests {
    use super::*;

    #[test]
    fn wire_gap_is_hidden_with_a_collapsed_pane_or_triple_table() {
        assert_eq!(wire_gap_for(px(1200.), px(400.), true, None), px(0.));
        assert_eq!(
            wire_gap_for(px(1200.), px(0.), false, Some(CollapsedPane::Paper)),
            px(0.)
        );
        assert_eq!(
            wire_gap_for(px(1200.), px(400.), false, Some(CollapsedPane::Source)),
            px(0.)
        );
    }

    #[test]
    fn wire_gap_stays_bounded_and_preserves_both_pane_minimums() {
        let nominal = wire_gap_for(px(1200.), px(400.), false, None);
        assert!(f32::from(nominal) > 160. && f32::from(nominal) < 172.);
        assert_eq!(wire_gap_for(px(4000.), px(800.), false, None), px(260.));
        assert_eq!(wire_gap_for(px(700.), px(400.), false, None), px(0.));
        for width in [896., 1024., 1200., 1920., 2560.] {
            let paper = px(width as f32 * 0.4);
            let gap = wire_gap_for(px(width as f32), paper, false, None);
            assert!(gap <= px(260.));
            assert!(paper - px(1.) - gap * 0.5 >= px(PAPER_MIN));
            assert!(px(width as f32) - paper - gap * 0.5 >= px(SOURCE_MIN_COMPACT));
        }
    }
}

#[cfg(test)]
mod manual_gap_tests {
    use super::*;

    #[test]
    fn manual_gap_keeps_a_forty_floor_and_both_pane_minimums() {
        let (width, paper) = (px(1200.), px(480.));
        assert!(wire_gap_for(width, paper, false, None) > px(40.));
        assert_eq!(manual_gap_for(width, paper, px(12.), false, None), px(40.));
        let ceiling = gap_ceiling(width, paper);
        assert_eq!(
            manual_gap_for(width, paper, px(4000.), false, None),
            ceiling
        );
        assert!(paper - px(1.) - ceiling * 0.5 >= px(PAPER_MIN));
        assert!(width - paper - ceiling * 0.5 >= px(SOURCE_MIN_COMPACT));
        // Less than 40 DIP of room: the floor collapses to the ceiling.
        assert_eq!(
            manual_gap_for(width, px(296.), px(120.), false, None),
            px(30.)
        );
        assert_eq!(
            manual_gap_for(px(700.), px(400.), px(120.), false, None),
            px(0.)
        );
    }

    #[test]
    fn manual_gap_is_absent_without_two_visible_panes() {
        let (width, paper) = (px(1200.), px(480.));
        assert_eq!(manual_gap_for(width, paper, px(120.), true, None), px(0.));
        assert_eq!(
            manual_gap_for(width, paper, px(120.), false, Some(CollapsedPane::Paper)),
            px(0.)
        );
        assert_eq!(
            manual_gap_for(width, paper, px(120.), false, Some(CollapsedPane::Source)),
            px(0.)
        );
    }

    #[test]
    fn resize_reclamps_a_manual_preference_and_restores_it() {
        let preferred = px(220.);
        let (wide, wide_paper) = (px(1600.), px(640.));
        assert_eq!(
            manual_gap_for(wide, wide_paper, preferred, false, None),
            preferred
        );
        let (narrow, narrow_paper) = (px(900.), px(360.));
        let narrowed = manual_gap_for(narrow, narrow_paper, preferred, false, None);
        assert!(narrowed < preferred);
        assert_eq!(narrowed, gap_ceiling(narrow, narrow_paper));
        assert!(narrow_paper - px(1.) - narrowed * 0.5 >= px(PAPER_MIN));
        assert!(narrow - narrow_paper - narrowed * 0.5 >= px(SOURCE_MIN_COMPACT));
        // The preference survives the shrink, so widening restores it.
        assert_eq!(
            manual_gap_for(wide, wide_paper, preferred, false, None),
            preferred
        );
    }
}

#[cfg(test)]
mod panel_tests {
    use super::*;

    #[test]
    fn docking_boundaries_account_for_real_panel_widths_once() {
        for (threshold, dock, sidebar) in [
            (1184., false, None),
            (1408., false, Some(px(224.))),
            (1788., true, Some(px(224.))),
            (1434., false, Some(px(250.))),
        ] {
            for delta in [-1., 0., 1.] {
                let viewport = px(threshold + delta);
                let auto = Panels::resolve(viewport, dock, sidebar, None);
                let forced = Panels::resolve(viewport, dock, sidebar, Some(true));
                let closed = Panels::resolve(viewport, dock, sidebar, Some(false));
                let available = viewport - if dock { px(380.) } else { px(0.) };
                let reserved = px(288.);
                assert_eq!(auto.geometry, closed.geometry);
                assert_eq!(auto.inspector, Inspector::Hidden);
                assert_eq!(auto.geometry.left, sidebar.unwrap_or_default());
                assert_eq!(closed.inspector, Inspector::Hidden);
                assert_eq!(
                    forced.geometry.width + forced.geometry.left + reserved,
                    available
                );
                assert!(forced.geometry.width >= px(896.) || delta < 0.);
                if delta < 0. {
                    assert_eq!(forced.inspector, Inspector::Drawer);
                    assert_eq!(forced.geometry.width, auto.geometry.width - reserved);
                } else {
                    assert_eq!(forced.inspector, Inspector::Docked);
                    assert_eq!(forced.geometry.width, auto.geometry.width - reserved);
                }
            }
        }
    }

    #[test]
    fn default_inspector_is_hidden_until_explicitly_opened() {
        for viewport in [960., 1366., 1920., 2560.] {
            let auto = Panels::resolve(px(viewport), false, Some(px(224.)), None);
            let open = Panels::resolve(px(viewport), false, Some(px(224.)), Some(true));
            assert_eq!(auto.inspector, Inspector::Hidden);
            assert!(open.inspector != Inspector::Hidden);
            if open.inspector == Inspector::Docked {
                assert_eq!(
                    open.geometry.width,
                    auto.geometry.width - px(tokens::INSPECTOR_WIDTH)
                );
            } else {
                assert_eq!(open.inspector, Inspector::Drawer);
                assert_eq!(
                    open.geometry.width,
                    auto.geometry.width - px(tokens::INSPECTOR_WIDTH)
                );
            }
        }
    }

    #[test]
    fn compact_panels_reserve_space_without_overlap() {
        for (viewport, dock, left, width, inspector) in [
            (960., false, 0., 672., Inspector::Drawer),
            (1366., false, 224., 854., Inspector::Drawer),
            (1120., false, 224., 608., Inspector::Drawer),
            (1564., true, 224., 672., Inspector::Drawer),
            (960., true, 0., 580., Inspector::Hidden),
            (1920., false, 224., 1408., Inspector::Docked),
            (1920., true, 224., 1028., Inspector::Docked),
        ] {
            let panels = Panels::resolve(px(viewport), dock, Some(px(224.)), Some(true));
            assert_eq!(panels.geometry.left, px(left));
            assert_eq!(panels.geometry.width, px(width));
            assert_eq!(panels.inspector, inspector);
            assert_eq!(panels.compact, left == 0.);
            assert_eq!(panels.geometry.single(), width < 580.);
        }
    }
}
