use super::*;
use crate::app::design::{controls, icons::Icon, tokens};
use gpui::FontWeight;

mod details;
use gpui_component::scroll::Scrollbar;

fn heading(text: &'static str, count: usize) -> gpui::Div {
    div()
        .flex_none()
        .h(px(tokens::BAR))
        .flex()
        .items_center()
        .gap(px(tokens::GRID * 2.))
        .px(px(tokens::SECTION_GAP))
        .text_color(rgb(TEXT))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(tokens::BODY))
                .child(text),
        )
        .child(
            div()
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(MUTED))
                .child(count.to_string()),
        )
}

fn entry(
    id: String,
    selector: String,
    tip: String,
    selected: bool,
    focused: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(gpui::SharedString::from(id))
        .debug_selector(move || selector.clone())
        .role(gpui::Role::TreeItem)
        .aria_selected(selected)
        .aria_label(tip.clone())
        .tooltip(move |_, cx| cx.new(|_| NavigationTip(tip.clone())).into())
        .flex()
        .items_center()
        .w_full()
        .min_w(px(0.))
        .gap(px(8.))
        .text_size(px(tokens::BODY))
        .text_color(rgb(TEXT))
        .rounded(px(5.))
        .border_2()
        .border_color(if focused { rgb(ACCENT) } else { rgba(0) })
        .when(selected, |item| {
            item.bg(rgb(tokens::NAV_SELECTED)).text_color(rgb(ACCENT))
        })
        .when(!selected, |item| {
            item.hover(|s| s.bg(rgba(tokens::HOVER_RGBA)))
        })
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

impl HeronApp {
    fn relation_search(&self, cx: &mut Context<Self>) -> AnyElement {
        controls::press_button(
            div()
                .id("relation-search")
                .debug_selector(|| "relation-search".into())
                .role(gpui::Role::Button)
                .aria_label("搜索项目中的论文关联")
                .flex()
                .items_center()
                .w_full()
                .gap(px(8.))
                .px(px(8.))
                .h(px(tokens::ROW))
                .rounded(px(tokens::CONTROL_RADIUS))
                .bg(rgb(PANEL))
                .border_1()
                .border_color(rgba(tokens::BORDER_RGBA))
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(MUTED))
                .hover(|s| s.border_color(rgb(ACCENT)))
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .child(Icon::Search.draw(16., MUTED))
                .child("查找段落、函数或行号"),
            cx.listener(|app, _, window, cx| {
                app.search_from_bar(SearchMode::Associations, window, cx)
            }),
        )
        .into_any_element()
    }

    pub(in crate::app) fn render_relations(&self, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.sidebar.relations;
        let processor = cx.processor(|app, range: Range<usize>, window, cx| {
            range
                .filter_map(|i| app.passage_row(i, window, cx))
                .collect()
        });
        div()
            .id("relations")
            .debug_selector(|| "sidebar-regions".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .font_features(self.numerals.features())
            .overflow_hidden()
            .child(
                div()
                    .flex_none()
                    .px(px(tokens::SECTION_GAP))
                    .pt(px(tokens::SECTION_GAP))
                    .pb(px(4.))
                    .child(self.relation_search(cx)),
            )
            .children(self.tex_index(cx))
            .child(
                heading("论文段落", state.passages.len())
                    .child(div().ml_auto().child(self.canvas_sidebar_button(cx))),
            )
            .child(
                div()
                    .id("relation-index")
                    .track_focus(&self.sidebar.relation_focus)
                    .role(gpui::Role::Tree)
                    .aria_label("论文段落与对应代码")
                    .aria_description("上下方向键浏览，回车定位，向右进入当前段的代码，向左返回段落")
                    .when(state.current().is_some(), |el| el.bg(rgb(PANEL)))
                    .on_key_down(cx.listener(Self::relation_key))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .when(state.rows.is_empty(), |el| {
                        el.child(design::controls::empty_state(
                            "region-empty",
                            "还没有标记段落",
                            Some("在论文中框选段落，点「保留为块」。选中源码后点「建代码块」，再拖动圆点把两处连起来。"),
                        ))
                    })
                    .when(!state.rows.is_empty(), |el| {
                        el.child(
                            div()
                                .id("relation-passages")
                                .relative()
                                .min_h(px(0.))
                                .max_h(px(tokens::ROW * state.rows.len() as f32 + 8.))
                                .pb(px(8.))
                                .bg(rgb(SIDEBAR))
                                .w_full()
                                .flex_1()
                                .overflow_hidden()
                                .child(
                                    uniform_list("relation-list", state.rows.len(), processor)
                                        .size_full()
                                        .track_scroll(&state.scroll),
                                )
                                .child(Scrollbar::vertical(&state.scroll).viewport_from_layout()),
                        )
                    })
                    .children(self.relation_details(cx)),
            )
            .into_any_element()
    }

    fn passage_row(&self, i: usize, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let session = self.session.as_ref()?;
        let state = &self.sidebar.relations;
        let item = match *state.rows.get(i)? {
            Row::Page(page) => {
                let current =
                    self.document.as_ref()?.pdf.as_ref()?.current_page + 1 == page as usize;
                return Some(
                    div()
                        .h(px(tokens::ROW))
                        .flex()
                        .items_center()
                        .px(px(tokens::SECTION_GAP))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(if current { ACCENT } else { MUTED }))
                        .child(format!("第 {page} 页"))
                        .when(current, |label| label.font_weight(FontWeight::SEMIBOLD))
                        .into_any_element(),
                );
            }
            Row::Passage(n) => n,
        };
        let passage = state.passages.get(item)?;
        let region = &session.registry().file.regions[passage.region];
        let page = region.theory.area.as_ref()?.page;
        let id = region.id.clone();
        let label = self
            .passage_caption(region)
            .unwrap_or_else(|| title(region));
        let count = passage.links.len();
        let summary = crate::app::mcp::reading_summary(&region.summary).trim();
        let tip = format!(
            "第 {page} 页 · {label} · {count} 处关联{}",
            if summary.is_empty() {
                String::new()
            } else {
                format!("\n{}", truncate_text(summary, 180))
            }
        );
        let version = Version::current(session);
        let selected = state.active == Some(item);
        let color = PALETTE[region.color.unwrap_or_default() as usize % PALETTE.len()];
        let marker = passage
            .links
            .iter()
            .find_map(|&i| self.number_and_color(&session.registry().file.links[i]));
        let symbol = if let Some((number, ink)) = marker {
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .h(px(16.))
                .min_w(px(16.))
                .px(px(3.))
                .rounded_full()
                .text_size(px(11.))
                .line_height(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .bg(rgb(ink))
                .text_color(rgb(0xffffff))
                .child(number.to_string())
        } else {
            div()
                .flex_none()
                .w(px(8.))
                .h(px(8.))
                .rounded_full()
                .bg(rgb(color))
        };
        let cursor = Cursor::Paper(item);
        let focused = self.sidebar.relation_focus.is_focused(window) && state.cursor == cursor;
        let identity = format!("paper-{}-{}-{id}", version.generation, version.revision);
        let button = entry(identity, format!("region-{id}"), tip, selected, focused)
            .text_size(px(self.nav_font))
            .h(px(tokens::ROW))
            .pl(px(tokens::GRID + passage.depth as f32 * tokens::SECTION_GAP))
            .pr(px(tokens::GRID))
            .on_click(cx.listener(move |app, _, window, cx| {
                app.activate_relation(cursor, false, window, cx)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, window, cx| {
                    if app.session.as_ref().map(Version::current) != Some(version) {
                        return;
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    if !app.select_region_in_memory(&id, cx) {
                        return;
                    }
                    let focus = app.sidebar.relation_focus.clone();
                    let items = app.region_context_items(&id);
                    app.open_sidebar_context_menu(event.position, focus, items, window, cx);
                }),
            )
            .child(
                div()
                    .w(px(16.))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .items_center()
                    .child(symbol),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .when(selected, |s| s.font_weight(FontWeight::SEMIBOLD))
                    .child(label),
            )
            .when(count != 1, |row| {
                row.child(
                    div()
                        .flex_none()
                        .min_w(px(12.))
                        .text_right()
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(if selected { ACCENT } else { MUTED }))
                        .child(if count == 0 {
                            "—".into()
                        } else {
                            count.to_string()
                        }),
                )
            });
        Some(
            div()
                .h(px(tokens::ROW))
                .px(px(6.))
                .child(button)
                .into_any_element(),
        )
    }
}
