use super::super::*;
use super::*;

impl HeronApp {
    pub(in crate::app) fn render_algorithm_interface(
        &self,
        module_path: &str,
        interface: &AlgorithmInterface,
        position: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let interface_selector = format!("algorithm-interface-{position}");
        let mut content = div().flex().flex_col().gap(px(tokens::GRID)).child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2. * tokens::GRID))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .truncate()
                        .font_family(code_font())
                        .text_size(px(tokens::CODE))
                        .line_height(px(tokens::CODE_LINE))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(tokens::TEXT))
                        .child(interface.name.clone()),
                )
                .child({
                    let path = module_path.to_string();
                    let line = interface.line;
                    let selector = format!("algorithm-interface-line-{position}");
                    div()
                        .id(selector.clone())
                        .debug_selector(move || selector.clone())
                        .role(gpui::Role::Button)
                        .flex_none()
                        .cursor_pointer()
                        .hover(|style| style.text_color(rgb(tokens::ACCENT)))
                        .font_family(code_font())
                        .font_features(tokens::tnum(&gpui::FontFeatures::default()))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::MUTED))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_algorithm_source(&path, Some(line), cx);
                        }))
                        .child(format!("第 {line} 行"))
                }),
        );
        if !interface.summary.is_empty() {
            content = content.child(
                div()
                    .whitespace_normal()
                    .line_height(px(5. * tokens::GRID))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child(interface.summary.clone()),
            );
        }
        content = content.child(
            div()
                .debug_selector({
                    let selector = format!("algorithm-interface-signature-{position}");
                    move || selector.clone()
                })
                .w_full()
                .px(px(2. * tokens::GRID))
                .py(px(tokens::GRID))
                .rounded(px(tokens::CONTROL_RADIUS))
                .bg(rgb(tokens::CODE_RAIL))
                .font_family(code_font())
                .text_size(px(tokens::CODE))
                .line_height(px(tokens::CODE_LINE))
                .whitespace_normal()
                .text_color(rgb(tokens::TEXT))
                .child(interface.signature.clone()),
        );

        let mut parameters = div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(tokens::GRID));
        if interface.parameters.is_empty() {
            parameters = parameters.child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child("无参数"),
            );
        } else {
            parameters = parameters.children(
                interface
                    .parameters
                    .iter()
                    .map(algorithm_parameter_chip)
                    .collect::<Vec<_>>(),
            );
        }
        content = content
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(tokens::GRID))
                    .child(
                        div()
                            .w(px(tokens::ROW))
                            .flex_none()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::MUTED))
                            .child("输入"),
                    )
                    .child(parameters),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(tokens::GRID))
                    .child(
                        div()
                            .w(px(tokens::ROW))
                            .flex_none()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::MUTED))
                            .child("输出"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .font_family(code_font())
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::MUTED))
                            .child(
                                interface
                                    .returns
                                    .clone()
                                    .unwrap_or_else(|| "未标注".to_string()),
                            ),
                    ),
            );

        if !interface.theory.is_empty() || !interface.validation.is_empty() {
            let mut links = div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(tokens::GRID));
            for (reference_index, reference) in interface.theory.iter().enumerate() {
                let selector = format!("algorithm-interface-{position}-theory-{reference_index}");
                if reference.state == LinkState::Resolved {
                    let path = reference.path.clone();
                    let label = format!("理论 · {}", theory_reference_text(reference));
                    links = links.child(
                        div()
                            .id(selector.clone())
                            .debug_selector(move || selector.clone())
                            .role(gpui::Role::Button)
                            .flex_none()
                            .px(px(tokens::GRID))
                            .py(px(1.))
                            .rounded(px(tokens::CONTROL_RADIUS))
                            .bg(rgb(tokens::ACCENT_SOFT))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(tokens::ACCENT_SOFT)))
                            .font_family(code_font())
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::ACCENT))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.open_algorithm_source(&path, None, cx);
                            }))
                            .child(label),
                    );
                } else {
                    links = links.child(algorithm_broken_reference_chip(
                        selector,
                        format!(
                            "理论 · {}（{}）",
                            reference.reference,
                            reference.state.label()
                        ),
                    ));
                }
            }
            for (reference_index, reference) in interface.validation.iter().enumerate() {
                let selector =
                    format!("algorithm-interface-{position}-validation-{reference_index}");
                if reference.state == LinkState::Resolved {
                    let path = reference.path.clone();
                    let line = reference.line;
                    let label = format!("验证 · {}", validation_reference_text(reference));
                    links = links.child(
                        div()
                            .id(selector.clone())
                            .debug_selector(move || selector.clone())
                            .role(gpui::Role::Button)
                            .flex_none()
                            .px(px(tokens::GRID))
                            .py(px(1.))
                            .rounded(px(tokens::CONTROL_RADIUS))
                            .bg(rgb(tokens::ACCENT_SOFT))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(tokens::ACCENT_SOFT)))
                            .font_family(code_font())
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::ACCENT))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.open_algorithm_source(&path, line, cx);
                            }))
                            .child(label),
                    );
                } else {
                    links = links.child(algorithm_broken_reference_chip(
                        selector,
                        format!(
                            "验证 · {}（{}）",
                            reference.reference,
                            reference.state.label()
                        ),
                    ));
                }
            }
            content = content.child(links);
        }

        div()
            .id(("algorithm-interface", position))
            .debug_selector(move || interface_selector.clone())
            .w_full()
            .py(px(tokens::SECTION_GAP))
            .border_t_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .child(content)
            .into_any_element()
    }

    pub(in crate::app) fn render_algorithm_theory_reference(
        &self,
        reference: &TheoryReference,
        position: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let resolved = reference.state == LinkState::Resolved;
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(tokens::GRID));
        if resolved {
            let path = reference.path.clone();
            let click_path = path.clone();
            let selector = format!("algorithm-theory-open-{position}");
            row = row.child(
                div()
                    .id(selector.clone())
                    .debug_selector(move || selector.clone())
                    .role(gpui::Role::Button)
                    .flex_1()
                    .min_w(px(30. * tokens::GRID))
                    .whitespace_normal()
                    .cursor_pointer()
                    .font_family(code_font())
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::ACCENT))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_algorithm_source(&click_path, None, cx);
                    }))
                    .child(theory_reference_text(reference)),
            );
            let action_selector = format!("algorithm-theory-action-{position}");
            row = row.child(
                div()
                    .id(action_selector.clone())
                    .debug_selector(move || action_selector.clone())
                    .role(gpui::Role::Button)
                    .flex_none()
                    .px(px(tokens::GRID))
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .cursor_pointer()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .hover(|style| {
                        style
                            .text_color(rgb(tokens::ACCENT))
                            .bg(rgba(tokens::HOVER_RGBA))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_algorithm_source(&path, None, cx);
                    }))
                    .child("打开文档"),
            );
        } else {
            let selector = format!("algorithm-theory-broken-{position}");
            row = row.child(
                div()
                    .debug_selector(move || selector.clone())
                    .flex_1()
                    .min_w(px(30. * tokens::GRID))
                    .whitespace_normal()
                    .font_family(code_font())
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::DANGER))
                    .child(reference.reference.clone()),
            );
        }
        row = row.child(algorithm_link_state_chip(reference.state));
        let mut content = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(tokens::GRID))
            .child(row);
        if let Some(title) = reference.title.clone() {
            content = content.child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child(title),
            );
        }
        if let Some(detail) = reference.detail.clone() {
            content = content.child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::DANGER))
                    .child(detail),
            );
        }
        div()
            .w_full()
            .px(px(2. * tokens::GRID))
            .py(px(2. * tokens::GRID))
            .rounded(px(tokens::CONTROL_RADIUS))
            .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
            .child(content)
            .into_any_element()
    }

    pub(in crate::app) fn render_algorithm_validation_reference(
        &self,
        reference: &ValidationReference,
        position: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let resolved = reference.state == LinkState::Resolved;
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(tokens::GRID));
        if resolved {
            let path = reference.path.clone();
            let click_path = path.clone();
            let line = reference.line;
            let selector = format!("algorithm-validation-open-{position}");
            row = row.child(
                div()
                    .id(selector.clone())
                    .debug_selector(move || selector.clone())
                    .role(gpui::Role::Button)
                    .flex_1()
                    .min_w(px(30. * tokens::GRID))
                    .whitespace_normal()
                    .cursor_pointer()
                    .font_family(code_font())
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::ACCENT))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_algorithm_source(&click_path, line, cx);
                    }))
                    .child(validation_reference_text(reference)),
            );
            let action_selector = format!("algorithm-validation-action-{position}");
            row = row.child(
                div()
                    .id(action_selector.clone())
                    .debug_selector(move || action_selector.clone())
                    .role(gpui::Role::Button)
                    .flex_none()
                    .px(px(tokens::GRID))
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .cursor_pointer()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .hover(|style| {
                        style
                            .text_color(rgb(tokens::ACCENT))
                            .bg(rgba(tokens::HOVER_RGBA))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_algorithm_source(&path, line, cx);
                    }))
                    .child("打开测试"),
            );
        } else {
            let selector = format!("algorithm-validation-broken-{position}");
            row = row.child(
                div()
                    .debug_selector(move || selector.clone())
                    .flex_1()
                    .min_w(px(30. * tokens::GRID))
                    .whitespace_normal()
                    .font_family(code_font())
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::DANGER))
                    .child(reference.reference.clone()),
            );
        }
        row = row.child(algorithm_link_state_chip(reference.state));
        let mut content = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(tokens::GRID))
            .child(row);
        if let Some(line) = reference.line {
            content = content.child(
                div()
                    .font_features(tokens::tnum(&gpui::FontFeatures::default()))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child(format!("测试函数位于第 {line} 行")),
            );
        }
        if let Some(detail) = reference.detail.clone() {
            content = content.child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::DANGER))
                    .child(detail),
            );
        }
        div()
            .w_full()
            .px(px(2. * tokens::GRID))
            .py(px(2. * tokens::GRID))
            .rounded(px(tokens::CONTROL_RADIUS))
            .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
            .child(content)
            .into_any_element()
    }
}
