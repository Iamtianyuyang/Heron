use super::*;
use crate::app::design::controls;

impl HeronApp {
    pub(in crate::app) fn paper_sticky_probe(&self, cx: &Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        gpui::canvas(
            move |page, window, cx| {
                let app = entity.read(cx);
                let visible = page.intersect(&window.content_mask().bounds);
                app.record_sticky_paper(page, visible, window);
            },
            |_, _, _, _| (),
        )
        .absolute()
        .size_full()
    }

    pub(in crate::app) fn reading_pdf_viewport(
        &self,
        pdf: &PdfViewerState,
        page: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let viewport = self.pdf_viewport(pdf, page, cx);
        if self.reading_pair.is_some() {
            return viewport.into_any_element();
        }
        div()
            .relative()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(self.sticky_capture(px(0.), relative(1.), cx))
            .child(viewport)
            .child(self.sticky_pins(px(0.), relative(1.), px(0.), cx))
            .children(self.render_paper_note_editor(px(0.), relative(1.), true, cx))
            .into_any_element()
    }

    pub(in crate::app) fn paper_sticky_actions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let generation = self.pdf_generation;
        let placing = self.stickies.armed.is_some();
        let tools = [("选字", "pdf-mode-text"), ("贴签", "desk-place-note")];
        let slider = div()
            .relative()
            .flex_none()
            .flex()
            .rounded(px(tokens::CONTROL_RADIUS))
            .bg(rgb(tokens::BG))
            .text_size(px(tokens::CAPTION))
            .child(controls::tool_slider(
                Some(usize::from(placing)),
                tools.len(),
            ))
            .children(tools.into_iter().enumerate().map(|(index, (label, id))| {
                let sticky = index == 1;
                let active = sticky == placing;
                let hint = match (sticky, placing) {
                    (false, _) => "拖选文字 · Ctrl+C 复制",
                    (true, true) => "取消放置便签",
                    (true, false) => "在论文上放置便签",
                };
                div()
                    .id(id)
                    .debug_selector(move || id.to_owned())
                    .role(gpui::Role::Button)
                    .aria_label(hint)
                    .aria_selected(active)
                    .tooltip(move |_, cx| {
                        cx.new(|_| sidebar::NavigationTip(hint.to_owned())).into()
                    })
                    .flex_none()
                    .w(px(controls::TOOL_WIDTH))
                    .h(px(controls::TOOL_HEIGHT))
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(if active {
                        tokens::ACCENT
                    } else {
                        tokens::MUTED
                    }))
                    .when(active, |item| item.font_weight(gpui::FontWeight::SEMIBOLD))
                    .when(sticky || placing, |item| {
                        item.cursor_pointer()
                            .when(!active, |item| {
                                item.hover(|style| {
                                    style
                                        .bg(rgb(tokens::ACCENT_SOFT))
                                        .text_color(rgb(tokens::ACCENT))
                                })
                            })
                            .on_click(cx.listener(move |app, _, window, cx| {
                                if app.pdf_generation == generation
                                    && app.standalone_pdf()
                                    && !app.sticky_pressed()
                                    && (sticky || app.stickies.armed.is_some())
                                {
                                    app.toggle_sticky(window, cx);
                                }
                            }))
                    })
                    .child(label)
            }));
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(tokens::GRID))
            .child(slider)
            .children(self.selected_paper_delete(cx))
            .child(self.pdf_annotate_controls(cx))
    }

    fn selected_paper_delete(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.editing_paper_note() || self.sticky_hit_needed() || self.sticky_pending() {
            return None;
        }
        let id = self.stickies.selected.clone()?;
        let anchor = self.session.as_ref()?.sticky(&id)?.anchor.clone();
        let version = Version::read(self)?;
        let StickyAnchor::Paper { page, .. } = &anchor else {
            return None;
        };
        if version.page?.checked_add(1)? != *page as usize || !self.sticky_matches(&anchor) {
            return None;
        }
        Some(
            button(
                "删签",
                "desk-sticky-delete",
                move |app, window, cx| {
                    if version.current(app)
                        && app.stickies.selected.as_ref() == Some(&id)
                        && app.sticky_matches(&anchor)
                    {
                        app.change_sticky(
                            version.clone(),
                            StickyChange::Delete { id: id.clone() },
                            window,
                            cx,
                        );
                    }
                },
                cx,
            )
            .aria_label("删除当前选中的纸面便签")
            .text_color(rgb(tokens::DANGER))
            .into_any_element(),
        )
    }
}
