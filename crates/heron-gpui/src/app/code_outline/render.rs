use super::widgets::*;
use super::*;

impl HeronApp {
    pub(in crate::app) fn move_outline_cursor(
        &mut self,
        target: usize,
        extend_selection: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.code_outline.filter_active {
            return;
        }
        let text = self.code_outline.filter.clone();
        let target = clamp_boundary(&text, target);
        if extend_selection {
            if self.code_outline.anchor.is_none() {
                self.code_outline.anchor = Some(clamp_boundary(&text, self.code_outline.cursor));
            }
        } else {
            self.code_outline.anchor = None;
        }
        self.code_outline.cursor = target;
        self.code_outline.marked_range = None;
        window.notify_text_selection_changed(&self.outline_focus);
        cx.notify();
    }

    pub(in crate::app) fn outline_text_for_range(
        &self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
    ) -> Option<String> {
        if !self.code_outline.filter_active {
            return None;
        }
        let text = &self.code_outline.filter;
        let start = clamp_boundary(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_boundary(text, offset_from_utf16(text, range_utf16.end)).max(start);
        actual_range.replace(offset_to_utf16(text, start)..offset_to_utf16(text, end));
        text.get(start..end).map(str::to_string)
    }

    pub(in crate::app) fn outline_selection_for_input(&self) -> Option<UTF16Selection> {
        if !self.code_outline.filter_active {
            return None;
        }
        let text = &self.code_outline.filter;
        let cursor = clamp_boundary(text, self.code_outline.cursor);
        let anchor = self
            .code_outline
            .anchor
            .map(|anchor| clamp_boundary(text, anchor))
            .unwrap_or(cursor);
        let (start, end, reversed) = if anchor <= cursor {
            (anchor, cursor, false)
        } else {
            (cursor, anchor, true)
        };
        Some(UTF16Selection {
            range: offset_to_utf16(text, start)..offset_to_utf16(text, end),
            reversed,
        })
    }

    pub(in crate::app) fn outline_marked_text_range(&self) -> Option<Range<usize>> {
        if !self.code_outline.filter_active {
            return None;
        }
        let text = &self.code_outline.filter;
        self.code_outline.marked_range.as_ref().map(|range| {
            let start = clamp_boundary(text, range.start);
            let end = clamp_boundary(text, range.end).max(start);
            offset_to_utf16(text, start)..offset_to_utf16(text, end)
        })
    }

    pub(in crate::app) fn outline_unmark_text(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.code_outline.marked_range.take().is_some() {
            window.notify_text_input_changed(&self.outline_focus);
            cx.notify();
        }
    }

    pub(in crate::app) fn outline_replace_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.code_outline.filter_active {
            return;
        }
        let text = self.code_outline.filter.clone();
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.code_outline.marked_range.take() {
            (
                clamp_boundary(&text, marked.start),
                clamp_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.outline_selection_bytes_for(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_boundary(&text, self.code_outline.cursor);
            (cursor, cursor)
        };
        self.replace_outline_filter_range(start, end.max(start), new_text, window, cx);
    }

    pub(in crate::app) fn outline_replace_and_mark_input_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.code_outline.filter_active {
            return;
        }
        let text = self.code_outline.filter.clone();
        let (start, end) = if let Some(range) = range_utf16 {
            (
                clamp_boundary(&text, offset_from_utf16(&text, range.start)),
                clamp_boundary(&text, offset_from_utf16(&text, range.end)),
            )
        } else if let Some(marked) = self.code_outline.marked_range.take() {
            (
                clamp_boundary(&text, marked.start),
                clamp_boundary(&text, marked.end),
            )
        } else if let Some(selection) = self.outline_selection_bytes_for(&text) {
            (selection.start, selection.end)
        } else {
            let cursor = clamp_boundary(&text, self.code_outline.cursor);
            (cursor, cursor)
        };
        let sanitized = sanitize_single_line(new_text);
        self.replace_outline_filter_range(start, end.max(start), &sanitized, window, cx);
        if !sanitized.is_empty() {
            self.code_outline.marked_range = Some(start..start + sanitized.len());
            if let Some(selected) = new_selected_range_utf16 {
                let relative_start = offset_from_utf16(&sanitized, selected.start);
                let relative_end = offset_from_utf16(&sanitized, selected.end).max(relative_start);
                self.code_outline.anchor = Some(start + relative_start);
                self.code_outline.cursor = start + relative_end;
            }
            window.notify_text_input_changed(&self.outline_focus);
            window.notify_text_selection_changed(&self.outline_focus);
            cx.notify();
        }
    }

    pub(in crate::app) fn outline_bounds_for_range(
        &self,
        range_utf16: Range<usize>,
        bounds: Bounds<gpui::Pixels>,
    ) -> Option<Bounds<gpui::Pixels>> {
        if !self.code_outline.filter_active {
            return None;
        }
        let text = &self.code_outline.filter;
        let line = self.code_outline.last_layout.as_ref()?;
        let display = single_line_display(text);
        if line.text.as_ref() != display.as_str() {
            return None;
        }
        let start = clamp_boundary(text, offset_from_utf16(text, range_utf16.start));
        let end = clamp_boundary(text, offset_from_utf16(text, range_utf16.end));
        Some(Bounds::from_corners(
            point(bounds.left() + line.x_for_index(start), bounds.top()),
            point(bounds.left() + line.x_for_index(end), bounds.bottom()),
        ))
    }

    pub(in crate::app) fn outline_character_index_for_point(
        &self,
        point: gpui::Point<gpui::Pixels>,
    ) -> Option<usize> {
        if !self.code_outline.filter_active {
            return None;
        }
        let text = &self.code_outline.filter;
        let line = self.code_outline.last_layout.as_ref()?;
        let bounds = self.code_outline.last_bounds?;
        let point = bounds.localize(&point)?;
        let display = single_line_display(text);
        if line.text.as_ref() != display.as_str() {
            return None;
        }
        let utf8_index = clamp_boundary(text, line.closest_index_for_x(point.x));
        Some(offset_to_utf16(text, utf8_index))
    }

    pub(in crate::app) fn outline_text_length_utf16(&self) -> usize {
        if !self.code_outline.filter_active {
            return 0;
        }
        self.code_outline.filter.encode_utf16().count()
    }

    pub(in crate::app) fn outline_set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.code_outline.filter_active {
            return;
        }
        let text = self.code_outline.filter.clone();
        let start = clamp_boundary(&text, offset_from_utf16(&text, range_utf16.start));
        let end = clamp_boundary(&text, offset_from_utf16(&text, range_utf16.end));
        self.code_outline.cursor = end;
        self.code_outline.anchor = (start != end).then_some(start);
        window.notify_text_selection_changed(&self.outline_focus);
        cx.notify();
    }

