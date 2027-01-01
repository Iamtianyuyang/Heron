use super::*;
use crate::app::design::icons::Icon;
use crate::app::design::{controls::panel_button, tokens};

mod file;
pub(super) mod layout;
mod pages;
mod paper;

#[cfg(test)]
mod tests;

pub(super) use layout::INSET;

/// 顶栏代码字号步进的固定档位，与设置页的选项保持一致。
const CODE_FONT_STEPS: [u8; 7] = [11, 12, 13, 14, 16, 18, 20];

/// 自动字号或任意实测字号落到最接近的档位，超出范围时夹到两端。
fn nearest_code_font_step(size: f32) -> usize {
    let mut best = 0;
    for (index, step) in CODE_FONT_STEPS.iter().enumerate() {
        if (f32::from(*step) - size).abs() < (f32::from(CODE_FONT_STEPS[best]) - size).abs() {
            best = index;
        }
    }
    best
}

/// 在档位内单步移动，越过两端时停留在边界档位。
fn stepped_code_font(index: usize, delta: i8) -> u8 {
    let last = CODE_FONT_STEPS.len() - 1;
    let index = index.min(last);
    let next = if delta < 0 {
        index.saturating_sub(1)
    } else {
        (index + 1).min(last)
    };
    CODE_FONT_STEPS[next]
}

impl HeronApp {
    pub(super) fn desk_row(&self, expanded: bool, cx: &mut Context<Self>) -> gpui::Div {
        let navigation = panel_button(
            "desk-toggle-sidebar",
            !self.panel_gesture_active(),
            cx.listener(|app, _, window, cx| app.toggle_desk_sidebar(window, cx)),
        )
        .expanded(expanded);
        let dock = self
            .reading_pair
            .as_ref()
            .filter(|_| self.docked_reading_tabs())
            .map(ReadingPair::navigation_width);
        let row = crate::app::shell::toolbar()
            .debug_selector(|| "desk-top-bar".into())
            .h(px(tokens::BAR))
            .gap(px(tokens::GRID))
            .px(px(INSET))
            .text_color(rgb(tokens::TEXT))
            .text_size(px(tokens::CAPTION))
            .whitespace_nowrap()
            .capture_any_mouse_down(|event, window, _| {
                if event.button == gpui::MouseButton::Left {
                    window.prevent_default();
                }
            });
        if let Some(width) = dock {
            row.pl(px(0.)).child(
                div()
                    .debug_selector(|| "desk-navigation-heading".into())
                    .w(width)
                    .h_full()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .pl(px(INSET))
                    .bg(rgb(tokens::SIDEBAR))
                    .border_r_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .child(navigation)
                    .child(self.sidebar_tabs(width, true, cx)),
            )
        } else {
            row.child(navigation)
        }
    }

