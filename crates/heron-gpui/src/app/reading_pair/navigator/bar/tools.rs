use super::*;

impl HeronApp {
    /// 中簇：框选 / 连线 / 选字 是一个互斥单选的分段控件，整体一个胶囊。
    pub(super) fn pair_tools(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.document.as_ref()?.pdf.as_ref()?;
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .debug_selector(|| "desk-paper-tools".into())
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .debug_selector(|| "desk-mode-segment".into())
                        .child(self.pdf_mode_controls(cx)),
                )
                .into_any_element(),
        )
    }
}