    pub(in crate::app) fn outline_accepts_text_input(&self) -> bool {
        self.code_outline.filter_active
    }

    pub(in crate::app) fn on_outline_filter_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.code_outline.filter_active || self.code_outline.marked_range.is_some() {
            return;
        }
        let key = event.keystroke.key.to_ascii_lowercase();
        let modifiers = event.keystroke.modifiers;
        let secondary = if cx.platform_info().is_mac() {
            modifiers.platform
        } else {
            modifiers.control
        };
        if secondary && key == "a" {
            self.code_outline.anchor = Some(0);
            self.code_outline.cursor = self.code_outline.filter.len();
            self.code_outline.marked_range = None;
            window.notify_text_selection_changed(&self.outline_focus);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if secondary && matches!(key.as_str(), "c" | "x" | "v") {
            let text = self.code_outline.filter.clone();
            let selection = self.outline_selection_bytes_for(&text);
            match key.as_str() {
                "c" => {
                    if let Some(range) = selection {
                        if let Some(selected) = text.get(range) {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                selected.to_string(),
                            ));
                        }
                    }
                }
                "x" => {
                    if let Some(range) = selection {
                        self.replace_outline_filter_range(range.start, range.end, "", window, cx);
                    }
                }
                "v" => {
                    if let Some(pasted) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        let (start, end) = selection.map_or_else(
                            || {
                                let cursor = clamp_boundary(&text, self.code_outline.cursor);
                                (cursor, cursor)
                            },
                            |range| (range.start, range.end),
                        );
                        self.replace_outline_filter_range(start, end, &pasted, window, cx);
                    }
                }
                _ => {}
            }
            cx.stop_propagation();
            return;
        }
        if modifiers.platform {
            return;
        }
        let text = self.code_outline.filter.clone();
        let cursor = clamp_boundary(&text, self.code_outline.cursor);
        let selection = self.outline_selection_bytes_for(&text);
        let extend = modifiers.shift;
        match key.as_str() {
            "escape" => {
                self.code_outline.clear_input_focus();
                window.focus(&self.root_focus, cx);
                cx.notify();
            }
            "left" => {
                let target = selection.map_or_else(
                    || previous_char_boundary(&text, cursor),
                    |range| range.start,
                );
                self.move_outline_cursor(target, extend, window, cx);
            }
            "right" => {
                let target =
                    selection.map_or_else(|| next_char_boundary(&text, cursor), |range| range.end);
                self.move_outline_cursor(target, extend, window, cx);
            }
            "home" => self.move_outline_cursor(0, extend, window, cx),
            "end" => self.move_outline_cursor(text.len(), extend, window, cx),
            "backspace" => {
                if let Some(range) = selection {
                    self.replace_outline_filter_range(range.start, range.end, "", window, cx);
                } else if cursor > 0 {
                    let previous = previous_char_boundary(&text, cursor);
                    self.replace_outline_filter_range(previous, cursor, "", window, cx);
                }
            }
            "delete" => {
                if let Some(range) = selection {
                    self.replace_outline_filter_range(range.start, range.end, "", window, cx);
                } else if cursor < text.len() {
                    let next = next_char_boundary(&text, cursor);
                    self.replace_outline_filter_range(cursor, next, "", window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(in crate::app) fn render_code_outline(&self, cx: &mut Context<Self>) -> AnyElement {
        let source_path = self.code_outline.source_path.clone();
        let provider = self.code_outline.provider();
        let report = self.code_outline.effective_report();
        let symbol_count = report.map(|report| report.symbols.len()).unwrap_or(0);
        let language_label = source_path
            .as_deref()
            .map(|path| {
                code_language_label(
                    path,
                    report
                        .map(|report| report.language)
                        .unwrap_or(CodeSymbolLanguage::Plain),
                )
            })
            .unwrap_or_else(|| "通用".to_string());
        // 索引还在进行时不能同时说“0 个声明”和“暂不生成结构树”。
        let count_label = if provider == OutlineProvider::Loading {
            "索引中…".to_string()
        } else {
            format!("{symbol_count} 个声明")
        };
        let language_label = if provider == OutlineProvider::Loading {
            "项目索引".to_string()
        } else {
            language_label
        };
        let file_name = source_path
            .as_deref()
            .and_then(|path| path.rsplit(['/', '\\']).next())
            .unwrap_or("")
            .to_string();
        let mut panel = div()
            .id("outline-panel")
            .debug_selector(|| "outline-panel".to_string())
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_col()
            .bg(rgb(tokens::SIDEBAR))
            .child(
                div()
                    .flex_none()
                    .h(px(tokens::BAR))
                    .px(px(tokens::SECTION_GAP))
                    .flex()
                    .items_center()
                    .text_size(px(tokens::TITLE))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(TEXT))
                    .child("代码结构"),
            );

        let Some(source_path) = source_path else {
            return panel
                .child(outline_empty_state(
                    "outline-empty",
                    "打开一个源码文件",
                    Some("这里会列出它的类、函数、方法，以及各自所在的行号。"),
                ))
                .into_any_element();
        };

        let provider_color = if provider == OutlineProvider::Memory {
            ACCENT
        } else {
            MUTED
        };
        let provider_text = self.code_outline.provider_text();
        let provider_tip = self.code_outline.error.as_ref().map_or_else(
            || provider_text.to_string(),
            |message| format!("{provider_text} · {message}"),
        );
        let filter_active = self.code_outline.filter_active;
        panel = panel.child(
            div()
                .id("outline-header")
                .debug_selector(|| "outline-header".to_string())
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(7.))
                .px(px(10.))
                .pt(px(tokens::GRID))
                .pb(px(8.))
                .border_b_1()
                .border_color(rgba(tokens::BORDER_RGBA))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_baseline()
                        .gap(px(7.))
                        .min_w(px(0.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .truncate()
                                .text_size(px(tokens::CAPTION))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(TEXT))
                                .child(file_name),
                        )
                        .child(
                            div()
                                .flex_none()
                                .font_family(code_font())
                                .text_size(px(tokens::CAPTION))
                                .text_color(rgb(MUTED))
                                .child(format!("{language_label} · {count_label}")),
                        ),
                )
                .child(
                    div()
                        .id("outline-provider")
                        .debug_selector(|| "outline-provider".to_string())
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .truncate()
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(provider_color))
                        .tooltip(move |_, cx| {
                            cx.new(|_| super::super::sidebar::NavigationTip(provider_tip.clone()))
                                .into()
                        })
                        .child(match provider {
                            OutlineProvider::Memory => "项目索引",
                            OutlineProvider::Loading => "正在索引项目…",
                            OutlineProvider::Unavailable | OutlineProvider::Error => {
                                "本地解析 · 项目索引不可用"
                            }
                            OutlineProvider::Local => provider_text,
                        }),
                )
                .child(
                    div()
                        .id("outline-filter")
                        .debug_selector(|| "outline-filter".to_string())
                        .track_focus(&self.outline_focus)
                        .on_key_down(cx.listener(Self::on_outline_filter_key_down))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.focus_outline_filter(window, cx);
                            }),
                        )
                        .h(px(tokens::ROW))
                        .px_2()
                        .flex()
                        .items_center()
                        .rounded_md()
                        .border_1()
                        .border_color(if filter_active {
                            rgb(ACCENT)
                        } else {
                            rgba(tokens::BORDER_RGBA)
                        })
                        .bg(rgb(if filter_active {
                            tokens::CURRENT_LINE
                        } else {
                            PANEL
                        }))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(TEXT))
                        .cursor(CursorStyle::IBeam)
                        .child(OutlineFilterInputElement { app: cx.entity() }),
                ),
        );

        let Some(report) = report else {
            panel = panel.child(outline_empty_state(
                "outline-empty",
                "没有找到函数或类声明",
                Some("文件可能只有数据、类型别名或很短的脚本。"),
            ));
            return panel.into_any_element();
        };

        if report.symbols.is_empty() {
            let plain = report.language == CodeSymbolLanguage::Plain;
            let (title, detail) = outline_empty_copy(provider, plain);
            panel = panel.child(outline_empty_state("outline-empty", title, Some(detail)));
        } else if self.code_outline.visible_symbols.is_empty() {
            let title = format!("没有匹配“{}”的声明", self.code_outline.filter.trim());
            panel = panel.child(outline_empty_state("outline-empty", &title, None));
        } else {
            let count = self.code_outline.visible_symbols.len();
            let processor = cx.processor(|this, range: Range<usize>, _window, cx| {
                let mut items: Vec<AnyElement> = Vec::new();
                let active_line = this
                    .reading_pair
                    .as_ref()
                    .and_then(|_| this.editor_cursor_position())
                    .map(|cursor| cursor.line as u32 + 1)
                    .or_else(|| this.document.as_ref().map(|document| document.line))
                    .unwrap_or(0);
                let active_id = this
                    .code_outline
                    .active_symbol_id(active_line)
                    .map(str::to_string);
                for index in range {
                    let Some(symbol) = this.code_outline.visible_symbols.get(index).cloned() else {
                        continue;
                    };
                    let active = active_id.as_deref() == Some(symbol.id.as_str());
                    let selected_row = this.code_outline.selected_row == Some(index);
                    let line = symbol.line;
                    let listener = cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                        this.code_outline.selected_row = None;
                        this.activate_outline_symbol(line, window, cx);
                    });
                    let context_line = line;
                    let context_name = symbol.name.clone();
                    let glyph = symbol_visuals(symbol.kind);
                    let mut row = div()
                        .id(("outline-row", index))
                        .debug_selector(move || format!("outline-row-{index}"))
                        .role(gpui::Role::Button)
                        .aria_label(symbol.name.clone())
                        .aria_selected(active || selected_row)
                        .h(px(tokens::ROW))
                        .w_full()
                        .pl(px(9. + symbol.depth as f32 * 14.))
                        .pr(px(7.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.))
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .cursor(CursorStyle::PointingHand)
                        .bg(rgb(if active || selected_row {
                            ACCENT_SOFT
                        } else {
                            tokens::SIDEBAR
                        }))
                        .when(!active && !selected_row, |row| {
                            row.hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                        })
                        .child(
                            div()
                                .w(px(17.))
                                .h(px(17.))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .bg(rgb(if active || selected_row {
                                    PANEL
                                } else {
                                    tokens::BG
                                }))
                                .font_family(code_font())
                                .text_size(px(tokens::CAPTION))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(if active || selected_row {
                                    ACCENT
                                } else {
                                    MUTED
                                }))
                                .child(glyph),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .truncate()
                                .font_family(code_font())
                                .text_size(px(this.nav_font))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(if active || selected_row { ACCENT } else { TEXT }))
                                .child(symbol.name),
                        )
                        .child(
                            div()
                                .flex_none()
                                .min_w(px(24.))
                                .text_right()
                                .font_family(code_font())
                                .text_size(px((this.nav_font - 1.).max(11.)))
                                .text_color(rgb(if active { ACCENT } else { MUTED }))
                                .child(format!("L{}", symbol.line)),
                        );
                    row = row.on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            let valid = this.code_outline.visible_symbols.get(index).is_some_and(
                                |symbol| symbol.line == context_line && symbol.name == context_name,
                            );
                            if !valid {
                                return;
                            }
                            window.prevent_default();
                            cx.stop_propagation();
                            this.code_outline.selected_row = Some(index);
                            if this.code_outline.row_focus.is_none() {
                                this.code_outline.row_focus =
                                    Some(cx.focus_handle().tab_stop(true));
                            }
                            let focus = this
                                .code_outline
                                .row_focus
                                .as_ref()
                                .expect("selected outline row has focus")
                                .clone();
                            let expected_name = context_name.clone();
                            let copy_name = context_name.clone();
                            let items = vec![
                                crate::app::sidebar::ContextMenuItem::action(
                                    "跳转到此声明",
                                    move |app, window, cx| {
                                        let valid = app
                                            .code_outline
                                            .visible_symbols
                                            .get(index)
                                            .is_some_and(|symbol| {
                                                symbol.line == context_line
                                                    && symbol.name == expected_name
                                            });
                                        if valid {
                                            app.code_outline.selected_row = None;
                                            app.activate_outline_symbol(context_line, window, cx);
                                        }
                                    },
                                ),
                                crate::app::sidebar::ContextMenuItem::action(
                                    "复制名称",
                                    move |app, _, cx| {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            copy_name.clone(),
                                        ));
                                        app.status = super::super::Status {
                                            tone: super::super::Tone::Success,
                                            message: format!("已复制声明名称 · {copy_name}"),
                                        };
                                        cx.notify();
                                    },
                                ),
                            ];
                            this.open_sidebar_context_menu(
                                event.position,
                                focus,
                                items,
                                window,
                                cx,
                            );
                        }),
                    );
                    let mut action = crate::app::design::controls::press_button(row, listener);
                    if selected_row {
                        if let Some(focus) = this.code_outline.row_focus.clone() {
                            action = action
                                .with_focus_handle(focus)
                                .with_press_key(("outline-row-press", index).into());
                        }
                    }
                    items.push(action.into_any_element());
                }
                items
            });
            panel = panel.child(
                div()
                    .id("outline-list")
                    .debug_selector(|| "outline-list".to_string())
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .px(px(6.))
                    .pt(px(5.))
                    .pb(px(12.))
                    .child(uniform_list("outline-rows", count, processor).size_full()),
            );
            if report.truncated {
                panel = panel.child(
                    div()
                        .id("outline-note")
                        .debug_selector(|| "outline-note".to_string())
                        .flex_none()
                        .px(px(9.))
                        .pb(px(8.))
                        .font_family(code_font())
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(MUTED))
                        .child("文件声明超过 3000 个，仅列出前面的声明。"),
                );
            }
        }
        let _ = source_path;
        panel.into_any_element()
    }
}

