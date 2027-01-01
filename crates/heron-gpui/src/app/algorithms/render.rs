use super::super::*;
use super::*;

pub(in crate::app) fn reconcile_algorithm_selection(
    index: &AlgorithmIndex,
    selected_id: Option<&str>,
    query: &str,
    filter: AlgorithmStatusFilter,
) -> Option<String> {
    if index.modules.is_empty() {
        return None;
    }
    if let Some(selected) = selected_id {
        if index.modules.iter().any(|module| module.id == selected) {
            return Some(selected.to_string());
        }
    }
    let visible = filter_modules(&index.modules, query, filter);
    visible
        .iter()
        .find(|module| module.status == ModuleStatus::Linked)
        .or_else(|| visible.first())
        .map(|module| module.id.clone())
}

pub(in crate::app) fn push_query_text(parts: &mut Vec<String>, text: &str, limit: usize) {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return;
    }
    let clipped = trimmed.chars().take(limit).collect::<String>();
    if !parts.contains(&clipped) {
        parts.push(clipped);
    }
}

pub(in crate::app) fn algorithm_module_query(module: &AlgorithmModule) -> String {
    let mut parts = Vec::new();
    push_query_text(&mut parts, &module.summary, 400);
    push_query_text(&mut parts, &module.doc, 600);
    let mut interfaces = module
        .interfaces
        .iter()
        .filter(|interface| interface.is_public)
        .collect::<Vec<_>>();
    if interfaces.is_empty() {
        interfaces.extend(module.interfaces.iter());
    }
    for interface in interfaces.into_iter().take(8) {
        let mut detail = interface.name.clone();
        if !interface.summary.trim().is_empty() {
            detail.push_str(": ");
            detail.push_str(interface.summary.trim());
        } else if !interface.doc.trim().is_empty() {
            detail.push_str(": ");
            detail.push_str(interface.doc.trim());
        }
        push_query_text(&mut parts, &detail, 220);
    }
    if parts.is_empty() {
        push_query_text(&mut parts, &module.name.replace('_', " "), 200);
        push_query_text(&mut parts, &module.path, 260);
    }
    parts.join("\n").chars().take(1600).collect()
}

pub(in crate::app) fn lookup_code_candidates(
    root: &Path,
    module: &AlgorithmModule,
    modules: &[AlgorithmModule],
    memory: &CodeMemory,
) -> CandidateLookupResult {
    let query = algorithm_module_query(module);
    let (remote_candidates, provider_error) =
        match memory.locate(root, &query, Some(CANDIDATE_LIMIT as u32)) {
            Ok(locations) => (memory_candidates(&locations), None),
            Err(error) => (Vec::new(), Some(error)),
        };
    let local_candidates = suggest_index_candidates(&query, modules, CANDIDATE_LIMIT);
    let merged = merge_code_candidates(&remote_candidates, &local_candidates, CANDIDATE_LIMIT);
    let mut memory_hits = 0usize;
    let mut local_hits = 0usize;
    let candidates = merged
        .into_iter()
        .map(|candidate| {
            let source = if remote_candidates.contains(&candidate) {
                memory_hits += 1;
                CandidateSource::CodeMemory
            } else {
                local_hits += 1;
                CandidateSource::Local
            };
            AlgorithmCandidate { candidate, source }
        })
        .collect();
    CandidateLookupResult {
        candidates,
        provider_error,
        memory_hits,
        local_hits,
    }
}

/// 「全部 / 引用完整 / 待补充」筛选按钮：与搜索框同高，选中态用浅底而不是边框。
pub(in crate::app) fn algorithm_filter_button(
    label: &'static str,
    count: usize,
    selector: &'static str,
    filter: AlgorithmStatusFilter,
    active: bool,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let mut button = div()
        .id(selector)
        .debug_selector(move || selector.to_owned())
        .role(gpui::Role::Button)
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::GRID))
        .h(px(controls::INPUT_HEIGHT))
        .px(px(2. * tokens::GRID))
        .rounded(px(tokens::CONTROL_RADIUS))
        .cursor_pointer()
        .text_size(px(tokens::CAPTION))
        .aria_label(label)
        .aria_selected(active)
        .child(label)
        .child(
            div()
                .font_features(tokens::tnum(&gpui::FontFeatures::default()))
                .text_color(rgb(if active {
                    tokens::ACCENT
                } else {
                    tokens::DISABLED
                }))
                .child(count.to_string()),
        );
    if active {
        button = button
            .bg(rgb(tokens::ACCENT_SOFT))
            .text_color(rgb(tokens::ACCENT));
    } else {
        button = button
            .text_color(rgb(tokens::MUTED))
            .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)));
    }
    controls::press_button(
        button,
        cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.set_algorithm_filter(filter, cx);
        }),
    )
    .into_any_element()
}

