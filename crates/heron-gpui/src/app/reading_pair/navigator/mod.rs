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
        let path = self
            .document
            .as_ref()
            .map(|doc| doc.path.as_str())
            .unwrap_or_default();
        let title = path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned();
        let tip = format!("{path} · 快速打开");
        self.desk_row(self.desk_sidebar_visible(), cx)
            .child(self.file_button(
                title,
                None,
                tip,
                px(tokens::SIDEBAR_WIDTH),
                self.editor.as_ref().is_some_and(EditorDocument::dirty),
                "desk-source-path",
                cx,
            ))
            .children(self.render_draft_switch(cx))
            .child(if self.custom_title_bar() {
                crate::app::chrome::drag_region("window-drag")
            } else {
                div().flex_1().min_w(px(0.)).into_any_element()
            })
            .children(self.render_context_toggle(cx))
            .child(self.history_actions(cx))
            .child(self.desk_more(cx))
            .child(self.project_actions(cx))
            .when(self.custom_title_bar(), |row| {
                row.child(crate::app::chrome::window_controls())
            })
            .into_any_element()
    }
}
