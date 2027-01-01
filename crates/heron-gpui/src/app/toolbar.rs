//! `app.rs` 拆出的工具栏与小工具。

use super::*;

impl Drop for HeronApp {
    fn drop(&mut self) {
        self.shutdown_services();
    }
}

impl HeronApp {
    pub(crate) fn shutdown_services(&mut self) {
        self.code_memory.stop();
        self.shutdown_mcp();
        let Some(mut session) = self.session.take() else {
            return;
        };
        let _ = session.close();
    }
}

pub(crate) fn toolbar_button(
    label: &'static str,
    selector: &'static str,
    action: impl Fn(&mut HeronApp, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    design::controls::press_button(
        div()
            .id(selector)
            .debug_selector(move || selector.to_string())
            .role(gpui::Role::Button)
            .aria_label(label)
            .px_2()
            .py(px(4.))
            .rounded(px(design::tokens::CONTROL_RADIUS))
            .flex_none()
            .h(px(7. * tokens::GRID))
            .min_w(px(10. * tokens::GRID))
            .whitespace_nowrap()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(tokens::BG))
            .when(selector != "btn-save", |button| {
                button.hover(|s| s.bg(rgba(tokens::HOVER_RGBA)))
            })
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .cursor_pointer()
            .text_size(px(design::tokens::CAPTION))
            .text_color(rgb(tokens::TEXT))
            .when(selector == "btn-save", |b| {
                b.bg(rgb(tokens::ACCENT))
                    .text_color(rgb(tokens::PANEL))
                    .hover(|s| s.bg(rgb(tokens::ACCENT_HOVER)))
            })
            .child(label),
        cx.listener(move |this, _: &gpui::ClickEvent, _, cx| action(this, cx)),
    )
    .into_any_element()
}

pub(crate) fn window_toolbar_button(
    label: &'static str,
    selector: &'static str,
    action: impl Fn(&mut HeronApp, &mut Window, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    design::controls::press_button(
        div()
            .id(selector)
            .debug_selector(move || selector.to_string())
            .role(gpui::Role::Button)
            .aria_label(label)
            .px_2()
            .py(px(design::tokens::GRID))
            .rounded(px(design::tokens::CONTROL_RADIUS))
            .flex_none()
            .h(px(7. * tokens::GRID))
            .min_w(px(10. * tokens::GRID))
            .whitespace_nowrap()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(tokens::BG))
            .when(selector != "btn-save", |button| {
                button.hover(|s| s.bg(rgba(tokens::HOVER_RGBA)))
            })
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .cursor_pointer()
            .text_size(px(design::tokens::CAPTION))
            .text_color(rgb(tokens::TEXT))
            .when(selector == "btn-save", |b| {
                b.bg(rgb(tokens::ACCENT))
                    .text_color(rgb(tokens::PANEL))
                    .hover(|s| s.bg(rgb(tokens::ACCENT_HOVER)))
            })
            .child(label),
        cx.listener(move |this, _: &gpui::ClickEvent, window, cx| action(this, window, cx)),
    )
    .into_any_element()
}

