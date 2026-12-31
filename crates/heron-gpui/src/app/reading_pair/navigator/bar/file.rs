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
        let is_paper = lead == Some("论文") || selector == "desk-paper-path";
        let aria = if is_paper {
            format!("论文 · {tip}")
        } else {
            tip.clone()
        };
        let button = div()
            .id(id)
            .debug_selector(move || id.into())
            .role(gpui::Role::Button)
            .aria_label(aria)
            .when(!self.search_open, |item| {
                item.tooltip(move |_, cx| cx.new(|_| sidebar::NavigationTip(tip.clone())).into())
            })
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
                // In tight slots the filename matters more than the document
                // glyph: keep a fixed left inset and drop the glyph so the
                // full name gets the room.
                if lead == "论文" && width < px(super::layout::FILE_MIN) {
                    return item.child(div().flex_none().w(px(tokens::GRID)));
                }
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
                                .into_any_element()
                        } else {
                            div().child(lead).into_any_element()
                        }),
                )
            })
            .child({
                let text = div()
                    .debug_selector(move || selector.into())
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .font_weight(gpui::FontWeight::SEMIBOLD);
                if is_paper {
                    text.text_ellipsis_middle()
                        .text_size(px(self.nav_font.max(tokens::BODY)))
                        .text_color(rgb(tokens::TEXT))
                        .child(title)
                } else {
                    text.text_ellipsis_start().child(title)
                }
            });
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
