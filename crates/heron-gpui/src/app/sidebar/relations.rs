use super::*;
use heron_app::session::associations::{Hit, Version};

#[derive(Default)]
pub(super) struct State {
    key: Option<(Version, String)>,
    rows: Vec<Row>,
    scroll: UniformListScrollHandle,
    selected: Option<String>,
    regions: usize,
}

#[derive(Clone, Copy)]
struct Row {
    region: usize,
    link: Option<usize>,
}

impl State {
    fn rebuild(&mut self, session: &ProjectSession, path: &str) {
        let version = Version::current(session);
        if self
            .key
            .as_ref()
            .is_some_and(|(v, p)| *v == version && p == path)
        {
            return;
        }
        let file = &session.registry().file;
        let mut grouped = HashMap::<&str, Vec<usize>>::new();
        for (i, link) in file.links.iter().enumerate() {
            if !link.muted && link.theory.path == path {
                if let Some(id) = link.region_id.as_deref() {
                    grouped.entry(id).or_default().push(i);
                }
            }
        }
        let mut regions: Vec<_> = file
            .regions
            .iter()
            .enumerate()
            .filter(|(_, r)| !r.muted && r.theory.path == path && r.theory.area.is_some())
            .collect();
        regions.sort_by_key(|(_, r)| r.theory.area.as_ref().map(|a| (a.page, a.top, a.left)));
        self.rows.clear();
        self.regions = regions.len();
        for (region, r) in regions {
            self.rows.push(Row { region, link: None });
            if let Some(mut links) = grouped.remove(r.id.as_str()) {
                links.sort_by_key(|i| {
                    let code = &file.links[*i].code;
                    (&code.path, code.start, code.end)
                });
                self.rows.extend(links.into_iter().map(|i| Row {
                    region,
                    link: Some(i),
                }));
            }
        }
        self.key = Some((version, path.to_owned()));
        self.scroll = UniformListScrollHandle::new();
        self.selected = None;
    }
}

impl HeronApp {
    pub(in crate::app) fn has_relation_tab(&self) -> bool {
        self.reading_pair.is_some()
            && self.paper_index_label().is_some()
            && self.document.as_ref().is_some_and(|doc| doc.is_pdf)
    }

    // Same order for the first view, a paper click, and the sidebar. Page
    // offsets are meaningful only for the exact PDF imported with the link.
    pub(in crate::app) fn first_paper_hit(&mut self, region: Option<&str>) -> Option<Hit> {
        let session = self.session.as_ref()?;
        let paper = self.document.as_ref()?;
        let page = paper.pdf.as_ref()?.current_page + 1;
        let digest = paper.pdf_digest.as_ref()?;
        let state = &mut self.sidebar.relations;
        state.rebuild(session, &paper.path);
        let file = &session.registry().file;
        state.rows.iter().find_map(|row| {
            let n = row.link?;
            let r = &file.regions[row.region];
            let area = r.theory.area.as_ref()?;
            if area.page as usize != page
                || !area.digest.eq_ignore_ascii_case(digest)
                || region.is_some_and(|id| r.id != id)
                || (region.is_none() && !session.root().join(&file.links[n].code.path).is_file())
            {
                return None;
            }
            Hit::at(session, row.region, n)
        })
    }

    pub(in crate::app) fn prepare_relations(&mut self) {
        if self.code_outline.sidebar_mode != SidebarMode::Relations || !self.has_relation_tab() {
            return;
        }
        let (Some(session), Some(paper)) = (&self.session, &self.document) else {
            return;
        };
        let state = &mut self.sidebar.relations;
        state.rebuild(session, &paper.path);
        if state.selected != self.selected_link {
            state.selected.clone_from(&self.selected_link);
            let file = &session.registry().file;
            if let Some(i) = state.rows.iter().position(|row| {
                row.link
                    .is_some_and(|id| Some(&file.links[id].id) == state.selected.as_ref())
            }) {
                state.scroll.scroll_to_item(i, gpui::ScrollStrategy::Center);
            }
        }
    }

