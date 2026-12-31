//! One layout for the area between window navigation and status. Pages supply
//! content, never window controls. Missing slots allocate no space or divider.
use super::*;

pub(in crate::app) fn toolbar() -> gpui::Div {
    div()
        .flex_none()
        .min_h(px(tokens::BAR))
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::SECTION_GAP))
        .px(px(tokens::PAGE_PAD))
        .bg(rgb(tokens::PANEL))
        .border_b_1()
        .border_color(rgba(tokens::BORDER_RGBA))
}

pub(in crate::app) fn rail() -> gpui::Div {
    div()
        .flex_none()
        .w(px(tokens::SIDEBAR_WIDTH))
        .max_w(relative(0.31))
        .min_w(px(0.))
        .h_full()
        .flex()
        .flex_col()
        .bg(rgb(tokens::SIDEBAR))
        .border_r_1()
        .border_color(rgba(tokens::BORDER_RGBA))
}

/// The section label stays outside the scroller. The count or secondary
/// action belongs to the same column and never replaces its name.
pub(in crate::app) fn rail_heading(title: &'static str) -> gpui::Div {
    div()
        .flex_none()
        .h(px(tokens::BAR))
        .w_full()
        .px(px(tokens::SECTION_GAP))
        .flex()
        .items_center()
        .gap(px(2. * tokens::GRID))
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(tokens::MUTED))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .truncate()
                .text_size(px(tokens::BODY))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(tokens::TEXT))
                .child(title),
        )
}

/// Keep a single tab stop and put the keyboard ring on the focused row.
pub(in crate::app) fn rail_stop(
    row: gpui::Stateful<gpui::Div>,
    focus: &FocusHandle,
) -> gpui::Stateful<gpui::Div> {
    row.track_focus(focus)
        .tab_stop(true)
        .focus_visible(|style| {
            style.shadow(vec![gpui::BoxShadow::new(
                px(0.),
                px(0.),
                rgb(tokens::ACCENT).into(),
            )
            .spread_radius(px(2.))
            .inset()])
        })
}

#[derive(Default)]
pub(in crate::app) struct RailCursor {
    pub(in crate::app) scroll: gpui::ScrollHandle,
    current: Option<usize>,
}

impl RailCursor {
    pub(in crate::app) fn reset(&mut self) {
        self.current = None;
    }

    pub(in crate::app) fn position(&self, selected: Option<usize>, count: usize) -> usize {
        self.current
            .filter(|&i| i < count)
            .or(selected)
            .unwrap_or(0)
    }

    /// Moving focus never opens a file or starts a restore. Enter and Space
    /// go through the focused row's existing guarded click handler.
    pub(in crate::app) fn navigate(
        &mut self,
        event: &gpui::KeyDownEvent,
        index: usize,
        count: usize,
        preceding: usize,
        cx: &mut Context<HeronApp>,
    ) {
        if count == 0 || event.keystroke.modifiers.modified() {
            return;
        }
        let next = match event.keystroke.key.as_str() {
            "up" => index.saturating_sub(1),
            "down" => (index + 1).min(count - 1),
            "home" => 0,
            "end" => count - 1,
            _ => return,
        };
        self.current = Some(next);
        self.scroll.scroll_to_item(next + preceding);
        cx.stop_propagation();
        cx.notify();
    }
}

pub(in crate::app) fn rail_item(selected: bool) -> gpui::Div {
    div()
        .flex_none()
        .mx(px(1.5 * tokens::GRID))
        .h(px(tokens::ROW))
        .px(px(2. * tokens::GRID))
        .flex()
        .items_center()
        .gap(px(2. * tokens::GRID))
        .rounded(px(tokens::CONTROL_RADIUS))
        .text_size(px(tokens::BODY))
        .text_color(rgb(if selected {
            tokens::ACCENT
        } else {
            tokens::TEXT
        }))
        .when(selected, |row| {
            row.bg(rgb(tokens::ACCENT_SOFT))
                .font_weight(gpui::FontWeight::SEMIBOLD)
        })
}

