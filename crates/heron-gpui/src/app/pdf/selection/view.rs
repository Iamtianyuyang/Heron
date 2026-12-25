use super::*;

fn painted(page: Bounds<Pixels>, rect: NormalizedRect) -> Bounds<Pixels> {
    Bounds::new(
        page.origin + point(page.size.width * rect.x, page.size.height * rect.y),
        size(page.size.width * rect.width, page.size.height * rect.height),
    )
}

impl HeronApp {
    pub(in crate::app) fn selectable_pdf_page(
        &self,
        page: gpui::Div,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let entity = cx.entity();
        let layout = entity.clone();
        page.track_focus(&self.pdf_text.focus)
            // 无模式：论文页只承载框选手势，文字靠 Alt 拖动；没有代码区的
            // 单栏通读仍按文本阅读，光标保持 I 形。
            .when(self.reading_pair.is_none(), |page| {
                page.cursor(gpui::CursorStyle::IBeam)
            })
            .on_key_down(cx.listener(Self::on_pdf_text_key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::begin_pdf_text))
            .on_mouse_move(cx.listener(Self::move_pdf_text))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::finish_pdf_text))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::finish_pdf_text))
            .child(
                gpui::canvas(
                    move |bounds, _window, cx| {
                        let app = layout.read(cx);
                        app.pdf_text.bounds.set(Some(bounds));
                    },
                    move |bounds, _, window, cx| {
                        let reader = &entity.read(cx).pdf_text;
                        if let Some((_, selected)) = &reader.selected {
                            for rect in &selected.rects {
                                window.paint_quad(fill(
                                    painted(bounds, *rect),
                                    rgba((ACCENT << 8) | 0x48),
                                ));
                            }
                        }
                    },
                )
                .absolute()
                .left(px(0.))
                .top(px(0.))
                .size_full(),
            )
    }
}
