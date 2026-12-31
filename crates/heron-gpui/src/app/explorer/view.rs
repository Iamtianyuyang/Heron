use super::*;
use crate::app::design::tokens;

impl Directory {
    fn footer(&self) -> (String, u32) {
        if self.loading.is_some() {
            ("加载中…".to_owned(), tokens::MUTED)
        } else if let Some(error) = &self.error {
            (format!("重试 · {error}"), tokens::DANGER)
        } else if self.next.is_some() {
            let mut message = format!("加载更多 · 已载入 {}", self.entries.len());
            if self.skipped > 0 {
                message.push_str(&format!(" · {} 项未读", self.skipped));
            }
            (message, tokens::ACCENT)
        } else if self.skipped > 0 {
            (format!("重试 · {} 项未读", self.skipped), tokens::WARN)
        } else {
            ("空目录".to_owned(), tokens::MUTED)
        }
    }
}

impl HeronApp {
    fn tree_context_items(&self, row: &Row, index: usize) -> Vec<sidebar::ContextMenuItem> {
        let expected = row.clone();
        let activate = move |label: &str| {
            let expected = expected.clone();
            sidebar::ContextMenuItem::action(label.to_owned(), move |app, window, cx| {
                if app.tree.rows.get(index) == Some(&expected) && app.tree.selectable(&expected) {
                    app.activate_tree_row(index, window, cx);
                }
            })
        };
        match row {
            Row::Entry(entry) if entry.is_dir => {
                let expanded = self.tree.expanded.contains(&entry.path);
                vec![
                    activate(if expanded {
                        "折叠目录"
                    } else {
                        "展开目录"
                    }),
                    sidebar::copy_path_item(entry.path.clone()),
                ]
            }
            Row::Entry(entry) => vec![
                activate("打开文件"),
                sidebar::copy_path_item(entry.path.clone()),
            ],
            Row::Footer(path) => {
                let branch = &self.tree.directories[path];
                let mut items = Vec::new();
                if branch.loading.is_some() {
                    items.push(sidebar::ContextMenuItem::disabled(
                        "加载中…",
                        "目录仍在加载，完成后再重试或加载更多",
                    ));
                } else if let Some(error) = &branch.error {
                    items.push(activate("重试加载"));
                    items.push(sidebar::ContextMenuItem::disabled(
                        "上次错误",
                        error.clone(),
                    ));
                } else if branch.next.is_some() {
                    items.push(activate("加载更多"));
                } else if branch.skipped > 0 {
                    items.push(activate("重试未读项"));
                    items.push(sidebar::ContextMenuItem::disabled(
                        "未读目录项",
                        format!("{} 项未读", branch.skipped),
                    ));
                } else {
                    items.push(sidebar::ContextMenuItem::disabled(
                        "空目录",
                        "没有可加载的文件或子目录",
                    ));
                }
                items.push(sidebar::copy_path_item(path.clone()));
                items
            }
        }
    }