fn outline_empty_copy(provider: OutlineProvider, plain: bool) -> (&'static str, &'static str) {
    if provider == OutlineProvider::Loading {
        return (
            "正在索引项目…",
            "索引完成后在这里显示代码结构；现在可以直接查看文件。",
        );
    }
    if provider != OutlineProvider::Memory && plain {
        return match provider {
            OutlineProvider::Unavailable | OutlineProvider::Error => (
                "这个文件类型暂不生成结构树",
                "此文件需要 codebase-memory-mcp。请检查安装或将鼠标悬停在索引状态上查看详情。",
            ),
            _ => (
                "这个文件类型暂不生成结构树",
                "支持 Python、TypeScript / JavaScript、Rust 和 Go。文件仍可正常查看。",
            ),
        };
    }
    if provider == OutlineProvider::Memory {
        (
            "没有找到函数或类声明",
            "codebase-memory-mcp 已索引该文件，可能只有数据、类型别名或很短的脚本。",
        )
    } else {
        (
            "没有找到函数或类声明",
            "文件可能只有数据、类型别名或很短的脚本。",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading_never_claims_the_file_type_is_unsupported() {
        let (title, detail) = outline_empty_copy(OutlineProvider::Loading, true);
        assert_eq!(title, "正在索引项目…");
        assert!(detail.contains("索引完成后"));
        assert!(!title.contains("暂不生成"));
        let (title, _) = outline_empty_copy(OutlineProvider::Unavailable, true);
        assert_eq!(title, "这个文件类型暂不生成结构树");
    }
}