pub(crate) fn rendered_page_image(rendered: RenderedPage) -> Result<Arc<RenderImage>, String> {
    let mut buffer = image::RgbaImage::from_raw(rendered.width, rendered.height, rendered.rgba)
        .filter(|image| {
            image.as_raw().len() == image.width() as usize * image.height() as usize * 4
        })
        .ok_or_else(|| "PDF 渲染器返回了无效的 RGBA 缓冲区".to_string())?;
    for pixel in buffer.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

pub(crate) fn paper_pdf(session: &ProjectSession) -> Option<String> {
    heron_app::paper_pdf(session)
}

pub(crate) fn theory_markdown(session: &ProjectSession) -> Option<String> {
    heron_app::theory_markdown(session)
}

pub(crate) fn cursor_position_for(editor: &EditorDocument, anchor: Option<Position>) -> Position {
    let selection = editor.selection();
    if selection.start == selection.end {
        return selection.end;
    }
    match anchor {
        Some(anchor) if anchor == selection.start => selection.end,
        Some(anchor) if anchor == selection.end => selection.start,
        _ => selection.end,
    }
}

pub(crate) fn editor_line_char_len(editor: &EditorDocument, line: usize) -> usize {
    editor
        .line_text(line)
        .map(|text| text.chars().count())
        .unwrap_or(0)
}

pub(crate) fn is_word_char(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

pub(crate) fn normalize_line_endings(text: &str, crlf: bool) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    if crlf {
        normalized.replace('\n', "\r\n")
    } else {
        normalized
    }
}

pub(crate) fn byte_index_for_column(line_text: &str, column: usize) -> usize {
    if column == 0 {
        return 0;
    }
    line_text
        .char_indices()
        .nth(column)
        .map(|(index, _)| index)
        .unwrap_or(line_text.len())
}

pub(crate) fn byte_index_to_column(line_text: &str, byte_index: usize) -> usize {
    let byte_index = byte_index.min(line_text.len());
    line_text
        .get(..byte_index)
        .map(|prefix| prefix.chars().count())
        .unwrap_or_else(|| {
            line_text
                .char_indices()
                .take_while(|(index, _)| *index < byte_index)
                .count()
        })
}

pub(crate) fn previous_char_boundary(text: &str, offset: usize) -> usize {
    text.char_indices()
        .rev()
        .find_map(|(index, _)| (index < offset).then_some(index))
        .unwrap_or(0)
}

pub(crate) fn next_char_boundary(text: &str, offset: usize) -> usize {
    text.char_indices()
        .find_map(|(index, character)| (index >= offset).then_some(index + character.len_utf8()))
        .unwrap_or(text.len())
}

pub(crate) fn offset_from_utf16(text: &str, offset: usize) -> usize {
    let mut utf8_offset = 0;
    let mut utf16_count = 0;
    for character in text.chars() {
        if utf16_count >= offset {
            break;
        }
        utf16_count += character.len_utf16();
        utf8_offset += character.len_utf8();
    }
    utf8_offset
}

pub(crate) fn offset_to_utf16(text: &str, offset: usize) -> usize {
    let mut utf16_offset = 0;
    let mut utf8_count = 0;
    for character in text.chars() {
        if utf8_count >= offset {
            break;
        }
        utf8_count += character.len_utf8();
        utf16_offset += character.len_utf16();
    }
    utf16_offset
}

pub(crate) fn is_markdown_path(path: &str) -> bool {
    let lowercase = path.to_ascii_lowercase();
    lowercase.ends_with(".md") || lowercase.ends_with(".markdown")
}

pub(crate) fn kind_label(kind: RegionKind) -> &'static str {
    match kind {
        RegionKind::Assumption => "假设",
        RegionKind::Definition => "定义",
        RegionKind::Derivation => "推导",
        RegionKind::Objective => "目标",
        RegionKind::Algorithm => "算法",
        RegionKind::Experiment => "历史标注",
        RegionKind::Caveat => "注意事项",
        RegionKind::Other => "其他",
    }
}

pub(crate) fn role_label(role: heron_domain::Role) -> &'static str {
    match role {
        heron_domain::Role::Implements => "实现",
        heron_domain::Role::Assumes => "假设",
        heron_domain::Role::Validates => "验证",
        heron_domain::Role::Caveat => "注意",
        heron_domain::Role::Reference => "引用",
    }
}

pub(crate) fn source_label(source: heron_domain::Source) -> &'static str {
    match source {
        heron_domain::Source::User => "用户",
        heron_domain::Source::Agent => "Agent",
        heron_domain::Source::Import => "导入",
    }
}

/// 状态栏警告徽标：只要存在 warning 就显示，跳过条数仅在确实跳过了记录时附带。
/// 读侧修数（如越界连线色回退）不会跳过记录，但它必须可见。
pub(crate) fn status_warning_badge(warnings: usize, skipped: u32) -> String {
    if warnings == 0 && skipped == 0 {
        return String::new();
    }
    if skipped > 0 {
        format!(" · 警告 {}（跳过 {} 条）", warnings, skipped)
    } else {
        format!(" · 警告 {warnings}")
    }
}

pub(crate) fn review_label(review: heron_domain::Review) -> &'static str {
    match review {
        heron_domain::Review::Draft => "草稿",
        heron_domain::Review::Confirmed => "已确认",
    }
}
