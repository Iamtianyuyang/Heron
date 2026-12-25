use super::*;

use crate::app::design::{controls, tokens};

mod associations;
mod bar;
mod inspector;
mod menu;
mod route;
mod standalone;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Navigator {
    current: Option<route::Current>,
    inspector: inspector::Cache,
}

#[derive(Default)]
pub(in crate::app) struct Desk {
    pub(super) paper_exits: HashMap<String, anchors::Side>,
    associations: associations::State,
    menu: Option<menu::Menu>,
    pub(in crate::app) sidebar_menu: Option<sidebar::ContextMenu>,
    sidebar_hidden: bool,
    context_override: Option<bool>,
    pdf_sidebar_hidden: bool,
    pdf_inspector_open: bool,
}

pub(super) fn button(
    label: impl Into<SharedString>,
    selector: &'static str,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> controls::TextButton {
    controls::text_button(
        button_frame(selector).hover(|style| style.bg(rgb(tokens::BG))),
        label,
        cx.listener(move |app, _, window, cx| action(app, window, cx)),
    )
}

pub(super) fn button_base(
    label: &'static str,
    selector: &'static str,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> controls::TextButton {
    controls::press_button(
        button_frame(selector).child(label),
        cx.listener(move |app, _: &gpui::ClickEvent, window, cx| action(app, window, cx)),
    )
}

fn button_frame(selector: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(selector)
        .debug_selector(move || selector.to_owned())
        .role(gpui::Role::Button)
        .flex_none()
        .w(px(12. * tokens::GRID))
        .h(px(7. * tokens::GRID))
        .rounded(px(tokens::CONTROL_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_size(px(tokens::CAPTION))
        .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
            window.prevent_default()
        })
}

impl HeronApp {
    pub(in crate::app) fn render_desk_bar(
        &self,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(document) = self.document.as_ref().filter(|_| self.standalone_pdf()) {
            return self.pdf_bar(document, width, cx);
        }
        let cluster = || {
            div()
                .flex_none()
                .w(px(264.))
                .flex()
                .items_center()
                .gap(px(4.))
        };
        let project = self
            .research_project_title()
            .strip_prefix("Heron · ")
            .or_else(|| self.session.as_ref()?.root().file_name()?.to_str());
        let middle = if self.has_parked_source_drafts() {
            Some(
                div()
                    .flex()
                    .items_center()
                    .child(div().w(px(56.)))
                    .children(self.render_draft_switch(cx))
                    .child(
                        div()
                            .w(px(56.))
                            .pl(px(8.))
                            .children(self.render_context_toggle(cx)),
                    )
                    .into_any_element(),
            )
        } else {
            self.render_context_toggle(cx)
        };
        div()
            .debug_selector(|| "desk-top-bar".into())
            .flex()
            .items_center()
            .flex_none()
            .w_full()
            .h(px(tokens::TOPBAR_HEIGHT))
            .px(px(2. * bar::INSET))
            .bg(rgb(PANEL))
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(
                cluster()
                    .child(
                        div()
                            .flex_none()
                            .w(px(50.))
                            .text_size(px(15.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("Heron"),
                    )
                    .child(
                        button("目录", "desk-toggle-sidebar", Self::toggle_desk_sidebar, cx)
                            .when(self.desk_sidebar_visible(), |item| {
                                item.bg(rgb(SIDEBAR)).text_color(rgb(ACCENT))
                            }),
                    )
                    .child(button(
                        "项目",
                        "btn-open-project",
                        |app, _, cx| app.open_project_action(cx),
                        cx,
                    ))
                    .when_some(
                        project.filter(|name| !name.eq_ignore_ascii_case("heron")),
                        |row, name| {
                            row.child(
                                div()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(rgb(MUTED))
                                    .child(name.to_owned()),
                            )
                        },
                    ),
            )
            .when(self.custom_title_bar(), |row| {
                row.child(crate::app::chrome::drag_region("window-drag"))
            })
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .text_size(px(12.))
                    .children(middle),
            )
            .child(
                cluster()
                    .child(button(
                        "打开",
                        "btn-quick-open",
                        |app, window, cx| app.search_from_bar(SearchMode::QuickOpen, window, cx),
                        cx,
                    ))
                    .child(button("搜索", "btn-search", Self::pair_search, cx))
                    .child(button("撤销", "btn-undo", Self::undo_toolbar, cx))
                    .child(button("重做", "btn-redo", Self::redo_toolbar, cx))
                    .child(
                        button("更多 ▾", "desk-more", Self::open_pair_menu, cx)
                            .w(px(56.))
                            .bg(rgb(SIDEBAR))
                            .when(self.pair_menu_open(), |item| item.text_color(rgb(ACCENT))),
                    ),
            )
            .when(self.custom_title_bar(), |row| {
                row.child(crate::app::chrome::window_controls())
            })
            .into_any_element()
    }
}
