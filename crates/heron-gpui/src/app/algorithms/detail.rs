use super::super::*;
use super::*;

impl HeronApp {
    pub(in crate::app) fn render_algorithm_detail(
        &self,
        docked: bool,
        cx: &mut Context<Self>,
    ) -> Workspace {
        let selected = self.selected_algorithm_module();
        let mut support: Vec<AnyElement> = Vec::new();
        let mut children: Vec<AnyElement> = Vec::new();
        if let Some(module) = selected {
            children.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::GRID))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(2. * tokens::GRID))
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .text_size(px(tokens::TITLE))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(tokens::TEXT))
                                    .truncate()
                                    .child(module.name.clone()),
                            )
                            .child(algorithm_status_chip(module.status)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(tokens::GRID))
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::MUTED))
                            .child({
                                let path = module.path.clone();
                                controls::press_button(
                                    div()
                                        .id("algorithm-source-open")
                                        .role(gpui::Role::Button)
                                        .aria_label(format!("打开源码 {}", module.path))
                                        .debug_selector(|| "algorithm-source-open".to_string())
                                        .min_w(px(0.))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .truncate()
                                        .cursor_pointer()
                                        .font_family(code_font())
                                        .text_color(rgb(tokens::ACCENT))
                                        .text_ellipsis_middle()
                                        .child(module.path.clone()),
                                    cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.open_algorithm_source(&path, None, cx);
                                    }),
                                )
                            })
                            .child(
                                div()
                                    .flex_none()
                                    .font_features(tokens::tnum(&gpui::FontFeatures::default()))
                                    .child(format!("· {} 行", module.line_count)),
                            )
                            .children(module.size.map(|size| {
                                div()
                                    .flex_none()
                                    .font_features(tokens::tnum(&gpui::FontFeatures::default()))
                                    .child(format!("· {}", format_bytes(size)))
                                    .into_any_element()
                            })),
                    )
                    .child(
                        div()
                            .whitespace_normal()
                            .line_height(px(5. * tokens::GRID))
                            .text_size(px(tokens::BODY))
                            .text_color(rgb(if module.summary.trim().is_empty() {
                                tokens::MUTED
                            } else {
                                tokens::TEXT
                            }))
                            .child(if module.summary.trim().is_empty() {
                                "该文件没有模块说明。".to_string()
                            } else {
                                module.summary.clone()
                            }),
                    )
                    .child(algorithm_fact_line(&module))
                    .into_any_element(),
            );
            if let Some(error) = module.error.clone() {
                children.push(
                    div()
                        .debug_selector(|| "algorithm-module-error".to_string())
                        .w_full()
                        .p(px(2. * tokens::GRID))
                        .rounded(px(tokens::CONTROL_RADIUS))
                        .bg(rgb(tokens::DANGER).opacity(0.08))
                        .text_size(px(tokens::BODY))
                        .line_height(px(5. * tokens::GRID))
                        .text_color(rgb(tokens::DANGER))
                        .child(error)
                        .into_any_element(),
                );
            }
            let references = if docked { &mut support } else { &mut children };
            references.extend(self.render_algorithm_candidates(&module, cx));
            if !module.missing.is_empty() {
                let mut gaps = div()
                    .debug_selector(|| "algorithm-gaps".to_string())
                    .w_full()
                    .p(px(2. * tokens::GRID))
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .bg(rgba(tokens::WARN_SOFT))
                    .flex()
                    .flex_col()
                    .gap(px(tokens::GRID))
                    .child(
                        div()
                            .text_size(px(tokens::CAPTION))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(tokens::WARN))
                            .child("待补充"),
                    );
                for gap in &module.missing {
                    gaps = gaps.child(
                        div()
                            .text_size(px(tokens::CAPTION))
                            .line_height(px(5. * tokens::GRID))
                            .text_color(rgb(tokens::MUTED))
                            .child(format!("· {gap}")),
                    );
                }
                gaps = gaps
                    .child(
                        div()
                            .pt(px(tokens::GRID))
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::MUTED))
                            .child("依据现有 docstring 约定填写以下引用后重新索引："),
                    )
                    .child(
                        div()
                            .font_family(code_font())
                            .text_size(px(tokens::CODE))
                            .line_height(px(tokens::CODE_LINE))
                            .text_color(rgb(tokens::MUTED))
                            .child("Theory: theory/…"),
                    )
                    .child(
                        div()
                            .font_family(code_font())
                            .text_size(px(tokens::CODE))
                            .line_height(px(tokens::CODE_LINE))
                            .text_color(rgb(tokens::MUTED))
                            .child("Validation: code/tests/…::test_name"),
                    );
                references.push(gaps.into_any_element());
            }

            let displayed = module.displayed_interfaces();
            if displayed.is_empty() {
                if module.error.is_none() {
                    children.push(
                        div()
                            .debug_selector(|| "algorithm-interfaces-empty".to_string())
                            .child(controls::hint("未发现顶层函数或类方法。"))
                            .into_any_element(),
                    );
                }
            } else {
                let mut interfaces = div().flex().flex_col().gap(px(tokens::GRID));
                if module.showing_private_only() {
                    interfaces =
                        interfaces.child(controls::hint("该文件没有公开接口，以下为内部函数。"));
                }
                for (position, interface) in displayed.iter().enumerate() {
                    interfaces = interfaces.child(self.render_algorithm_interface(
                        &module.path,
                        interface,
                        position,
                        cx,
                    ));
                }
                children.extend(controls::section(
                    "algorithm-section-interfaces",
                    "接口",
                    Some(controls::section_count(displayed.len())),
                    Some(interfaces.into_any_element()),
                ));
            }

            let mut theory = div().flex().flex_col().gap(px(tokens::GRID));
            for (position, reference) in module.theory.iter().enumerate() {
                theory =
                    theory.child(self.render_algorithm_theory_reference(reference, position, cx));
            }
            let theory_meta = {
                let mut meta = div()
                    .min_w(px(0.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(tokens::SECTION_GAP));
                if let Some(title) = module.theory_title.clone() {
                    meta = meta.child(controls::section_note(title));
                }
                meta.child(controls::section_count(module.theory.len()))
                    .into_any_element()
            };
            support.extend(controls::section(
                "algorithm-section-theory",
                "理论引用",
                Some(theory_meta),
                (!module.theory.is_empty()).then(|| theory.into_any_element()),
            ));

            let mut validation = div().flex().flex_col().gap(px(tokens::GRID));
            for (position, reference) in module.validation.iter().enumerate() {
                validation = validation
                    .child(self.render_algorithm_validation_reference(reference, position, cx));
            }
            support.extend(controls::section(
                "algorithm-section-validation",
                "验证",
                Some(controls::section_count(module.validation.len())),
                (!module.validation.is_empty()).then(|| validation.into_any_element()),
            ));

            support.push(
                div()
                    .debug_selector(|| "algorithm-evidence-note".to_string())
                    .w_full()
                    .pt(px(tokens::SECTION_GAP))
                    .border_t_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .text_size(px(tokens::CAPTION))
                    .line_height(px(5. * tokens::GRID))
                    .text_color(rgb(tokens::MUTED))
                    .child("这里只检查理论文件、标题和测试函数是否存在。Heron 未执行测试，也未判断实现是否符合理论。")
                    .into_any_element(),
            );
        } else {
            children.push(controls::empty_state_action(
                "algorithm-detail-placeholder",
                "还没有选择模块",
                Some("从左侧选择模块，或调整搜索和筛选条件。"),
                None,
            ));
        }

        if !docked {
            children.append(&mut support);
        }
        let detail = div()
            .id("algorithm-detail")
            .debug_selector(|| "algorithm-detail".to_string())
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .min_h(px(0.))
            .overflow_y_scroll()
            .p(px(tokens::SECTION_GAP * 2.))
            .flex()
            .flex_col()
            .gap(px(tokens::PAGE_PAD))
            .bg(rgb(tokens::PANEL))
            .children(children);
        let page = Workspace::new(detail);
        if support.is_empty() {
            return page;
        }
        page.details(
            div()
                .debug_selector(|| "algorithm-inspector".into())
                .w(relative(0.27))
                .min_w(px(320.))
                .max_w(px(392.))
                .h_full()
                .flex_none()
                .flex()
                .flex_col()
                .bg(rgb(tokens::SIDEBAR))
                .border_l_1()
                .border_color(rgba(tokens::BORDER_RGBA))
                .child(rail_heading("关联与验证"))
                .child(
                    div()
                        .id("algorithm-inspector-scroll")
                        .flex_1()
                        .min_h(px(0.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .p(px(tokens::PAGE_PAD))
                        .gap(px(tokens::PAGE_PAD))
                        .children(support),
                ),
        )
    }

    pub(in crate::app) fn render_algorithm_candidates(
        &self,
        module: &AlgorithmModule,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let lookup = &self.algorithm_ui.candidates;
        let selected = lookup.module_id.as_deref() == Some(module.id.as_str());
        let loading = selected && lookup.loading;
        let completed = selected && lookup.completed;
        let action_label = if selected {
            "重新查找"
        } else {
            "查找相关代码"
        };
        let mut meta = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(tokens::SECTION_GAP));
        if completed {
            meta = meta.child(controls::section_count(lookup.candidates.len()));
        }
        meta = meta.child(algorithm_action_button(
            action_label,
            "algorithm-candidates-find",
            !loading,
            false,
            Self::lookup_algorithm_candidates,
            cx,
        ));

        let mut body = div().flex().flex_col().gap(px(2. * tokens::GRID));
        if !selected {
            body = body.child(controls::hint("按当前模块摘要与接口查找相关实现。"));
        } else if loading {
            body = body.child(
                div()
                    .debug_selector(|| "algorithm-candidates-loading".to_string())
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child("正在用 codebase-memory-mcp 查找相关代码位置…"),
            );
        } else {
            if let Some(error) = lookup.provider_error.as_ref() {
                let detail = if lookup.candidates.is_empty() {
                    format!("codebase-memory-mcp 暂不可用：{error}。本地 Python 索引也没有找到匹配接口。")
                } else {
                    format!("codebase-memory-mcp 暂不可用：{error}。以下仅来自本地 Python 候选。")
                };
                body = body.child(
                    div()
                        .debug_selector(|| "algorithm-candidates-error".to_string())
                        .w_full()
                        .p(px(2. * tokens::GRID))
                        .rounded(px(tokens::CONTROL_RADIUS))
                        .bg(rgba(tokens::WARN_SOFT))
                        .text_size(px(tokens::CAPTION))
                        .line_height(px(5. * tokens::GRID))
                        .text_color(rgb(tokens::WARN))
                        .child(detail),
                );
            } else if lookup.memory_hits == 0 && lookup.local_hits > 0 {
                body = body.child(
                    div()
                        .debug_selector(|| "algorithm-candidates-source-note".to_string())
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::MUTED))
                        .child("codebase-memory-mcp 没有返回命中，当前显示本地 Python 候选。"),
                );
            }
            if lookup.candidates.is_empty() {
                body = body.child(
                    div()
                        .debug_selector(|| "algorithm-candidates-empty".to_string())
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::MUTED))
                        .child("没有找到相关代码位置；可打开上方源码手动核对。"),
                );
            } else {
                for (position, item) in lookup.candidates.iter().enumerate() {
                    let candidate = &item.candidate;
                    let path = candidate.path.clone();
                    let line = candidate.start;
                    let selector = format!("algorithm-candidate-{position}");
                    let range = if candidate.end > candidate.start {
                        format!("L{}–{}", candidate.start, candidate.end)
                    } else {
                        format!("L{}", candidate.start)
                    };
                    body = body.child(
                        div()
                            .id(selector.clone())
                            .debug_selector(move || selector.clone())
                            .w_full()
                            .px(px(2. * tokens::GRID))
                            .py(px(2. * tokens::GRID))
                            .rounded(px(tokens::CONTROL_RADIUS))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.open_algorithm_source(&path, Some(line), cx);
                            }))
                            .flex()
                            .flex_col()
                            .gap(px(tokens::GRID))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(2. * tokens::GRID))
                                    .child(
                                        div()
                                            .min_w(px(0.))
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .truncate()
                                            .font_family(code_font())
                                            .text_size(px(tokens::CODE))
                                            .line_height(px(tokens::CODE_LINE))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(rgb(tokens::TEXT))
                                            .child(candidate.symbol.clone()),
                                    )
                                    .child(algorithm_candidate_source_chip(item.source))
                                    .child(div().flex_1().min_w(px(0.)))
                                    .child(
                                        div()
                                            .flex_none()
                                            .font_family(code_font())
                                            .font_features(tokens::tnum(
                                                &gpui::FontFeatures::default(),
                                            ))
                                            .text_size(px(tokens::CAPTION))
                                            .text_color(rgb(tokens::MUTED))
                                            .child(range),
                                    ),
                            )
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .truncate()
                                    .font_family(code_font())
                                    .text_size(px(tokens::CAPTION))
                                    .text_color(rgb(tokens::ACCENT))
                                    .child(candidate.path.clone()),
                            )
                            .child(
                                div()
                                    .whitespace_normal()
                                    .line_height(px(5. * tokens::GRID))
                                    .text_size(px(tokens::CAPTION))
                                    .text_color(rgb(tokens::MUTED))
                                    .child(candidate.reason.clone()),
                            ),
                    );
                }
            }
        }
        controls::section(
            "algorithm-candidates",
            "相关代码",
            Some(meta.into_any_element()),
            Some(body.into_any_element()),
        )
    }
}
