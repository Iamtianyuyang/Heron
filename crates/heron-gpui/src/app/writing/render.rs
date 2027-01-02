use super::element::*;
use super::*;

impl HeronApp {
    pub(in crate::app) fn render_writing(&self, cx: &mut Context<Self>) -> Workspace {
        let ui = &self.writing_ui;
        let dirty = self.writing_has_unsaved_changes();
        let has_document = ui.document.is_some();
        let busy = ui.saving || ui.creating || ui.exporting || ui.reloading;
        let save_enabled = has_document && !ui.saving && !ui.creating && !ui.reloading;
        let create_enabled = !busy;
        let export_enabled = has_document && !busy;
        let reload_enabled = has_document && !ui.reloading && !ui.saving && !ui.creating;
        let save_label = if ui.saving { "保存中…" } else { "保存" };
        let preview_label = if ui.preview_open { "源码" } else { "预览" };
        let reload_label = if ui.reloading {
            "读取中…"
        } else {
            "重新读取"
        };

        let meta_text = match &ui.document {
            Some(document) => {
                let encoding = if document.has_bom {
                    "UTF-8 BOM"
                } else {
                    "UTF-8"
                };
                let line_endings = if document.baseline_text.contains("\r\n") {
                    "CRLF"
                } else {
                    "LF"
                };
                format!(
                    "{} · {encoding} · {line_endings} · {} 字节",
                    document.path, document.bytes
                )
            }
            None if ui.opening_path.is_some() => "正在打开草稿…".to_string(),
            None => "纯 Markdown 草稿 · 正文保存到 theory/*.md".to_string(),
        };

        let heading_row = ui.document.as_ref().map(|document| {
            let heading_cell = div()
                .debug_selector(|| "writing-document-title".to_string())
                .min_w(px(0.))
                .overflow_hidden()
                .whitespace_nowrap()
                .truncate()
                .text_size(px(tokens::TITLE))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(tokens::TEXT))
                .child(document.title.clone());
            let badge = div()
                .debug_selector(|| "writing-dirty-badge".to_string())
                .flex_none()
                .px(px(tokens::GRID))
                .rounded(px(tokens::GRID))
                .text_size(px(tokens::CAPTION));
            div()
                .min_w(px(0.))
                .max_w(relative(0.6))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2. * tokens::GRID))
                .child(heading_cell)
                .child(
                    if dirty {
                        badge
                            .bg(rgba(tokens::WARN_SOFT))
                            .text_color(rgb(tokens::WARN))
                    } else {
                        badge.text_color(rgb(tokens::MUTED))
                    }
                    .child(if dirty { "未保存" } else { "已保存" }),
                )
        });

        let meta_cell = div()
            .min_w(px(0.))
            .overflow_hidden()
            .whitespace_nowrap()
            .truncate()
            .child(meta_text);
        let meta_row = div()
            .debug_selector(|| "writing-document-meta".to_string())
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(tokens::GRID))
            .text_size(px(tokens::CAPTION))
            .text_color(rgb(tokens::MUTED))
            .child(if has_document {
                meta_cell.debug_selector(|| "writing-document-info".to_string())
            } else {
                meta_cell
            });

        let mut actions = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(tokens::GRID))
            .flex_none();
        if ui.reloading {
            actions = actions.child(
                div()
                    .flex_none()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .child("正在读取外部版本…"),
            );
        }
        actions = actions
            .child(header_action(
                preview_label,
                "writing-preview-toggle",
                has_document,
                tokens::TEXT,
                Self::toggle_writing_preview,
                cx,
            ))
            .child(header_action(
                save_label,
                "writing-save",
                save_enabled,
                if save_enabled {
                    tokens::ACCENT
                } else {
                    tokens::DISABLED
                },
                Self::save_writing,
                cx,
            ));

        let header = toolbar()
            .debug_selector(|| "writing-header".to_string())
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(tokens::SECTION_GAP))
                    .children(heading_row)
                    .child(meta_row),
            )
            .child(actions);

        let numerals = self.numerals.features();
        let entries = ui.drafts.clone();
        let draft_count = entries.len();
        let current_path = ui.document.as_ref().map(|document| document.path.clone());
        let focused = ui.draft_list.position(
            entries
                .iter()
                .position(|d| Some(&d.path) == current_path.as_ref()),
            draft_count,
        );
        let preceding = usize::from(ui.drafts_error.is_some());
        let rows = entries
            .into_iter()
            .enumerate()
            .map(|(index, entry)| {
                let active = current_path.as_deref() == Some(entry.path.as_str());
                let click_path = entry.path.clone();
                rail_item(active)
                    .id(("writing-draft-row", index))
                    .role(gpui::Role::Button)
                    .aria_selected(active)
                    .aria_label(format!("{} · {}", entry.title, entry.path))
                    .when(index == focused, |row| {
                        super::super::shell::rail_stop(row, &self.workspace_list_focus)
                    })
                    .debug_selector(move || format!("writing-draft-{index}"))
                    .cursor_pointer()
                    .when(!active, |row| {
                        row.hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.writing_ui.draft_list.reset();
                        this.open_writing_draft(click_path.clone(), window, cx);
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .truncate()
                            .text_size(px(tokens::BODY))
                            .font_weight(if active {
                                gpui::FontWeight::SEMIBOLD
                            } else {
                                gpui::FontWeight::NORMAL
                            })
                            .text_color(rgb(if active { tokens::ACCENT } else { tokens::TEXT }))
                            .child(entry.title),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::MUTED))
                            .font_features(numerals.clone())
                            .child(format!("{} 字节", entry.bytes)),
                    )
            })
            .collect::<Vec<_>>();

        let count_label = if ui.drafts_loading {
            "正在读取…".to_string()
        } else {
            format!("{draft_count} 份")
        };
        let list_header = rail_heading("写作草稿")
            .child(div().font_features(numerals.clone()).child(count_label));

        let create_button = div()
            .id("writing-create")
            .debug_selector(|| "writing-create".to_string())
            .flex_none()
            .w_full()
            .h(px(controls::INPUT_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(tokens::CONTROL_RADIUS))
            .text_size(px(tokens::BODY))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .bg(rgb(if create_enabled {
                tokens::ACCENT
            } else {
                tokens::BG
            }))
            .text_color(rgb(if create_enabled {
                tokens::PANEL
            } else {
                tokens::DISABLED
            }))
            .child(if ui.creating {
                "新建中…"
            } else {
                "新建草稿"
            });
        let create_cell: AnyElement = if create_enabled {
            controls::press_button(
                create_button.cursor_pointer(),
                cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                    cx.stop_propagation();
                    Self::create_writing_draft(this, window, cx);
                }),
            )
            .on_accent()
            .into_any_element()
        } else {
            create_button.into_any_element()
        };

        // 有草稿在编辑时，新建入口留在左栏；空白写作页把同一个入口放进
        // 主画布，避免用户对着没有输入框的大面积空白打字。
        let new_title_input =
            self.render_writing_input(WritingField::NewTitle, "writing-new-title", cx);
        let new_title_error = ui.new_title_error.as_ref().map(|error| {
            div()
                .debug_selector(|| "writing-new-error".to_string())
                .w_full()
                .whitespace_normal()
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(tokens::DANGER))
                .child(error.clone())
        });
        let mut rail_new_area: Option<AnyElement> = None;
        let mut start_panel: Option<AnyElement> = None;
        if has_document {
            rail_new_area = Some(
                div()
                    .flex_none()
                    .w_full()
                    .px(px(tokens::SECTION_GAP))
                    .pb(px(tokens::PAGE_PAD))
                    .flex()
                    .flex_col()
                    .gap(px(2. * tokens::GRID))
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .child(new_title_input)
                    .child(create_cell)
                    .children(new_title_error)
                    .into_any_element(),
            );
        } else {
            start_panel = Some(
                div()
                    .id("writing-start")
                    .debug_selector(|| "writing-empty".to_string())
                    .flex_1()
                    .min_w(px(0.))
                    .min_h(px(0.))
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .p(px(tokens::PAGE_PAD))
                    .bg(rgb(tokens::PANEL))
                    .on_click(
                        cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                            this.focus_writing_field(WritingField::NewTitle, window, cx);
                        }),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w_full()
                            .min_w(px(0.))
                            .max_w(px(440.))
                            .flex()
                            .flex_col()
                            .gap(px(2. * tokens::GRID))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(3. * tokens::GRID))
                                    .child(div().flex_none().child(
                                        super::super::design::icons::Icon::Write
                                            .draw(20., tokens::MUTED),
                                    ))
                                    .child(
                                        div()
                                            .min_w(px(0.))
                                            .text_size(px(tokens::TITLE))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(rgb(tokens::TEXT))
                                            .child(if draft_count == 0 {
                                                "开始一篇草稿"
                                            } else {
                                                "新建一篇草稿"
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .debug_selector(|| {
                                        if draft_count == 0 {
                                            "writing-drafts-empty".to_string()
                                        } else {
                                            "writing-drafts-present".to_string()
                                        }
                                    })
                                    .text_size(px(tokens::BODY))
                                    .text_color(rgb(tokens::MUTED))
                                    .line_height(px(22.))
                                    .whitespace_normal()
                                    .child(if draft_count == 0 {
                                        "在下面输入标题后按 Enter；草稿会作为 Markdown 保存到 theory 目录。"
                                    } else {
                                        "在下面输入标题后按 Enter 新建；也可以从左侧选择已有草稿继续编辑。"
                                    }),
                            )
                            .child(new_title_input)
                            .child(create_cell)
                            .children(new_title_error),
                    )
                    .into_any_element(),
            );
        }

        let drafts_list = div()
            .id("writing-drafts-list-scroll")
            .track_scroll(&ui.draft_list.scroll)
            .on_key_down(cx.listener(move |this, event, _, cx| {
                this.writing_ui
                    .draft_list
                    .navigate(event, focused, draft_count, preceding, cx);
            }))
            .debug_selector(|| "writing-drafts-list".to_string())
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .when(ui.drafts_error.is_some(), |this| {
                this.child(
                    div()
                        .debug_selector(|| "writing-drafts-error".to_string())
                        .px(px(2. * tokens::GRID))
                        .py(px(2. * tokens::GRID))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::DANGER))
                        .child(ui.drafts_error.clone().unwrap_or_default()),
                )
            })
            .when(
                ui.drafts_loading && draft_count == 0 && ui.drafts_error.is_none(),
                |list| {
                    list.child(controls::loading_rows(
                        "writing-drafts-loading",
                        "正在读取草稿…",
                    ))
                },
            )
            .children(rows)
            .when(ui.drafts_truncated, |this| {
                this.child(
                    div()
                        .px(px(2. * tokens::GRID))
                        .py(px(2. * tokens::GRID))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::WARN))
                        .child("草稿过多，列表已截断"),
                )
            });

        let draft_pane = rail()
            .debug_selector(|| "writing-drafts-pane".to_string())
            .child(list_header)
            .children(rail_new_area)
            .child(drafts_list);

        let mut banners: Vec<AnyElement> = Vec::new();
        if let Some(path) = &ui.opening_path {
            banners.push(
                div()
                    .debug_selector(|| "writing-opening".to_string())
                    .flex_none()
                    .w_full()
                    .px(px(3. * tokens::GRID))
                    .py(px(tokens::GRID))
                    .bg(rgb(tokens::ACCENT_SOFT))
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::ACCENT))
                    .child(format!("正在打开 {path}…"))
                    .into_any_element(),
            );
        }
        if let Some(error) = &ui.error {
            let error_selector = if error == DRAFT_CONFLICT_MESSAGE {
                "writing-conflict"
            } else {
                "writing-error"
            };
            let mut banner = div()
                .debug_selector(move || error_selector.to_string())
                .flex_none()
                .w_full()
                .px(px(3. * tokens::GRID))
                .py(px(tokens::GRID))
                .bg(rgb(tokens::DANGER).opacity(0.08))
                .border_b_1()
                .border_color(rgba(tokens::BORDER_RGBA))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2. * tokens::GRID))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::DANGER))
                        .child(error.clone()),
                );
            if has_document {
                banner = banner.child(header_action(
                    reload_label,
                    "writing-reload-external",
                    reload_enabled,
                    if reload_enabled {
                        tokens::TEXT
                    } else {
                        tokens::DISABLED
                    },
                    Self::reload_writing_from_disk,
                    cx,
                ));
            }
            banners.push(banner.into_any_element());
        }

        let document_panel: AnyElement =
            if let Some(start_panel) = start_panel {
                start_panel
            } else {
                let content: AnyElement = if ui.preview_open {
                    self.render_writing_preview()
                } else if self.editing && self.editor.is_some() {
                    self.render_writing_editor(cx)
                } else {
                    div()
                        .debug_selector(|| "writing-empty".to_string())
                        .flex_1()
                        .min_h(px(0.))
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::MUTED))
                        .child("正在准备编辑器…")
                        .into_any_element()
                };

                let panel = div()
                    .flex_1()
                    .min_w(px(0.))
                    .min_h(px(0.))
                    .w_full()
                    .flex()
                    .flex_col()
                    .bg(rgb(tokens::PANEL));

                let mut strip =
                    div()
                        .debug_selector(|| "writing-export-panel".to_string())
                        .flex_none()
                        .w_full()
                        .px(px(3. * tokens::GRID))
                        .min_h(px(tokens::BAR))
                        .py(px(tokens::GRID))
                        .justify_center()
                        .flex()
                        .flex_col()
                        .gap(px(tokens::GRID))
                        .bg(rgb(tokens::PANEL))
                        .border_t_1()
                        .border_color(rgba(tokens::BORDER_RGBA))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(2. * tokens::GRID))
                                .child(div().flex_1().min_w(px(0.)).child(
                                    self.render_writing_input(
                                        WritingField::ExportTitle,
                                        "writing-export-title",
                                        cx,
                                    ),
                                ))
                                .child(header_action(
                                    if ui.exporting {
                                        "导出中…"
                                    } else {
                                        "导出 Markdown"
                                    },
                                    "writing-export",
                                    export_enabled,
                                    if export_enabled {
                                        tokens::TEXT
                                    } else {
                                        tokens::DISABLED
                                    },
                                    Self::export_writing_draft,
                                    cx,
                                )),
                        );
                if let Some(error) = &ui.export_error {
                    strip = strip.child(
                        div()
                            .debug_selector(|| "writing-export-error".to_string())
                            .w_full()
                            .whitespace_normal()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::DANGER))
                            .child(error.clone()),
                    );
                } else if let Some(notice) = &ui.export_notice {
                    strip = strip.child(
                        div()
                            .debug_selector(|| "writing-export-notice".to_string())
                            .w_full()
                            .whitespace_normal()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::OK))
                            .child(notice.clone()),
                    );
                }
                panel.child(content).child(strip).into_any_element()
            };

        let page = Workspace::new(document_panel)
            .selector("writing-panel")
            .rail(draft_pane);
        if !has_document && banners.is_empty() {
            return page;
        }
        let tools = div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .when(has_document, |row| row.child(header))
            .when(!banners.is_empty(), |panel| {
                panel.child(
                    div()
                        .id("writing-notices")
                        .flex_none()
                        .max_h(px(tokens::ROW * 3.))
                        .overflow_y_scroll()
                        .children(banners),
                )
            });
        page.tools(tools)
    }

    pub(in crate::app) fn render_writing_input(
        &self,
        field: WritingField,
        selector: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.writing_ui.active_field == Some(field);
        let value = self
            .writing_field_text(field)
            .unwrap_or_default()
            .to_string();
        let listener = cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.focus_writing_field(field, window, cx);
        });
        let mut input = controls::input(selector, active)
            .aria_label(writing_field_placeholder(field))
            .track_focus(self.field_focus(field))
            .tab_stop(true)
            .on_mouse_down(MouseButton::Left, listener);
        if active {
            input = input
                .on_key_down(cx.listener(Self::on_writing_field_key_down))
                .child(WritingInputElement {
                    app: cx.entity(),
                    field,
                });
        } else if value.is_empty() {
            input = input.child(controls::placeholder(writing_field_placeholder(field)));
        } else {
            input = input.child(controls::value(value));
        }
        input.into_any_element()
    }

    pub(in crate::app) fn render_writing_editor(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(editor) = self.editor.as_ref() else {
            return div().into_any_element();
        };
        let line_count = editor.len_lines().max(1);
        let scroll_entity = cx.entity();
        div()
            .debug_selector(|| "writing-editor".to_string())
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_col()
            .bg(rgb(tokens::PANEL))
            .child(
                div()
                    .id("writing-editor-scroll")
                    .debug_selector(|| "writing-editor-scroll".to_string())
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .track_focus(&self.editor_focus)
                    .track_scroll(&self.editor_scroll)
                    .overflow_y_scroll()
                    .cursor(CursorStyle::IBeam)
                    .font_family(code_font())
                    .text_size(px(tokens::CODE))
                    .text_color(rgb(tokens::TEXT))
                    .line_height(px(tokens::CODE_LINE))
                    .on_key_down(cx.listener(Self::on_editor_key_down))
                    .on_scroll(move |_, _, app| {
                        scroll_entity.update(app, |this, cx| {
                            this.editor_scroll_offset = -this.editor_scroll.offset().y;
                            cx.notify();
                        });
                    })
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_editor_mouse_down))
                    .on_mouse_move(cx.listener(Self::on_editor_mouse_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::on_editor_mouse_up))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_editor_mouse_up))
                    .child(EditorTextElement {
                        app: cx.entity(),
                        line_count,
                    }),
            )
            .into_any_element()
    }

    pub(in crate::app) fn render_writing_preview(&self) -> AnyElement {
        if let Some(error) = &self.writing_ui.preview_error {
            return div()
                .debug_selector(|| "writing-preview-error".to_string())
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .p_5()
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(tokens::DANGER))
                .child(error.clone())
                .into_any_element();
        }
        let list_state = self.writing_preview_list.clone();
        let Some(model) = self
            .writing_ui
            .preview_model
            .as_ref()
            .filter(|model| !model.blocks().is_empty())
            .map(Arc::clone)
        else {
            return div()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .child(controls::empty_state(
                    "writing-preview",
                    "还没有正文",
                    Some("切换到源码，输入正文后再预览。"),
                ))
                .into_any_element();
        };
        let items = list(list_state, move |index, window, _cx| {
            let Some(block) = model.blocks().get(index) else {
                return div().into_any_element();
            };
            crate::markdown_view::render_block(block, index, false, window)
        });
        div()
            .debug_selector(|| "writing-preview".to_string())
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_hidden()
            .bg(rgb(tokens::PANEL))
            .child(items.size_full())
            .into_any_element()
    }
}