/// 页面级动作按钮。`primary` 只给首个可执行动作（索引为空时的重新索引）。
pub(in crate::app) fn algorithm_action_button(
    label: &'static str,
    selector: &'static str,
    enabled: bool,
    primary: bool,
    action: fn(&mut HeronApp, &mut Context<HeronApp>),
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let frame = div()
        .id(selector)
        .debug_selector(move || selector.to_owned())
        .role(gpui::Role::Button)
        .flex_none()
        .flex()
        .items_center()
        .h(px(controls::INPUT_HEIGHT))
        .px(px(2. * tokens::GRID))
        .rounded(px(tokens::CONTROL_RADIUS))
        .text_size(px(tokens::CAPTION));
    if !enabled {
        return frame
            .text_color(rgb(tokens::DISABLED))
            .child(label)
            .into_any_element();
    }
    let frame = if primary {
        frame
            .bg(rgb(tokens::ACCENT))
            .text_color(rgb(tokens::PANEL))
            .cursor_pointer()
    } else {
        frame
            .text_color(rgb(tokens::ACCENT))
            .cursor_pointer()
            .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
    };
    let button = controls::text_button(
        frame,
        label,
        cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            action(this, cx);
        }),
    );
    if primary { button.on_accent() } else { button }.into_any_element()
}

pub(in crate::app) fn algorithm_chip(
    text: impl Into<SharedString>,
    background: gpui::Rgba,
    foreground: u32,
) -> Div {
    div()
        .flex_none()
        .px(px(tokens::GRID))
        .rounded(px(tokens::GRID))
        .bg(background)
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(foreground))
        .child(text.into())
}

pub(in crate::app) fn algorithm_status_chip(status: ModuleStatus) -> AnyElement {
    let (background, foreground) = match status {
        ModuleStatus::Linked => (rgb(tokens::ACCENT_SOFT), tokens::ACCENT),
        ModuleStatus::Partial | ModuleStatus::Pending => (rgba(tokens::WARN_SOFT), tokens::WARN),
        ModuleStatus::Unreadable => (rgb(tokens::DANGER).opacity(0.08), tokens::DANGER),
    };
    algorithm_chip(status.label(), background, foreground).into_any_element()
}

pub(in crate::app) fn algorithm_link_state_chip(state: LinkState) -> AnyElement {
    let (background, foreground) = if state == LinkState::Resolved {
        (rgba(tokens::HOVER_RGBA), tokens::OK)
    } else {
        (rgb(tokens::DANGER).opacity(0.08), tokens::DANGER)
    };
    algorithm_chip(state.label(), background, foreground).into_any_element()
}

pub(in crate::app) fn algorithm_candidate_source_chip(source: CandidateSource) -> AnyElement {
    let (background, foreground) = match source {
        CandidateSource::CodeMemory => (rgb(tokens::ACCENT_SOFT), tokens::ACCENT),
        CandidateSource::Local => (rgba(tokens::HOVER_RGBA), tokens::MUTED),
    };
    algorithm_chip(source.label(), background, foreground).into_any_element()
}

/// 参数药丸：`name: annotation = default · 可选`，等宽字体、无边框。
pub(in crate::app) fn algorithm_parameter_chip(parameter: &InterfaceParameter) -> AnyElement {
    let mut text = parameter.name.clone();
    if let Some(annotation) = parameter.annotation.as_deref() {
        text.push_str(": ");
        text.push_str(annotation);
    }
    if let Some(default) = parameter.default_value.as_deref() {
        text.push_str(" = ");
        text.push_str(default);
    }
    text.push_str(" · ");
    text.push_str(parameter_flag(parameter));
    div()
        .max_w(relative(1.))
        .whitespace_normal()
        .px(px(tokens::GRID))
        .rounded(px(tokens::GRID))
        .bg(rgba(tokens::HOVER_RGBA))
        .font_family(code_font())
        .text_size(px(tokens::CODE))
        .line_height(px(tokens::CODE_LINE))
        .text_color(rgb(tokens::MUTED))
        .child(text)
        .into_any_element()
}

pub(in crate::app) fn parameter_flag(parameter: &InterfaceParameter) -> &'static str {
    match parameter.kind {
        ParameterKind::Variadic => "可变位置",
        ParameterKind::KeywordVariadic => "可变关键字",
        ParameterKind::KeywordOnly if parameter.required => "仅关键字 · 必填",
        ParameterKind::KeywordOnly => "仅关键字 · 可选",
        ParameterKind::Positional if parameter.required => "必填",
        ParameterKind::Positional => "可选",
    }
}

pub(in crate::app) fn theory_reference_text(reference: &TheoryReference) -> String {
    match reference.anchor.as_deref() {
        Some(anchor) => format!("{}#{}", reference.path, anchor),
        None => reference.path.clone(),
    }
}

pub(in crate::app) fn validation_reference_text(reference: &ValidationReference) -> String {
    match reference.test.as_deref() {
        Some(test) => format!("{}::{}", reference.path, test),
        None => reference.path.clone(),
    }
}

