use super::*;

pub(super) fn filename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

impl HeronApp {
    /// 左簇：`论文 <文件名>`。点开仍是现成的快速打开，不改点击语义。
    pub(super) fn pair_file(
        &self,
        pair: &ReadingPair,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let source = &pair.path;
        let paper = self
            .document
            .as_ref()
            .map(|document| document.path.as_str())
            .unwrap_or_default();
        let title = if paper.is_empty() {
            filename(source).to_owned()
        } else {
            filename(paper).to_owned()
        };
        let tip = format!("{paper} · {source} · 快速打开");
        // The live editor belongs to the source pane. Only a parked paper
        // edit may mark the paper filename as unsaved.
        let dirty = pair
            .paper_editor
            .as_ref()
            .is_some_and(EditorDocument::dirty);
        self.file_button(
            title,
            Some("论文"),
            tip,
            width,
            dirty,
            "desk-source-path",
            cx,
        )
    }

    #[allow(clippy::too_many_arguments)] // debt: 参数聚合后再去掉
    pub(in crate::app::reading_pair::navigator) fn file_button(
        &self,
        title: String,
        lead: Option<&'static str>,
        tip: String,
        width: Pixels,
        dirty: bool,
        selector: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = "btn-quick-open";
        let button = div()
            .id(id)
            .debug_selector(move || id.into())
            .role(gpui::Role::Button)
            .aria_label(tip.clone())
            .tooltip(move |_, cx| cx.new(|_| sidebar::NavigationTip(tip.clone())).into())
            .when(lead.is_some(), |item| item.flex_none())
            .min_w(px(12. * tokens::GRID))
            .w(width)
            .h(px(tokens::ROW))
            .px(px(tokens::GRID))
            .flex()
            .items_center()
            .rounded_md()
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .cursor_pointer()
            .hover(|style| style.bg(rgb(SIDEBAR)))
            .when(dirty, |item| {
                item.child(div().flex_none().text_color(rgb(WARN)).child("● "))
            })
            .when_some(lead, |item, lead| {
                item.child(
                    div()
                        .flex_none()
                        .pr(px(tokens::GRID))
                        .text_color(rgb(tokens::MUTED))
                        .child(if lead == "论文" {
                            div()
                                .flex()
                                .items_center()
                                .gap(px(tokens::GRID))
                                .child(
                                    crate::app::design::icons::Icon::Document
                                        .draw(16., tokens::MUTED),
                                )
                                .when(width >= px(200.), |el| el.child(lead).pr(px(tokens::GRID)))
                                .into_any_element()
                        } else {
                            div().child(lead).into_any_element()
                        }),
                )
            })
            .child(
                div()
                    .debug_selector(move || selector.into())
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_ellipsis_start()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(title),
            );
        controls::press_button(
            button,
            cx.listener(|app, _: &gpui::ClickEvent, window, cx| {
                app.search_from_bar(SearchMode::QuickOpen, window, cx)
            }),
        )
    }

    pub(in crate::app) fn search_from_bar(
        &mut self,
        mode: SearchMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.guard_navigation_composition(window, cx)
            && !self.guard_file_composition(cx)
            && self.open_search(mode)
        {
            if mode == SearchMode::Symbols {
                self.refresh_search(cx);
            }
            self.focus_search(window, cx);
        }
        cx.notify();
    }
}
