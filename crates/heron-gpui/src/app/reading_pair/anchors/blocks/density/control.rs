use super::*;
use crate::app::reading_pair::navigator::button;

const CHOICES: [(StrokeMode, &str, &str, &str, f32); 4] = [
    (StrokeMode::Auto, "自动显示", "自动", "desk-lines-auto", 76.),
    (
        StrokeMode::Focus,
        "突出当前组",
        "突出",
        "desk-lines-focus",
        96.,
    ),
    (StrokeMode::All, "显示全部", "全部", "desk-lines-all", 76.),
    (
        StrokeMode::Hidden,
        "隐藏连线",
        "隐藏",
        "desk-lines-hidden",
        76.,
    ),
];

impl HeronApp {
    pub(in crate::app) fn choosing_stroke(&self) -> bool {
        self.center_view == CenterView::Document
            && self
                .reading_pair
                .as_ref()
                .is_some_and(|pair| pair.anchors.blocks.choosing_stroke)
    }

    pub(in crate::app) fn close_stroke_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(pair) = &mut self.reading_pair {
            pair.anchors.blocks.choosing_stroke = false;
            cx.notify();
        }
    }

    pub(in crate::app) fn stroke_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.reading_pair.as_ref()?;
        let title = match self.session.as_ref()?.stroke_mode() {
            StrokeMode::Auto => "自动显示 ▾",
            StrokeMode::Focus => "突出当前组 ▾",
            StrokeMode::All => "显示全部 ▾",
            StrokeMode::Hidden => "隐藏连线 ▾",
        };
        Some(
            div()
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .child(toolbar_button(
                    title,
                    "desk-lines",
                    |app, cx| {
                        if let Some(pair) = &mut app.reading_pair {
                            pair.anchors.blocks.choosing_stroke = true;
                            cx.notify();
                        }
                    },
                    cx,
                ))
                .into_any_element(),
        )
    }

    pub(in crate::app) fn stroke_menu(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if !self.choosing_stroke() {
            return None;
        }
        let selected = self.session.as_ref()?.stroke_mode();
        let compact = self.editor_scroll.bounds().size.width < px(374.);
        Some(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap_1()
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_mouse_down_out(cx.listener(|app, _, _, cx| app.close_stroke_menu(cx)))
                .children(
                    CHOICES
                        .into_iter()
                        .map(|(mode, label, short, selector, width)| {
                            let active = selected == mode;
                            button(
                                if compact { short } else { label },
                                selector,
                                move |app, _, cx| app.save_stroke(mode, cx),
                                cx,
                            )
                            .w(px(width))
                            .min_w(px(0.))
                            .border_1()
                            .bg(rgb(if active { ACCENT_SOFT } else { PANEL }))
                            .border_color(rgb(if active { ACCENT } else { BORDER }))
                            .text_color(rgb(if active { ACCENT } else { TEXT }))
                            .text_center()
                            .truncate()
                        }),
                ),
        )
    }
}