    pub(in crate::app) fn tree_refresh_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let button = div()
            .id("explorer-refresh")
            .debug_selector(|| "explorer-refresh".to_string())
            .role(gpui::Role::Button)
            .aria_label("刷新文件树")
            .flex_none()
            .min_w(px(24.))
            .min_h(px(tokens::ROW))
            .text_center()
            .px_1()
            .py_1()
            .rounded_md()
            .text_size(px(tokens::CAPTION))
            .text_color(rgb(tokens::MUTED))
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .cursor_pointer()
            .hover(|style| {
                style
                    .bg(rgb(tokens::ACCENT_SOFT))
                    .text_color(rgb(tokens::ACCENT))
            })
            .child("刷新");
        crate::app::design::controls::press_button(
            button,
            cx.listener(|app, _: &gpui::ClickEvent, window, cx| {
                app.refresh_tree(cx);
                app.focus_file_tree(window, cx);
            }),
        )
        .into_any_element()
    }

    pub(in crate::app) fn render_file_tree(&self, cx: &mut Context<Self>) -> AnyElement {
        let processor = cx.processor(|app, range: Range<usize>, window, cx| {
            range
                .filter_map(|index| {
                    let row = app.tree.rows.get(index)?;
                    Some(app.render_tree_row(row, index, window, cx))
                })
                .collect()
        });
        div()
            .id("explorer")
            .flex()
            .flex_col()
            .bg(rgb(tokens::SIDEBAR))
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .track_focus(&self.tree.focus)
            .role(gpui::Role::Tree)
            .aria_label("项目文件")
            .on_key_down(cx.listener(Self::on_tree_key))
            .child(
                div()
                    .flex_none()
                    .h(px(tokens::BAR))
                    .px(px(tokens::SECTION_GAP))
                    .flex()
                    .items_center()
                    .text_size(px(tokens::TITLE))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(tokens::TEXT))
                    .child("项目文件")
                    .when(self.has_relation_tab(), |el| {
                        el.child(div().ml_auto().child(self.tree_refresh_button(cx)))
                    }),
            )
            .when(self.tree.rows.is_empty(), |tree| {
                tree.child(
                    div()
                        .px(px(tokens::SECTION_GAP))
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::MUTED))
                        .child("暂无文件，可刷新文件树。"),
                )
            })
            .child(
                uniform_list("file-tree", self.tree.rows.len(), processor)
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .track_scroll(&self.tree.scroll),
            )
            .into_any_element()
    }

    fn render_tree_row(
        &self,
        row: &Row,
        index: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let expanded = row
            .directory()
            .is_some_and(|path| self.tree.expanded.contains(path));
        let selected = self.tree.selected == Some(index);
        let focused = selected && self.tree.focus.is_focused(window);
        let parent = row.parent();
        let depth = if parent.is_empty() {
            0
        } else {
            parent.split('/').take(6).count()
        };
        let (id, label, color, current) = match row {
            Row::Entry(entry) => (
                format!("tree-{}", entry.path),
                entry.name.clone(),
                tokens::TEXT,
                self.current_file() == Some(entry.path.as_str()),
            ),
            Row::Footer(path) => {
                let (label, color) = self.tree.directories[path].footer();
                (format!("explorer-footer-{path}"), label, color, false)
            }
        };
        let width = self
            .sidebar_width(window)
            .unwrap_or(px(tokens::SIDEBAR_WIDTH));
        let available = f32::from(width) - 52. - depth as f32 * 9.;
        let variant = if row.directory().is_none() && label.len() as f32 * 6.6 > available {
            let nearby = self.tree.rows
                [index.saturating_sub(4)..(index + 5).min(self.tree.rows.len())]
                .iter()
                .filter_map(|other| match other {
                    Row::Entry(file) if !file.is_dir && other.parent() == parent => {
                        Some(file.name.as_str())
                    }
                    _ => None,
                });
            filename_variant(&label, nearby)
        } else {
            None
        };
        let tip = row.clone();
        let description = label.clone();
        let target = row.clone();
        let context_target = row.clone();
        let context_focus = self.tree.focus.clone();
        let mut line = div()
            .id(SharedString::from(id.clone()))
            .debug_selector(move || id.clone())
            .role(gpui::Role::TreeItem)
            .aria_label(label.clone())
            .aria_selected(selected)
            .flex()
            .flex_row()
            .items_center()
            .h(px(tokens::ROW))
            .w_full()
            .px(px(6.))
            .border_l_2()
            .border_color(rgb(if focused {
                tokens::ACCENT
            } else {
                tokens::SIDEBAR
            }))
            .when(selected, |line| line.bg(rgb(tokens::NAV_SELECTED)))
            .when(current && !selected, |line| {
                line.bg(rgba(tokens::HOVER_RGBA))
            })
            .when(self.tree.selectable(row), |line| {
                line.cursor_pointer()
                    .when(!selected && !current, |row| {
                        row.hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
                    })
                    .on_click(cx.listener(move |app, _, window, cx| {
                        if app.tree.rows.get(index) == Some(&target) {
                            app.activate_tree_row(index, window, cx);
                        }
                    }))
            })
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, window, cx| {
                    if app.tree.rows.get(index) != Some(&context_target) {
                        return;
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    if app.tree.selectable(&context_target) {
                        app.tree.select(index);
                    }
                    let items = app.tree_context_items(&context_target, index);
                    app.open_sidebar_context_menu(
                        event.position,
                        context_focus.clone(),
                        items,
                        window,
                        cx,
                    );
                }),
            )
            .tooltip(move |_, cx| {
                let full = if let Row::Entry(entry) = &tip {
                    heron_domain::paths::decode_relative_path(&entry.path)
                        .map(|path| path.to_string_lossy().replace('\\', "/"))
                        .unwrap_or_else(|| entry.path.clone())
                } else {
                    description.clone()
                };
                cx.new(|_| sidebar::NavigationTip(full)).into()
            })
            .children((0..depth).map(|_| {
                div()
                    .w(px(9.))
                    .flex_none()
                    .h_full()
                    .pl(px(5.))
                    .child(div().w(px(1.)).h_full().bg(rgba(tokens::BORDER_RGBA)))
            }));
        if let Row::Entry(entry) = row {
            let chevron = if !entry.is_dir {
                ""
            } else if expanded {
                "▾"
            } else {
                "▸"
            };
            line = line
                .when(entry.is_dir, |line| line.aria_expanded(expanded))
                .child(
                    div()
                        .w(px(11.))
                        .flex_none()
                        .text_size(px(tokens::CAPTION))
                        .text_color(rgb(tokens::MUTED))
                        .child(chevron),
                )
                .child(icons::render(entry, expanded));
        }
        // A 16 DIP line box clips the descender of a 14 DIP name, which removes
        // the underscores from filenames such as `flash_attn_interface.py`.
        // Give the text a line box tall enough for its glyphs; keep the two-line
        // row at a total of 32 DIP so rows do not change height.
        let two_line = variant.is_some();
        let name_line = if !two_line {
            20.
        } else if self.nav_font >= 14. {
            18.
        } else {
            16.
        };
        let variant_line = if self.nav_font >= 14. { 14. } else { 16. };
        let name = div()
            .whitespace_nowrap()
            .min_w(px(0.))
            .overflow_hidden()
            .text_ellipsis_middle()
            .line_height(px(name_line))
            .text_size(px(self.nav_font))
            .font_weight(if current {
                gpui::FontWeight::SEMIBOLD
            } else {
                gpui::FontWeight::NORMAL
            })
            .text_color(rgb(if current { tokens::TEXT } else { color }))
            .child(label);
        line.child(
            div()
                .ml_1()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .line_height(px(name_line))
                .child(name)
                .when_some(variant, |column, text| {
                    column.child(
                        div()
                            .whitespace_nowrap()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .text_ellipsis_middle()
                            .line_height(px(variant_line))
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::MUTED))
                            .child(text),
                    )
                }),
        )
        .into_any_element()
    }
}

