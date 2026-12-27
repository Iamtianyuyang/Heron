use super::*;
use gpui::{Axis, MouseButton, Point, Size};
use gpui_component::resizable::{resize_handle, HandleEdge};
use heron_app::SidebarLayout;
use std::{cell::Cell, rc::Rc};

mod context_menu;
mod gesture;
pub(super) mod paper;
mod relations;
mod tabs;
#[cfg(test)]
mod tests;

pub(in crate::app) use context_menu::{copy_path_item, ContextMenu, ContextMenuItem};
use gesture::Press;

pub(super) const TREE_MIN: f32 = 96.;
pub(super) const REGIONS_MIN: f32 = 96.;
// Both the file tabs and region heading take space above the resizable lists.
const HEADERS_HEIGHT: f32 = crate::app::design::tokens::BAR + crate::app::design::tokens::ROW;
const REGIONS_DEFAULT: u16 = 256;

pub(super) struct NavigationTip(pub(super) String);

impl Render for NavigationTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(rgb(PANEL))
            .text_color(rgb(TEXT))
            .text_size(px(crate::app::design::tokens::CAPTION))
            .border_1()
            .border_color(rgb(BORDER))
            .rounded_md()
            .px_2()
            .py_1()
            .max_w(px(600.))
            .child(self.0.clone())
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Edge {
    Width,
    Regions,
}

pub(super) struct Sidebar {
    pub(super) reading_open: Option<bool>,
    relations: relations::State,
    pub(super) relation_focus: FocusHandle,
    pub(super) paper: paper::Index,
    pub(super) paper_focus: FocusHandle,
    width: FocusHandle,
    regions: FocusHandle,
    pub(super) selected_region_focus: Option<(String, FocusHandle)>,
    size: Rc<Cell<Size<Pixels>>>,
    press: Option<Press>,
}

impl Sidebar {
    pub(super) fn resizing(&self) -> bool {
        self.press.is_some()
    }

    pub(super) fn handle_focused(&self, window: &Window) -> bool {
        self.width.is_focused(window) || self.regions.is_focused(window)
    }

    pub(super) fn new(reading_open: Option<bool>, cx: &Context<HeronApp>) -> Self {
        Self {
            reading_open,
            relations: relations::State::default(),
            relation_focus: cx.focus_handle().tab_stop(true),
            paper: paper::Index::default(),
            paper_focus: cx.focus_handle(),
            width: cx.focus_handle().tab_stop(true),
            regions: cx.focus_handle().tab_stop(true),
            selected_region_focus: None,
            size: Rc::default(),
            press: None,
        }
    }

    fn focus(&self, edge: Edge) -> &FocusHandle {
        match edge {
            Edge::Width => &self.width,
            Edge::Regions => &self.regions,
        }
    }
}

impl Edge {
    fn change(self, layout: SidebarLayout, value: Option<u16>) -> SidebarLayout {
        match self {
            Self::Width => SidebarLayout {
                width: value,
                ..layout
            },
            Self::Regions => SidebarLayout {
                regions_height: value,
                ..layout
            },
        }
    }

    fn limits(self, app: &HeronApp, view: Size<Pixels>) -> (Pixels, Pixels) {
        match self {
            Self::Width => {
                let limit = app.sidebar_width_limit(view.width);
                let room = app
                    .reading_pair
                    .as_ref()
                    .filter(|_| app.center_view == CenterView::Document)
                    .and_then(reading_pair::ReadingPair::sidebar_room);
                (px(204.), room.unwrap_or(limit).min(limit).max(px(204.)))
            }
            Self::Regions => {
                let room = app.sidebar.size.get().height - px(TREE_MIN + HEADERS_HEIGHT);
                let limit = (view.height * 0.78).round().min(px(620.)).min(room);
                (px(REGIONS_MIN), limit.max(px(REGIONS_MIN)))
            }
        }
    }

    fn current(self, app: &HeronApp, view: Size<Pixels>) -> Pixels {
        let (min, max) = self.limits(app, view);
        match self {
            Self::Width => app
                .sidebar_layout()
                .width
                .map(|width| px(f32::from(width)))
                .unwrap_or_else(|| app.sidebar.size.get().width),
            Self::Regions => app.sidebar_regions_height(),
        }
        .clamp(min, max)
    }
}

impl HeronApp {
    fn sidebar_width_limit(&self, viewport: Pixels) -> Pixels {
        let mut limit = (viewport * 0.42).round();
        if self.center_view == CenterView::Document && self.reading_pair.is_none() {
            let mut available = viewport - px(204.);
            if self.mcp_ui.open {
                available -= px(mcp::MCP_DOCK_WIDTH);
            }
            if self.show_document_inspector(viewport) {
                available -= self.document_inspector_width();
            }
            limit = limit.min(available);
        }
        limit.clamp(px(204.), px(540.))
    }

    fn sidebar_layout(&self) -> SidebarLayout {
        let stored = self
            .session
            .as_ref()
            .map(ProjectSession::sidebar_layout)
            .unwrap_or_default();
        match &self.sidebar.press {
            Some(press) if press.preview.is_some() => press.edge.change(stored, press.preview),
            _ => stored,
        }
    }

    pub(super) fn sidebar_width(&self, window: &Window) -> Option<Pixels> {
        self.sidebar_layout().width.map(|width| {
            px(f32::from(width)).min(self.sidebar_width_limit(window.viewport_size().width))
        })
    }

    pub(super) fn sidebar_regions_height(&self) -> Pixels {
        px(f32::from(
            self.sidebar_layout()
                .regions_height
                .unwrap_or(REGIONS_DEFAULT),
        ))
    }

    pub(super) fn sidebar_handle(&self, edge: Edge, cx: &mut Context<Self>) -> AnyElement {
        let (id, axis, label) = match edge {
            Edge::Width => ("sidebar-width", Axis::Horizontal, "调整导航栏宽度"),
            Edge::Regions => ("sidebar-height", Axis::Vertical, "调整区域列表高度"),
        };
        let focus = self.sidebar.focus(edge);
        resize_handle::<(), Self>(id, axis)
            .inside(HandleEdge::Trailing)
            .debug_selector(move || id.into())
            .role(gpui::Role::Splitter)
            .aria_label(label)
            .track_focus(focus)
            .focus(|style| style.bg(rgb(ACCENT_SOFT)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, event, window, cx| {
                    app.start_sidebar_drag(edge, event, window, cx);
                }),
            )
            .on_key_down(cx.listener(move |app, event, window, cx| {
                app.adjust_sidebar(edge, event, window, cx);
            }))
            .into_any_element()
    }
}
