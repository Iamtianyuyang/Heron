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

    fn details(mut self, details: impl IntoElement) -> Self {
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
            CenterView::Algorithms => self.render_algorithms(cx),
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