/// Many neighbouring generated sources differ only in the middle. Preserve
/// the literal filename as the primary label and show its varying span below.
/// Only consider ASCII identifiers, leaving human-language names intact.
fn filename_variant<'a>(name: &str, near: impl Iterator<Item = &'a str>) -> Option<String> {
    if !name.is_ascii() {
        return None;
    }
    let mut prefix = name.len();
    let mut suffix = name.len();
    for other in near.filter(|s| *s != name) {
        let left = name
            .bytes()
            .zip(other.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        let right = name
            .bytes()
            .rev()
            .zip(other.bytes().rev())
            .take_while(|(a, b)| a == b)
            .count();
        if left >= 8 && right >= 3 {
            prefix = prefix.min(left);
            suffix = suffix.min(right);
        }
    }
    if prefix == name.len() {
        return None;
    }
    while prefix > 0 && name.as_bytes()[prefix - 1].is_ascii_digit() {
        prefix -= 1;
    }
    let mut end = name.len() - suffix;
    if end <= prefix {
        // This entry omits an optional modifier shared by its neighbours.
        end = name.rfind('.').unwrap_or(name.len());
        prefix = name[..prefix]
            .trim_end_matches('_')
            .rfind('_')
            .map_or(0, |i| i + 1);
    }
    let span = name.get(prefix..end)?.trim_matches(['_', '-', '.']);
    (!span.is_empty()).then(|| format!("…{span}…"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserve_differences_between_neighbouring_cuda_variants() {
        let files = [
            "flash_fwd_split_align_hdim128_bf16_causal_sm80.cu",
            "flash_fwd_split_align_hdim128_bf16_sm80.cu",
            "flash_fwd_split_align_hdim128_fp16_causal_sm80.cu",
            "flash_fwd_split_align_hdim192_fp16_sm80.cu",
        ];
        let labels = files.map(|file| filename_variant(file, files.into_iter()).unwrap());
        assert_eq!(
            labels,
            [
                "…128_bf16_causal…",
                "…128_bf16…",
                "…128_fp16_causal…",
                "…192_fp16…"
            ]
        );
        assert_eq!(filename_variant("参考实现.cu", files.into_iter()), None);
        assert_eq!(filename_variant("unrelated.cu", files.into_iter()), None);
    }
}