    /// Use the split's actual post-layout coordinates for both pane headers.
    /// A sheet or collapsed reader can still use the entire row for commands.
    pub(in crate::app) fn render_pair_bar(
        &self,
        pair: &ReadingPair,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.tex.open {
            return self
                .desk_row(pair.sidebar_visible(), cx)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .child(format!("LaTeX 手稿   /   PDF 预览     ↔     {}", pair.path)),
                )
                .children(self.render_draft_switch(cx))
                .child(self.desk_more(cx))
                .into_any_element();
        }
        let paper = self.document.as_ref();
        let pdf = paper.is_some_and(|document| document.pdf.is_some());
        let dock = self.docked_reading_tabs();
        let file_start = if dock {
            pair.navigation_width() + px(tokens::GRID)
        } else {
            px(INSET + tokens::ROW + tokens::GRID)
        };
        let seam = (pdf && self.both_panes_visible()).then(|| pair.source_start());
        let header = layout::Header::new(width, file_start, seam);
        let dirty = self.editor.as_ref().is_some_and(EditorDocument::dirty);
        let mut bar = self
            .desk_row(pair.sidebar_visible(), cx)
            .child(self.pair_file(pair, header.file, cx))
            .children(self.desk_pages(cx));
        if !pdf && paper.is_some_and(|document| !document.is_pdf && document.error.is_none()) {
            bar = bar
                .child(button("编辑原文", "btn-edit", Self::start_editing_action, cx).w(px(68.)));
        }
        bar.child(self.pair_hint(pair, width, seam.map(|_| header), cx))
            .child(self.code_font_stepper(cx))
            .children(self.visible_tie_button(cx))
            .children(self.render_draft_switch(cx))
            .when(dirty, |row| {
                let tip = format!("保存 {} 的修改 · Ctrl+S", pair.path);
                row.child(
                    button_base("保存源码", "btn-save", Self::save_editor_action, cx)
                        .w(px(16. * tokens::GRID))
                        .aria_label(tip.clone())
                        .tooltip(move |_, cx| {
                            cx.new(|_| sidebar::NavigationTip(tip.clone())).into()
                        })
                        .bg(rgb(tokens::ACCENT_SOFT))
                        .text_color(rgb(tokens::ACCENT))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .hover(|s| s.bg(rgb(tokens::ACCENT)).text_color(rgb(tokens::PANEL))),
                )
            })
            .children(self.pair_context(width, cx))
            .when(width >= px(1200.), |row| {
                row.children(self.render_checkpoint_resume(cx))
            })
            .children(self.pair_associations(pair, width, cx))
            .child(self.desk_more(cx))
            .into_any_element()
    }

    /// 当前有效字号所在档位：自动模式下跟随论文与代码配对的实际字号。
    fn code_font_step_index(&self) -> usize {
        nearest_code_font_step(self.code_font.unwrap_or_else(|| self.paired_code_size()))
    }

    /// 自动模式显示“自动”，否则显示最近档位的静态刻度文字。
    fn code_font_label(&self) -> &'static str {
        if self.code_font.is_none() {
            return "自动";
        }
        match CODE_FONT_STEPS[self.code_font_step_index()] {
            11 => "11",
            12 => "12",
            13 => "13",
            14 => "14",
            16 => "16",
            18 => "18",
            _ => "20",
        }
    }

    /// 顶栏内的代码字号步进：与设置页共用保存路径，只影响代码编辑器。
    fn code_font_stepper(&self, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .debug_selector(|| "desk-font-stepper".into())
            .flex_none()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(
                button_base(
                    "−",
                    "desk-font-down",
                    |app, _, cx| {
                        let size = stepped_code_font(app.code_font_step_index(), -1);
                        app.set_code_font_size(Some(size), cx)
                    },
                    cx,
                )
                .w(px(24.))
                .aria_label("减小代码字号"),
            )
            .child(
                button_base(
                    self.code_font_label(),
                    "desk-font-auto",
                    |app, _, cx| app.set_code_font_size(None, cx),
                    cx,
                )
                .w(px(40.))
                .text_color(rgb(tokens::MUTED))
                .aria_label("恢复自动代码字号")
                .tooltip(|_, cx| {
                    cx.new(|_| sidebar::NavigationTip("恢复自动代码字号".into()))
                        .into()
                }),
            )
            .child(
                button_base(
                    "+",
                    "desk-font-up",
                    |app, _, cx| {
                        let size = stepped_code_font(app.code_font_step_index(), 1);
                        app.set_code_font_size(Some(size), cx)
                    },
                    cx,
                )
                .w(px(24.))
                .aria_label("增大代码字号"),
            )
    }

    fn pair_hint(
        &self,
        pair: &ReadingPair,
        width: Pixels,
        header: Option<layout::Header>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let detailed = header.map_or(width >= px(1200.), |h| h.detail);
        let show_symbol = header.map_or(detailed, |h| h.symbol);
        let length = |s: &str| {
            s.chars()
                .map(|c| if c.is_ascii() { 7.6 } else { 13. })
                .sum::<f32>()
        };
        // A pinned passage and its gap occupy real space, even when the
        // caption is short. Budget the code part separately so unused space
        // on the right doesn't cause a needless ellipsis in both identifiers.
        let (paper_title, desired) = match pair.navigator.current.as_ref().map(|c| &c.route) {
            Some(route::Route::Located {
                file,
                title,
                symbol,
                lines: (start, end),
                ..
            }) => {
                let title_width = px(length(title) + 32.);
                let paper = header.map(|h| h.title.min(title_width));
                let function = symbol
                    .as_deref()
                    .filter(|_| show_symbol)
                    .map_or(0., |s| length(s) + 22.);
                let range = line_range((*start, *end));
                let lead = if paper.is_some() && detailed { 52. } else { 0. };
                let code = 48. + lead + length(file) + function + (length(&range) + 10.).max(28.);
                (
                    paper,
                    f32::from(paper.unwrap_or(title_width.min(px(216.)))) + code,
                )
            }
            Some(route::Route::OffPage { .. }) => {
                let back = header
                    .filter(|h| h.title >= px(96.))
                    .map(|h| h.title.min(px(128.)));
                (back, 416.)
            }
            _ => (None, 416.),
        };
        let limit = desired.clamp(416., layout::ROUTE_MAX);
        let pad = header.map(|h| {
            let before_seam = h.space + h.title;
            match paper_title {
                Some(title) => before_seam - title,
                None => before_seam + px(24.),
            }
        });
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .items_center()
            .when(pad.is_none(), |el| el.justify_center())
            .overflow_hidden()
            .debug_selector(|| "desk-current-pair".into())
            .when_some(pad, |el, pad| el.child(div().w(pad).min_w(px(0.)).h_full()))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .max_w(px(limit))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .debug_selector(|| "desk-route-chip".into())
                    .child(self.render_pair_route(pair, detailed, show_symbol, paper_title, cx)),
            )
    }

    /// `<N> 处关联 ▾`：只读统计当前论文已保存的关联，点开复用检视器里的关联列表。
    fn pair_associations(
        &self,
        pair: &ReadingPair,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.session.as_ref()?;
        self.document.as_ref()?;
        let count = self.paper_link_count();
        let expanded = pair.inspector_visible();
        let compact = width - pair.source_start() < px(556.);
        let digits = count.to_string().len().saturating_sub(2) as f32;
        Some(
            button("", "desk-associations", Self::toggle_pair_inspector, cx)
                .w(px(if compact { 76. } else { 100. } + digits * 8.))
                .with_content(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .when(!compact, |row| {
                            row.child(Icon::Branch.draw(
                                16.,
                                if expanded {
                                    tokens::ACCENT
                                } else {
                                    tokens::MUTED
                                },
                            ))
                        })
                        .child(format!("全文 {count} 处关联"))
                        .child(Icon::Chevron.draw(13., tokens::MUTED)),
                )
                .aria_label(format!("整篇论文有 {count} 处关联，切换对照详情"))
                .tooltip(move |_, cx| {
                    cx.new(|_| {
                        sidebar::NavigationTip(format!(
                            "全文 {count} 处关联 · 查看当前文件的对照详情"
                        ))
                    })
                    .into()
                })
                .aria_expanded(expanded)
                .when(expanded, |item| {
                    item.bg(rgb(tokens::ACCENT_SOFT))
                        .text_color(rgb(tokens::ACCENT))
                })
                .into_any_element(),
        )
    }

    pub(super) fn desk_more(&self, cx: &mut Context<Self>) -> impl IntoElement {
        button("", "desk-more", Self::open_pair_menu, cx)
            .with_content(Icon::More.draw(18., tokens::TEXT))
            .w(px(8. * tokens::GRID))
            .aria_label("更多操作")
            .aria_expanded(self.pair_menu_open())
            .when(self.pair_menu_open(), |item| {
                item.bg(rgb(tokens::ACCENT_SOFT))
                    .text_color(rgb(tokens::ACCENT))
            })
    }
}

#[cfg(test)]
mod stepper_tests {
    use super::{nearest_code_font_step, stepped_code_font, CODE_FONT_STEPS};

    #[test]
    fn auto_size_lands_on_the_nearest_step_and_steps_stay_inside_the_ladder() {
        assert_eq!(CODE_FONT_STEPS[nearest_code_font_step(13.0)], 13);
        assert_eq!(CODE_FONT_STEPS[nearest_code_font_step(15.0)], 14);
        assert_eq!(CODE_FONT_STEPS[nearest_code_font_step(17.0)], 16);
        assert_eq!(CODE_FONT_STEPS[nearest_code_font_step(6.5)], 11);
        assert_eq!(CODE_FONT_STEPS[nearest_code_font_step(40.0)], 20);
        assert_eq!(stepped_code_font(0, -1), 11);
        assert_eq!(stepped_code_font(CODE_FONT_STEPS.len() - 1, 1), 20);
        assert_eq!(stepped_code_font(2, 1), 14);
        assert_eq!(stepped_code_font(2, -1), 12);
        assert_eq!(stepped_code_font(usize::MAX, 1), 20);
    }
}