pub(in crate::app) fn algorithm_broken_reference_chip(
    selector: String,
    label: String,
) -> AnyElement {
    div()
        .debug_selector(move || selector.clone())
        .max_w(relative(1.))
        .whitespace_normal()
        .px(px(tokens::GRID))
        .rounded(px(tokens::GRID))
        .bg(rgb(tokens::DANGER).opacity(0.08))
        .font_family(code_font())
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(tokens::DANGER))
        .child(label)
        .into_any_element()
}

/// 详情首页的一行事实：接口数（公开 / 内部）、理论、验证的关联进度。
pub(in crate::app) fn algorithm_fact_line(module: &AlgorithmModule) -> AnyElement {
    let numbers = tokens::tnum(&gpui::FontFeatures::default());
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(2. * tokens::GRID))
        .font_features(numbers)
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(tokens::MUTED))
        .child(format!("{} 个接口", module.interfaces.len()))
        .child("·")
        .child(format!(
            "公开 {} / 内部 {}",
            module.public_interface_count(),
            module.private_interface_count()
        ))
        .child("·")
        .child(format!(
            "理论 {}/{}",
            module.resolved_theory(),
            module.theory.len()
        ))
        .child("·")
        .child(format!(
            "验证 {}/{}",
            module.resolved_validation(),
            module.validation.len()
        ))
        .into_any_element()
}

pub(in crate::app) fn format_bytes(size: u64) -> String {
    if size < 1024 {
        format!("{size} B")
    } else if size < 1024 * 1024 {
        format!("{:.1} KiB", size as f64 / 1024.0)
    } else {
        format!("{:.1} MiB", size as f64 / (1024.0 * 1024.0))
    }
}

pub(in crate::app) struct AlgorithmSearchInputElement {
    pub(in crate::app) app: Entity<HeronApp>,
}

pub(in crate::app) struct AlgorithmSearchInputPrepaint {
    pub(in crate::app) line: ShapedLine,
    pub(in crate::app) selection: Option<PaintQuad>,
    pub(in crate::app) cursor: PaintQuad,
    pub(in crate::app) scroll_x: gpui::Pixels,
}

impl Element for AlgorithmSearchInputElement {
    type RequestLayoutState = ();
    type PrepaintState = AlgorithmSearchInputPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        (
            crate::app::design::layout::single_line_row(window, px(20.), cx),
            (),
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Self::PrepaintState {
        let app = self.app.read(cx);
        let style = window.text_style();
        let text = app.algorithm_ui.query.clone();
        let display_text: SharedString = if text.is_empty() {
            SEARCH_PLACEHOLDER.into()
        } else {
            single_line_display(&text).into()
        };
        let display_color = if text.is_empty() {
            rgb(tokens::DISABLED).into()
        } else {
            style.color
        };
        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: display_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let font_pixels = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_pixels, &[run], None);
        let cursor_index = if text.is_empty() {
            0
        } else {
            clamp_boundary(&text, app.algorithm_ui.cursor)
        };
        let cursor_x = line.x_for_index(cursor_index);
        let max_visible_x = (bounds.size.width - px(12.)).max(px(0.));
        let scroll_x = if cursor_x > max_visible_x {
            cursor_x - max_visible_x
        } else {
            px(0.)
        };
        let visible_cursor_x = (cursor_x - scroll_x).max(px(0.));
        let cursor = fill(
            Bounds::new(
                point(bounds.left() + visible_cursor_x, bounds.top() + px(2.)),
                size(px(1.5), bounds.size.height - px(4.)),
            ),
            rgb(tokens::ACCENT),
        );
        let selection = if text.is_empty() {
            None
        } else {
            app.algorithm_selection_bytes_for(&text)
                .filter(|range| range.end > range.start)
                .and_then(|range| {
                    let start_x = (line.x_for_index(range.start) - scroll_x).max(px(0.));
                    let end_x = (line.x_for_index(range.end) - scroll_x).max(start_x);
                    (end_x > start_x).then(|| {
                        fill(
                            Bounds::from_corners(
                                point(bounds.left() + start_x, bounds.top() + px(2.)),
                                point(bounds.left() + end_x, bounds.bottom() - px(2.)),
                            ),
                            rgb(tokens::ACCENT).opacity(0.2),
                        )
                    })
                })
        };
        AlgorithmSearchInputPrepaint {
            line,
            selection,
            cursor,
            scroll_x,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let focus_handle = self.app.read(cx).algorithm_focus.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.app.clone()),
            cx,
        );
        if let Some(selection) = &prepaint.selection {
            window.paint_quad(selection.clone());
        }
        prepaint
            .line
            .paint(
                point(bounds.left() - prepaint.scroll_x, bounds.top()),
                bounds.size.height,
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            )
            .ok();
        let focused = focus_handle.is_focused(window);
        if focused {
            window.paint_quad(prepaint.cursor.clone());
        }
        let line = prepaint.line.clone();
        self.app.update(cx, |app, _| {
            app.algorithm_ui.last_layout = Some(line);
            app.algorithm_ui.last_bounds = Some(bounds);
            if !focused && app.algorithm_ui.marked_range.is_some() {
                app.algorithm_ui.marked_range = None;
            }
        });
    }
}