/// Shared first-use surface. Each page provides its own live action and errors.
pub(in crate::app) fn start_view(
    selector: &'static str,
    mark: impl IntoElement,
    title: &'static str,
    detail: &'static str,
) -> gpui::Div {
    div()
        .debug_selector(move || selector.into())
        .flex_1()
        .min_w(px(0.))
        .min_h(px(0.))
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .p(px(tokens::PAGE_PAD))
        .gap(px(tokens::SECTION_GAP))
        .bg(rgb(tokens::PANEL))
        .child(
            div()
                .flex_none()
                .w_full()
                .min_w(px(0.))
                .max_w(px(420.))
                .flex()
                .flex_col()
                .gap(px(2. * tokens::GRID))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(3. * tokens::GRID))
                        .child(div().flex_none().child(mark))
                        .child(
                            div()
                                .min_w(px(0.))
                                .text_size(px(tokens::TITLE))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(tokens::TEXT))
                                .child(title),
                        ),
                )
                .child(
                    div()
                        .text_size(px(tokens::BODY))
                        .text_color(rgb(tokens::MUTED))
                        .line_height(px(22.))
                        .whitespace_normal()
                        .child(detail),
                ),
        )
}

pub(in crate::app) struct Workspace {
    id: Option<&'static str>,
    selector: Option<&'static str>,
    tools: Option<AnyElement>,
    rail: Option<AnyElement>,
    body: AnyElement,
    details: Option<AnyElement>,
}

impl Workspace {
    pub(in crate::app) fn new(body: impl IntoElement) -> Self {
        Self {
            id: None,
            selector: None,
            tools: None,
            rail: None,
            body: body.into_any_element(),
            details: None,
        }
    }

    pub(in crate::app) fn id(mut self, id: &'static str) -> Self {
        self.id = Some(id);
        self
    }

    pub(in crate::app) fn selector(mut self, name: &'static str) -> Self {
        self.selector = Some(name);
        self
    }

    pub(in crate::app) fn tools(mut self, tools: impl IntoElement) -> Self {
        self.tools = Some(tools.into_any_element());
        self
    }

    pub(in crate::app) fn rail(mut self, rail: impl IntoElement) -> Self {
        self.rail = Some(rail.into_any_element());
        self
    }

    pub(in crate::app) fn details(mut self, details: impl IntoElement) -> Self {
        self.details = Some(details.into_any_element());
        self
    }

    fn render(self, dock: Option<AnyElement>) -> AnyElement {
        let row = div()
            .debug_selector(|| "workspace-content".into())
            .relative()
            .flex()
            .flex_row()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_hidden()
            .children(self.rail)
            .child(
                div()
                    .debug_selector(|| "workspace-body".into())
                    .flex()
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .overflow_hidden()
                    .child(self.body),
            )
            .children(self.details)
            .children(dock);
        let page = div()
            .when_some(self.selector, |page, name| {
                page.debug_selector(move || name.into())
            })
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .w_full()
            .bg(rgb(tokens::PANEL))
            .overflow_hidden()
            .children(self.tools)
            .child(row);
        match self.id {
            Some(id) => page.id(id).into_any_element(),
            None => page.into_any_element(),
        }
    }
}

impl HeronApp {
    pub(in crate::app) fn render_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let project = self.session.is_some();
        let page = match self.center_view {
            CenterView::Settings => self.render_settings(cx),
            _ if !project => Workspace::new(self.render_welcome(cx)),
            CenterView::Algorithms => self.render_algorithms(
                window.viewport_size().width >= px(1280.) && !self.mcp_ui.open,
                cx,
            ),
            CenterView::Snapshots => self.render_snapshots(cx),
            CenterView::Writing => self.render_writing(cx),
            CenterView::Document => self.document_workspace(window, cx),
        };
        page.render((project && self.mcp_ui.open).then(|| self.render_mcp_dock(cx)))
    }

    fn document_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Workspace {
        self.prepare_paper_anchors();
        self.prepare_pair_route(cx);
        let width = window.viewport_size().width;
        if self.reading_pair.is_some() {
            // The split surface owns its resizable rail, wire overlay and drawer
            // so they continue to share the same coordinate system.
            let split = self.render_split_workspace(window, cx);
            let mut page = Workspace::new(split);
            if let Some(pair) = &self.reading_pair {
                page = page.tools(self.render_pair_bar(pair, width, cx));
            }
            return page;
        }
        let mut page = Workspace::new(self.render_center(window, cx));
        if self.uses_desk_bar() {
            page = page.tools(self.render_desk_bar(width, cx));
        } else if let Some(tools) = self.render_document_bar(cx) {
            page = page.tools(tools);
        }
        let show_rail = if self.standalone_pdf() {
            self.pdf_sidebar_visible(width)
        } else {
            self.desk_sidebar_visible()
        };
        if show_rail {
            let left = self
                .sidebar_width(window)
                .unwrap_or(px(tokens::SIDEBAR_WIDTH));
            page = page.rail(self.render_sidebar(left, cx));
        }
        if self.show_document_inspector(width) {
            page = page.details(self.render_inspector(cx));
        }
        page
    }
}
