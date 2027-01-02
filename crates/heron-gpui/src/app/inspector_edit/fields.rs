use super::button::*;
use super::*;

impl HeronApp {
    pub(in crate::app) fn inspector_field_box(
        &self,
        caption: &'static str,
        field: InspectorField,
        value: &str,
        placeholder: &'static str,
        selector: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self
            .inspector_edit
            .as_ref()
            .is_some_and(|edit| edit.field() == field);
        let listener = cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.focus_inspector_field(field, window, cx);
        });
        let mut input = div()
            .id(selector)
            .debug_selector(move || selector.to_string())
            .h(px(tokens::ROW))
            .w_full()
            .px_2()
            .flex()
            .items_center()
            .rounded_md()
            .border_1()
            .border_color(if active {
                rgb(ACCENT)
            } else {
                rgba(tokens::BORDER_RGBA)
            })
            .bg(rgb(if active { tokens::CURRENT_LINE } else { PANEL }))
            .text_size(px(tokens::BODY))
            .text_color(rgb(TEXT))
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(MouseButton::Left, listener);
        if active {
            input = input
                .track_focus(&self.inspector_focus)
                .on_key_down(cx.listener(Self::on_inspector_key_down))
                .child(InspectorInputElement {
                    app: cx.entity(),
                    field,
                });
        } else if value.is_empty() {
            input = input.child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(FAINT))
                    .child(placeholder),
            );
        } else {
            let display = single_line_display(value);
            input = input.child(
                div()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .truncate()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(TEXT))
                    .child(display),
            );
        }
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(MUTED))
                    .child(caption),
            )
            .child(input)
            .into_any_element()
    }

    pub(in crate::app) fn render_region_edit(
        &self,
        region: &Region,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(InspectorEdit::Region {
            label,
            summary,
            kind,
            color,
            error,
            ..
        }) = self
            .inspector_edit
            .as_ref()
            .filter(|edit| matches!(edit, InspectorEdit::Region { region_id, .. } if region_id == &region.id))
        else {
            return div().into_any_element();
        };
        let label = label.clone();
        let summary = summary.clone();
        let kind = *kind;
        let color = *color;
        let error = error.clone();
        let active_tone = color.unwrap_or(0) as usize % PALETTE.len();

        let label_box = self.inspector_field_box(
            "名称",
            InspectorField::RegionLabel,
            &label,
            "例如：前向过程",
            "region-edit-label",
            cx,
        );
        let summary_box = self.inspector_field_box(
            "摘要",
            InspectorField::RegionSummary,
            &summary,
            "这一段在原理中起什么作用（可选）",
            "region-edit-summary",
            cx,
        );
        let kind_chips = REGION_KINDS.iter().map(|&(index, ref option)| {
            let selected = kind == *option;
            div()
                .id(("region-kind", index))
                .debug_selector(move || format!("region-kind-{index}"))
                .px(px(6.))
                .py(px(2.))
                .rounded_sm()
                .border_1()
                .border_color(if selected {
                    rgb(ACCENT)
                } else {
                    rgba(tokens::BORDER_RGBA)
                })
                .bg(rgb(if selected { ACCENT_SOFT } else { PANEL }))
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(if selected { ACCENT } else { MUTED }))
                .cursor_pointer()
                .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.set_inspector_region_kind(*option, cx);
                }))
                .child(kind_label(*option))
                .into_any_element()
        });
        let color_chips = PALETTE.iter().enumerate().map(|(index, tone)| {
            let selected = index == active_tone;
            div()
                .id(("region-color", index))
                .debug_selector(move || format!("region-color-{index}"))
                .w(px(18.))
                .h(px(18.))
                .rounded_full()
                .border_1()
                .border_color(rgb(if selected { TEXT } else { *tone }))
                .bg(rgb(*tone))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.set_inspector_region_color(index as u8, cx);
                }))
                .into_any_element()
        });

        div()
            .flex_none()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .border_b_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(tokens::TITLE))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(TEXT))
                            .child("编辑区域"),
                    )
                    .child(
                        div()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(FAINT))
                            .child("Ctrl+S 保存 · Esc 取消"),
                    ),
            )
            .child(label_box)
            .child(summary_box)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(MUTED))
                            .child("类型"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap_1()
                            .children(kind_chips),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(MUTED))
                            .child("颜色"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .children(color_chips),
                    ),
            )
            .when(error.is_some(), |this| {
                this.child(
                    div()
                        .debug_selector(|| "inspector-edit-error".to_string())
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(ERROR))
                        .child(error.unwrap_or_default()),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .child(inspector_button(
                        "取消",
                        "region-edit-cancel",
                        false,
                        move |this, window, cx| {
                            this.cancel_inspector_edit(Some(window), cx);
                        },
                        cx,
                    ))
                    .child(inspector_button(
                        "保存",
                        "region-edit-save",
                        true,
                        move |this, window, cx| {
                            this.commit_inspector_edit(Some(window), cx);
                        },
                        cx,
                    )),
            )
            .into_any_element()
    }

    pub(in crate::app) fn render_link_edit(
        &self,
        link: &Link,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(InspectorEdit::Link {
            note, role, error, ..
        }) = self.inspector_edit.as_ref().filter(
            |edit| matches!(edit, InspectorEdit::Link { link_id, .. } if link_id == &link.id),
        )
        else {
            return div().into_any_element();
        };
        let note = note.clone();
        let role = *role;
        let error = error.clone();
        let note_box = self.inspector_field_box(
            "备注",
            InspectorField::LinkNote,
            &note,
            "写下这段实现和原文的关系…",
            "link-note-input",
            cx,
        );
        let role_chips = ROLES.iter().enumerate().map(|(index, option)| {
            let selected = role == *option;
            div()
                .id(("link-role", index))
                .debug_selector(move || format!("link-role-{index}"))
                .px(px(6.))
                .py(px(2.))
                .rounded_sm()
                .border_1()
                .border_color(if selected {
                    rgb(ACCENT)
                } else {
                    rgba(tokens::BORDER_RGBA)
                })
                .bg(rgb(if selected { ACCENT_SOFT } else { PANEL }))
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(if selected { ACCENT } else { MUTED }))
                .cursor_pointer()
                .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.set_inspector_link_role(*option, cx);
                }))
                .child(role_label(*option))
                .into_any_element()
        });

        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .mt_1()
            .rounded_md()
            .border_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .bg(rgb(PANEL))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(tokens::TITLE))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(TEXT))
                            .child("编辑关联"),
                    )
                    .child(
                        div()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(FAINT))
                            .child("Enter 保存 · Esc 取消"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(MUTED))
                            .child("关系"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap_1()
                            .children(role_chips),
                    ),
            )
            .child(note_box)
            .when(error.is_some(), |this| {
                this.child(
                    div()
                        .debug_selector(|| "inspector-edit-error".to_string())
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(ERROR))
                        .child(error.unwrap_or_default()),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .child(inspector_button(
                        "取消",
                        "link-edit-cancel",
                        false,
                        move |this, window, cx| {
                            this.cancel_inspector_edit(Some(window), cx);
                        },
                        cx,
                    ))
                    .child(inspector_button(
                        "保存",
                        "link-edit-save",
                        true,
                        move |this, window, cx| {
                            this.commit_inspector_edit(Some(window), cx);
                        },
                        cx,
                    )),
            )
            .into_any_element()
    }

    pub(in crate::app) fn inspector_text_for_range(
        &self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
    ) -> Option<String> {
        let text = self.inspector_edit.as_ref()?.text();
        let start = offset_from_utf16(text, range_utf16.start).min(text.len());
        let end = offset_from_utf16(text, range_utf16.end)
            .max(start)
            .min(text.len());
        let start = clamp_char_boundary(text, start);
        let end = clamp_char_boundary(text, end).max(start);
        actual_range.replace(offset_to_utf16(text, start)..offset_to_utf16(text, end));
        text.get(start..end).map(str::to_string)
    }

    pub(in crate::app) fn inspector_selection_for_input(&self) -> Option<UTF16Selection> {
        let text = self.inspector_edit.as_ref()?.text();
        let cursor = clamp_char_boundary(text, self.inspector_cursor);
        let anchor = self
            .inspector_anchor
            .map(|anchor| clamp_char_boundary(text, anchor))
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
}
