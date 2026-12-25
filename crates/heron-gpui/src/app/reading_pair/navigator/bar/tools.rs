use super::*;
use crate::app::design::tokens;

impl HeronApp {
    pub(super) fn pair_tools(&self, slots: Slots, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.document.as_ref()?.pdf.as_ref()?;
        let group = tokens::surface()
            .flex_none()
            .debug_selector(|| "desk-mode-tools".into())
            .flex()
            .items_center()
            .p(px(tokens::GRID * 0.5))
            .rounded(px(tokens::CONTROL_RADIUS))
            .bg(rgb(tokens::PANEL))
            .child(self.pdf_mode_controls(cx));
        let mut tools = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(tokens::GRID))
            .debug_selector(|| "desk-paper-tools".into())
            .child(group);
        if slots.annotate {
            tools = tools
                .child(
                    div()
                        .flex_none()
                        .w(px(1.))
                        .h(px(4. * tokens::GRID))
                        .debug_selector(|| "desk-tools-divider".into())
                        .bg(rgba(tokens::BORDER_RGBA)),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .px(px(tokens::GRID))
                        .child(self.pdf_annotate_controls(cx)),
                );
        }
        Some(tools.into_any_element())
    }
}
