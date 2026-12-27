//! On a docked PDF pair the tabs sit above their own column, level with
//! the two readers' headers. Drawers keep their own tabs inside the drawer.
use super::*;

impl HeronApp {
    pub(in crate::app) fn docked_reading_tabs(&self) -> bool {
        self.has_relation_tab()
            && self
                .reading_pair
                .as_ref()
                .is_some_and(|p| p.navigation_width() > px(0.))
    }

    pub(in crate::app) fn sidebar_tabs(
        &self,
        width: Pixels,
        header: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let relations = self.has_relation_tab();
        let active_mode = match self.code_outline.sidebar_mode {
            SidebarMode::Relations if !relations => SidebarMode::Files,
            mode => mode,
        };
        let paper_label = self.paper_index_label();
        let compact = relations || (paper_label.is_some() && width < px(248.));
        let meta = || {
            if active_mode == SidebarMode::Outline {
                self.code_outline
                    .effective_report()
                    .map(|report| format!("{} 个声明", report.symbols.len()))
                    .unwrap_or_else(|| {
                        if self.code_outline.loading {
                            "索引中".to_string()
                        } else {
                            String::new()
                        }
                    })
            } else {
                self.tree.meta()
            }
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(design::tokens::GRID))
            .h(px(if header {
                tokens::BAR - 1.
            } else {
                tokens::BAR
            }))
            .px(px(design::tokens::GRID))
            .when(header, |el| el.flex_1().min_w(px(0.)))
            .when(!header, |el| {
                el.flex_none()
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
            })
            .when(relations, |bar| {
                bar.child(sidebar_mode_button(
                    "对照",
                    "btn-sidebar-relations",
                    SidebarMode::Relations,
                    active_mode,
                    true,
                    relations,
                    cx,
                ))
            })
            .child(sidebar_mode_button(
                "文件",
                "btn-sidebar-files",
                SidebarMode::Files,
                active_mode,
                compact,
                relations,
                cx,
            ))
            .child(sidebar_mode_button(
                if relations { "符号" } else { "代码结构" },
                "btn-sidebar-outline",
                SidebarMode::Outline,
                active_mode,
                compact,
                relations,
                cx,
            ))
            .when_some(paper_label, |bar, label| {
                bar.child(sidebar_mode_button(
                    if relations { "目录" } else { label },
                    "btn-sidebar-paper",
                    SidebarMode::Paper,
                    active_mode,
                    compact,
                    relations,
                    cx,
                ))
            })
            .when(active_mode != SidebarMode::Paper && !compact, |bar| {
                bar.child(
                    div()
                        .ml_auto()
                        .min_w(px(0.))
                        .truncate()
                        .text_size(px(design::tokens::CAPTION))
                        .font_features(self.numerals.features())
                        .text_color(rgb(design::tokens::MUTED))
                        .child(meta()),
                )
            })
            .when(active_mode == SidebarMode::Files && !relations, |bar| {
                bar.child(
                    div()
                        .flex_none()
                        .when(compact, |item| item.ml_auto())
                        .child(self.tree_refresh_button(cx)),
                )
            })
    }
}

fn sidebar_mode_button(
    label: &'static str,
    selector: &'static str,
    mode: SidebarMode,
    active_mode: SidebarMode,
    compact: bool,
    distribute: bool,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let description = match mode {
        SidebarMode::Relations => "按页查看原文和对应的代码行",
        SidebarMode::Files => "浏览项目文件",
        SidebarMode::Outline => "查看当前源码的函数、类和方法",
        SidebarMode::Paper => "按章节或页码浏览文档",
    };
    let active = mode == active_mode;
    let inset = if compact {
        design::tokens::GRID
    } else {
        2. * design::tokens::GRID
    };
    let button = div()
        .id(selector)
        .debug_selector(move || selector.to_string())
        .role(gpui::Role::Button)
        .aria_label(label)
        .tooltip(move |_, cx| {
            cx.new(|_| sidebar::NavigationTip(description.to_owned()))
                .into()
        })
        .flex_none()
        .when(distribute, |el| el.flex_1())
        .min_w(px(24.))
        .h(px(7. * design::tokens::GRID))
        .flex()
        .items_center()
        .justify_center()
        .px(px(inset))
        .rounded(px(design::tokens::CONTROL_RADIUS))
        .aria_selected(active)
        .when(active, |button| button.bg(rgb(tokens::ACCENT_SOFT)))
        .hover(|style| style.bg(rgba(design::tokens::HOVER_RGBA)))
        .cursor_pointer()
        .text_size(px(if distribute {
            tokens::BODY
        } else {
            tokens::CAPTION
        }))
        .line_height(px(18.))
        .font_weight(if active {
            gpui::FontWeight::SEMIBOLD
        } else {
            gpui::FontWeight::NORMAL
        })
        .text_color(rgb(if active { ACCENT } else { MUTED }))
        .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
            window.prevent_default()
        })
        .child(label);
    design::controls::press_button(
        button,
        cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
            this.set_sidebar_mode(mode, cx);
            if mode == SidebarMode::Files {
                if this.has_relation_tab() {
                    this.reveal_current_file(cx);
                }
                this.focus_file_tree(window, cx);
            } else if mode == SidebarMode::Relations
                && !this.guard_navigation_composition(window, cx)
            {
                window.focus(&this.sidebar.relation_focus, cx);
            } else if this.file_tree_focused(window)
                || this.sidebar.relation_focus.is_focused(window)
            {
                window.focus(&this.root_focus, cx);
            }
        }),
    )
    .into_any_element()
}
