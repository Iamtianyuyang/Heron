use super::*;

impl HeronApp {
    pub(in crate::app) fn toggle_pair_sidebar(&mut self, cx: &mut Context<Self>) {
        let opening_drawer = self
            .reading_pair
            .as_ref()
            .is_some_and(|pair| pair.split.compact && !pair.split.drawer);
        if self.guard_panel_toggle(cx) || (opening_drawer && self.guard_paper_note("展开目录", cx))
        {
            return;
        }
        if let Some(pair) = &mut self.reading_pair {
            if pair.split.compact {
                pair.split.drawer = !pair.split.drawer;
            } else {
                pair.sidebar_open = !pair.sidebar_open;
                self.sidebar.reading_open = Some(pair.sidebar_open);
                if let Err(error) =
                    heron_app::settings::save_reading_sidebar(&self.data_dir, pair.sidebar_open)
                {
                    self.status = Status {
                        tone: Tone::Warn,
                        message: format!("本次已调整侧栏，未能记住布局：{error}"),
                    };
                }
            }
            if !pair.sidebar_visible() {
                self.code_outline.clear_input_focus();
            }
            cx.notify();
        }
    }

    pub(in crate::app) fn render_source_pane(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .border_l_1()
            .border_color(rgba(design::tokens::BORDER_RGBA))
            .bg(rgb(design::tokens::PANEL))
            .children(self.tex_choices(cx))
            .child(self.render_editor(cx))
            .into_any_element()
    }
}
