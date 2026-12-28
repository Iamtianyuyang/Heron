use super::*;
use crate::app::design::tokens;
use crate::app::pdf::zoom::reflow_offset;

const SPLIT_MIN: f32 = 896.;
const PAPER_PREFERRED: f32 = 400.;
const SOURCE_MIN: f32 = 480.;
pub(super) const RESTORE_WIDTH: f32 = 32.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Geometry {
    pub left: Pixels,
    pub width: Pixels,
}

#[derive(Clone, Copy)]
pub(super) struct Columns {
    pub paper: Pixels,
    pub hidden: Option<CollapsedPane>,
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
        let room = (available - px(SPLIT_MIN)).max(px(0.));
        let preferred = sidebar.unwrap_or(px(tokens::SIDEBAR_WIDTH));
        let compact = room < preferred.min(px(tokens::SIDEBAR_WIDTH));
        let left = if compact {
            px(0.)
        } else {
            sidebar.unwrap_or_default().min(room)
        };
        let fits = room - left >= px(tokens::INSPECTOR_WIDTH);
        let (inspector, right) = match (inspector, fits) {
            (None, _) | (Some(false), _) => (Inspector::Hidden, px(0.)),
            (Some(true), false) => (Inspector::Drawer, px(0.)),
            (Some(true), true) => (Inspector::Docked, px(tokens::INSPECTOR_WIDTH)),
        };
        Self {
            geometry: Geometry {
                left,
                width: available - left - right,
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
        let inspector = if dragging {
            Some(previous == Inspector::Docked)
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
        } else if dragging && previous == Inspector::Drawer {
            Inspector::Drawer
        } else if dragging && panels.inspector == Inspector::Drawer {
            Inspector::Hidden
        } else {
            panels.inspector
        };
        panels.geometry
    }

    pub(super) fn single(self) -> bool {
        self.width > px(0.) && self.width < px(SPLIT_MIN)
    }

    pub(super) fn paper(self, ratio: f32) -> Pixels {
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
        self.navigation_width() + self.split.paper_width + px(1.)
    }

    pub(in crate::app) fn sidebar_room(&self) -> Option<Pixels> {
        let geometry = self.split.geometry;
        (!self.split.compact).then_some(geometry.left + geometry.width - px(SPLIT_MIN))
    }
}

impl Split {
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
                let reserved = if delta < 0. { px(0.) } else { px(288.) };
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
                    assert_eq!(forced.geometry.width, auto.geometry.width);
                } else {
                    assert_eq!(forced.inspector, Inspector::Docked);
                    assert_eq!(forced.geometry.width, auto.geometry.width - px(288.));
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
                assert_eq!(open.geometry.width, auto.geometry.width);
            }
        }
    }

    #[test]
    fn drawers_never_shrink_the_reading_area() {
        for (viewport, dock, left, width, inspector) in [
            (960., false, 0., 960., Inspector::Drawer),
            (1366., false, 224., 1142., Inspector::Drawer),
            (1920., false, 224., 1408., Inspector::Docked),
            (1920., true, 224., 1028., Inspector::Docked),
            (960., true, 0., 580., Inspector::Drawer),
        ] {
            let panels = Panels::resolve(px(viewport), dock, Some(px(224.)), Some(true));
            assert_eq!(panels.geometry.left, px(left));
            assert_eq!(panels.geometry.width, px(width));
            assert_eq!(panels.inspector, inspector);
            assert_eq!(panels.compact, left == 0.);
            assert_eq!(panels.geometry.single(), width < 896.);
        }
    }
}
