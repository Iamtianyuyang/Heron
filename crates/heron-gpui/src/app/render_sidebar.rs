//! `app.rs` 拆出的左侧栏渲染。

use super::*;

impl HeronApp {
    pub(crate) fn canvas_sidebar_button(&self, cx: &mut Context<Self>) -> AnyElement {
        design::controls::press_button(
            div()
                .id("btn-canvas-mode")
                .debug_selector(|| "btn-canvas-mode".to_string())
                .role(gpui::Role::Button)
                .aria_label("画布")
                .aria_selected(self.canvas.active)
                .px(px(6.))
                .gap(px(4.))
                .h(px(design::tokens::ROW_COMPACT))
                .flex()
                .items_center()
                .rounded(px(design::tokens::CONTROL_RADIUS))
                .when(self.canvas.active, |button| button.bg(rgb(ACCENT_SOFT)))
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(if self.canvas.active { ACCENT } else { MUTED }))
                .cursor_pointer()
                .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                .child(
                    design::icons::Icon::Canvas
                        .draw(15., if self.canvas.active { ACCENT } else { MUTED }),
                )
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                })
                .child("画布"),
            cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
                this.toggle_canvas_from_control(window, cx);
            }),
        )
        .into_any_element()
    }

    pub(crate) fn render_sidebar(&self, width: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let region_count = self
            .session
            .as_ref()
            .map(|session| session.registry().file.regions.len())
            .unwrap_or(0);
        let region_processor = cx.processor(|this, range: Range<usize>, _window, cx| {
            let mut items: Vec<AnyElement> = Vec::new();
            let Some(regions) = this
                .session
                .as_ref()
                .map(|session| session.registry().file.regions.as_slice())
            else {
                return items;
            };
            for index in range {
                let Some(region) = regions.get(index) else {
                    continue;
                };
                let selected = this.selected_region.as_deref() == Some(region.id.as_str());
                let selected_focus = this
                    .sidebar
                    .selected_region_focus
                    .as_ref()
                    .filter(|(current, _)| current == &region.id)
                    .map(|(_, focus)| focus.clone());
                let id = region.id.clone();
                let click_id = id.clone();
                let selector_id = id.clone();
                let listener = cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                    this.select_region(&click_id, cx);
                    if this.selected_region.as_deref() == Some(click_id.as_str()) {
                        this.region_context_focus(&click_id, cx);
                    }
                    cx.notify();
                });
                let context_id = id.clone();
                let tone = region.color.unwrap_or(0) as usize % PALETTE.len();
                let row = div()
                    .id(("region-row", index))
                    .debug_selector(move || format!("region-{selector_id}"))
                    .role(gpui::Role::Button)
                    .aria_label(region.label.clone())
                    .aria_selected(selected)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .h(px(design::tokens::ROW))
                    .w_full()
                    .px_2()
                    .cursor_pointer()
                    .bg(rgb(if selected { ACCENT_SOFT } else { SIDEBAR }))
                    .hover(|style| style.bg(rgba(design::tokens::HOVER_RGBA)))
                    .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                        window.prevent_default()
                    })
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(move |app, event: &gpui::MouseDownEvent, window, cx| {
                            let valid = app
                                .session
                                .as_ref()
                                .and_then(|session| session.registry().file.regions.get(index))
                                .is_some_and(|region| region.id == context_id);
                            if !valid {
                                return;
                            }
                            window.prevent_default();
                            cx.stop_propagation();
                            let same = app.selected_region.as_deref() == Some(context_id.as_str())
                                && app.selected_link.is_none();
                            if !same && !app.select_region_in_memory(&context_id, cx) {
                                return;
                            }
                            let focus = app.region_context_focus(&context_id, cx);
                            let items = app.region_context_items(&context_id);
                            app.open_sidebar_context_menu(event.position, focus, items, window, cx);
                        }),
                    )
                    .child(
                        div()
                            .w(px(8.))
                            .h(px(8.))
                            .flex_none()
                            .rounded_full()
                            .bg(rgb(PALETTE[tone])),
                    )
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .truncate()
                            .text_size(px(design::tokens::BODY))
                            .when(selected, |label| {
                                label.font_weight(gpui::FontWeight::SEMIBOLD)
                            })
                            .text_color(rgb(if selected { ACCENT } else { TEXT }))
                            .child(region.label.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(design::tokens::CAPTION))
                            .text_color(rgb(design::tokens::MUTED))
                            .child(kind_label(region.kind)),
                    );
                let mut action = design::controls::press_button(row, listener);
                if selected {
                    if let Some(focus) = selected_focus {
                        action = action
                            .with_focus_handle(focus)
                            .with_press_key(("region-row-press", index).into());
                    }
                }
                items.push(action.into_any_element());
            }
            items
        });

        let relations = self.has_relation_tab();
        let active_mode = match self.code_outline.sidebar_mode {
            SidebarMode::Relations if !relations => SidebarMode::Files,
            mode => mode,
        };
        let mut sidebar = div()
            .debug_selector(|| "sidebar".into())
            .relative()
            .w(width)
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(rgb(tokens::SIDEBAR))
            .when(!self.docked_reading_tabs(), |panel| {
                panel.child(self.sidebar_tabs(width, false, cx))
            });
        if active_mode == SidebarMode::Relations {
            sidebar = sidebar.child(self.render_relations(cx));
        } else if active_mode == SidebarMode::Paper {
            sidebar = sidebar.child(self.render_paper_index(cx));
        } else if active_mode == SidebarMode::Outline {
            sidebar = sidebar.child(self.render_code_outline(cx));
        } else if relations || !self.show_desk_context() {
            sidebar = sidebar.child(self.render_file_tree(cx));
        } else {
            sidebar = sidebar
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h(px(sidebar::TREE_MIN))
                        .child(self.render_file_tree(cx))
                        .child(self.sidebar_handle(sidebar::Edge::Regions, cx)),
                )
                .child(
                    div()
                        .flex_none()
                        .h(px(design::tokens::ROW))
                        .px(px(design::tokens::SECTION_GAP))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .border_b_1()
                        .border_color(rgba(design::tokens::BORDER_RGBA))
                        .text_size(px(design::tokens::CAPTION))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(design::tokens::MUTED))
                        .child("论文区域")
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(self.canvas_sidebar_button(cx))
                                .child(
                                    div()
                                        .font_features(self.numerals.features())
                                        .child(format!("{region_count} 个")),
                                ),
                        ),
                )
                .child(
                    div()
                        .debug_selector(|| "sidebar-regions".into())
                        .min_h(px(sidebar::REGIONS_MIN))
                        .h(self.sidebar_regions_height())
                        .w_full()
                        .children({
                            let mut items: Vec<AnyElement> = Vec::new();
                            if region_count == 0 {
                                items.push(design::controls::empty_state(
                                    "region-empty",
                                    "还没有标记段落",
                                    Some(if self.standalone_pdf() {
                                        "在项目文件中打开源码，和当前论文并排对照。"
                                    } else {
                                        "拖选论文原文，再选择「保留为块」。"
                                    }),
                                ));
                            } else {
                                items.push(
                                    uniform_list("region-list", region_count, region_processor)
                                        .size_full()
                                        .into_any_element(),
                                );
                            }
                            items
                        }),
                );
        }
        sidebar
            .child(self.sidebar_handle(sidebar::Edge::Width, cx))
            .child(self.sidebar_capture(cx))
            .into_any_element()
    }
}