    pub(in crate::app) fn render_relations(&self, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.sidebar.relations;
        let processor = cx.processor(|app, range: Range<usize>, _, cx| {
            range.filter_map(|i| app.relation_row(i, cx)).collect()
        });
        div()
            .debug_selector(|| "sidebar-regions".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_none()
                    .px(px(tokens::SECTION_GAP))
                    .h(px(48.))
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(TEXT))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(
                        div().flex().items_center().gap_2().child("论文对照").child(
                            div()
                                .text_color(rgb(MUTED))
                                .text_size(px(tokens::CAPTION))
                                .font_weight(gpui::FontWeight::NORMAL)
                                .child(format!("{} 个区域", state.regions)),
                        ),
                    )
                    .child(self.canvas_sidebar_button(cx)),
            )
            .when(state.rows.is_empty(), |el| {
                el.child(design::controls::empty_state(
                    "region-empty",
                    "这篇论文还没有区域",
                    Some("框选原文并保留为块，再拖动圆点连接代码块。"),
                ))
            })
            .when(!state.rows.is_empty(), |el| {
                el.child(
                    uniform_list("relation-list", state.rows.len(), processor)
                        .flex_1()
                        .min_h(px(0.))
                        .w_full()
                        .track_scroll(&state.scroll),
                )
            })
            .into_any_element()
    }

    fn relation_row(&self, i: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let session = self.session.as_ref()?;
        let state = &self.sidebar.relations;
        let row = *state.rows.get(i)?;
        let file = &session.registry().file;
        let region = file.regions.get(row.region)?;
        let page = region.theory.area.as_ref()?.page;
        let link = row.link.and_then(|n| file.links.get(n));
        let selected = link.map_or_else(
            || self.selected_region.as_ref() == Some(&region.id),
            |link| self.selected_link.as_ref() == Some(&link.id),
        );
        let color = PALETTE[region.color.unwrap_or_default() as usize % PALETTE.len()];
        let id = region.id.clone();
        let label = if region.label.trim().is_empty() {
            format!("第 {page} 页原文框")
        } else {
            region.label.clone()
        };
        let selector = link.map_or_else(
            || format!("region-{id}"),
            |link| format!("relation-{}", link.id),
        );
        let mut button = div()
            .id(("relation", i))
            .debug_selector(move || selector.clone())
            .role(gpui::Role::Button)
            .aria_selected(selected)
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(tokens::ROW))
            .w_full()
            .px(px(tokens::SECTION_GAP))
            .cursor_pointer()
            .font_features(self.numerals.features())
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)));
        if let Some(link) = link {
            let code = &link.code;
            let name = code.path.rsplit('/').next().unwrap_or(&code.path);
            let range = if code.start == code.end {
                format!("L{}", code.start)
            } else {
                format!("L{}–{}", code.start, code.end)
            };
            let tip = format!("第 {page} 页 · {label} · {} · {range}", code.path);
            button = button
                .aria_label(tip.clone())
                .tooltip(move |_, cx| cx.new(|_| NavigationTip(tip.clone())).into())
                .pl(px(26.))
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(if selected { ACCENT } else { MUTED }))
                .when(selected, |el| {
                    el.bg(rgb(ACCENT_SOFT))
                        .font_weight(gpui::FontWeight::MEDIUM)
                })
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .text_ellipsis_middle()
                        .child(name.to_owned()),
                )
                .child(div().flex_none().child(range));
        } else {
            let tip = format!("第 {page} 页 · {label}");
            let context = id.clone();
            let version = Version::current(session);
            button = button
                .aria_label(tip.clone())
                .tooltip(move |_, cx| cx.new(|_| NavigationTip(tip.clone())).into())
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |app, event: &gpui::MouseDownEvent, window, cx| {
                        if app.session.as_ref().map(Version::current) != Some(version) {
                            return;
                        }
                        window.prevent_default();
                        cx.stop_propagation();
                        if !app.select_region_in_memory(&context, cx) {
                            return;
                        }
                        let focus = app.region_context_focus(&context, cx);
                        let items = app.region_context_items(&context);
                        app.open_sidebar_context_menu(event.position, focus, items, window, cx);
                    }),
                )
                .text_size(px(tokens::BODY))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(if selected { ACCENT } else { TEXT }))
                .child(div().flex_none().size(px(8.)).rounded_full().bg(rgb(color)))
                .child(div().flex_1().min_w(px(0.)).truncate().child(label))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(MUTED))
                        .child(format!("P{page}")),
                );
        }
        let hit = row
            .link
            .or_else(|| {
                state
                    .rows
                    .get(i + 1)
                    .filter(|next| next.region == row.region)
                    .and_then(|next| next.link)
            })
            .and_then(|n| Hit::at(session, row.region, n));
        let mut action = design::controls::press_button(
            button,
            cx.listener(move |app, _: &gpui::ClickEvent, window, cx| {
                if let Some(hit) = &hit {
                    app.navigate_association(hit.clone(), Some(window), cx);
                } else {
                    app.select_region(&id, cx);
                    cx.notify();
                }
            }),
        );
        if link.is_none() && selected {
            if let Some((_, focus)) = self
                .sidebar
                .selected_region_focus
                .as_ref()
                .filter(|(id, _)| id == &region.id)
            {
                action = action
                    .with_focus_handle(focus.clone())
                    .with_press_key(("relation-press", i).into());
            }
        }
        Some(action.into_any_element())
    }
}
