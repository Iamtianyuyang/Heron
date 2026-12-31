use super::super::bundle::{State, Style};
use super::*;
use crate::app::reading_pair::navigator::button;

const CHOICES: [(StrokeMode, &str, &str, &str, f32); 4] = [
    (StrokeMode::Auto, "自动显示", "自动", "desk-lines-auto", 76.),
    (
        StrokeMode::Focus,
        "突出当前组",
        "突出",
        "desk-lines-focus",
        96.,
    ),
    (StrokeMode::All, "显示全部", "全部", "desk-lines-all", 76.),
    (
        StrokeMode::Hidden,
        "隐藏连线",
        "隐藏",
        "desk-lines-hidden",
        76.,
    ),
];

impl HeronApp {
    pub(in crate::app) fn choosing_stroke(&self) -> bool {
        self.center_view == CenterView::Document
            && self
                .reading_pair
                .as_ref()
                .is_some_and(|pair| pair.anchors.blocks.choosing_stroke)
    }

    pub(in crate::app) fn close_stroke_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(pair) = &mut self.reading_pair {
            pair.anchors.blocks.choosing_stroke = false;
            cx.notify();
        }
    }

    fn edit_bundle(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut State)) {
        let Some(pair) = self.reading_pair.as_mut() else {
            return;
        };
        let blocks = &mut pair.anchors.blocks;
        change(&mut blocks.bundle);
        blocks.choosing_stroke = false;
        self.persist_wire_layout(cx);
        cx.notify();
    }

    pub(in crate::app) fn stroke_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mode = self.session.as_ref()?.stroke_mode();
        let title = match mode {
            StrokeMode::Auto => "自动显示 ▾",
            StrokeMode::Focus => "突出当前组 ▾",
            StrokeMode::All => "显示全部 ▾",
            StrokeMode::Hidden => "隐藏连线 ▾",
        };
        Some(
            div()
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .child(toolbar_button(
                    title,
                    "desk-lines",
                    |app, cx| {
                        if let Some(pair) = &mut app.reading_pair {
                            pair.anchors.blocks.choosing_stroke = true;
                            cx.notify();
                        }
                    },
                    cx,
                ))
                .into_any_element(),
        )
    }

    /// The tie gesture sits in the always-visible pair bar so arming it does not
    /// depend on opening the visibility menu. Hidden lines and screens without a
    /// paired PDF leave nothing to tie, so the control stays out of the bar.
    pub(in crate::app) fn visible_tie_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.session.as_ref()?.stroke_mode() == StrokeMode::Hidden {
            return None;
        }
        let paired_pdf = self.center_view == CenterView::Document
            && self.reading_pair.is_some()
            && self
                .document
                .as_ref()
                .is_some_and(|document| document.pdf.is_some());
        if !paired_pdf {
            return None;
        }
        if self.tool_shelf_visible() {
            return None;
        }
        let bundle = &self.reading_pair.as_ref()?.anchors.blocks.bundle;
        Some(tie_button(bundle.tying, bundle.selected.len(), cx))
    }

    /// Tie state for the seam shelf: armed flag and selected wire count. The
    /// shelf renders the same gesture the pair bar offers on narrow widths.
    pub(in crate::app) fn tying_shelf_state(&self) -> Option<(bool, usize)> {
        let bundle = &self.reading_pair.as_ref()?.anchors.blocks.bundle;
        Some((bundle.tying, bundle.selected.len()))
    }

    /// One control carries the whole tie gesture. Arming it clears the previous
    /// selection; with one wire selected the label shows the count; with two or
    /// more, clicking confirms the bundle at the last toggled point instead of
    /// disarming.
    pub(in crate::app) fn toggle_tying(&mut self, cx: &mut Context<Self>) {
        let fallback = self.editor_scroll.bounds().center();
        let Some(pair) = self.reading_pair.as_mut() else {
            return;
        };
        let blocks = &mut pair.anchors.blocks;
        if !blocks.bundle.tying {
            blocks.bundle.tying = true;
            blocks.bundle.selected.clear();
            blocks.bundle_input.pick_center = None;
        } else if blocks.bundle.selected.len() >= 2 {
            let ids: Vec<String> = std::mem::take(&mut blocks.bundle.selected);
            let center = blocks.bundle_input.pick_center.take().unwrap_or(fallback);
            self.tool_effects.tie = Some((ids.clone(), std::time::Instant::now()));
            blocks.bundle.bind(ids, center);
            blocks.bundle.tying = false;
        } else {
            blocks.bundle.tying = false;
            blocks.bundle.selected.clear();
            blocks.bundle_input.pick_center = None;
        }
        self.persist_wire_layout(cx);
        cx.notify();
    }

    pub(in crate::app) fn stroke_menu(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if !self.choosing_stroke() {
            return None;
        }
        let selected = self.session.as_ref()?.stroke_mode();
        let compact = self.editor_scroll.bounds().size.width < px(374.);
        let bundle = &self.reading_pair.as_ref()?.anchors.blocks.bundle;
        let has_selection = !bundle.selected.is_empty();
        let has_overrides = bundle.has_overrides();
        let can_undo = bundle.can_undo();
        let can_redo = bundle.can_redo();
        let released: Vec<String> = bundle.selected.clone();
        let layouts = [
            (
                "自动布局",
                "desk-bundle-auto",
                matches!(bundle.style, Style::Auto),
            ),
            (
                "散开",
                "desk-bundle-plain",
                matches!(bundle.style, Style::Plain),
            ),
            (
                "平行扎带",
                "desk-bundle-parallel",
                matches!(bundle.style, Style::Parallel),
            ),
            (
                "合并主干",
                "desk-bundle-merged",
                matches!(bundle.style, Style::Merged),
            ),
        ];
        let show_tools = selected != StrokeMode::Hidden;

        let mut layout_row = Vec::new();
        for (index, (label, selector, active)) in layouts.into_iter().enumerate() {
            layout_row.push(
                button(
                    label,
                    selector,
                    move |app, _, cx| {
                        app.edit_bundle(cx, move |state| state.set_style(layout_style(index)));
                    },
                    cx,
                )
                .w(px(76.))
                .min_w(px(0.))
                .border_1()
                .bg(rgb(if active { ACCENT_SOFT } else { PANEL }))
                .border_color(rgb(if active { ACCENT } else { BORDER }))
                .text_color(rgb(if active { ACCENT } else { TEXT }))
                .text_center()
                .truncate()
                .into_any_element(),
            );
        }

        let mut group_row = Vec::new();
        if has_selection {
            group_row.push(
                button(
                    "解开",
                    "desk-bundle-release",
                    move |app, _, cx| {
                        app.edit_bundle(cx, |state| {
                            state.release(&released);
                        });
                    },
                    cx,
                )
                .w(px(76.))
                .min_w(px(0.))
                .border_1()
                .bg(rgb(PANEL))
                .border_color(rgb(BORDER))
                .text_color(rgb(TEXT))
                .text_center()
                .truncate()
                .into_any_element(),
            );
        }
        if has_overrides {
            group_row.push(
                button(
                    "全部恢复自动",
                    "desk-bundle-reset",
                    move |app, _, cx| {
                        app.edit_bundle(cx, |state| {
                            state.reset();
                        });
                    },
                    cx,
                )
                .w(px(96.))
                .min_w(px(0.))
                .border_1()
                .bg(rgb(PANEL))
                .border_color(rgb(BORDER))
                .text_color(rgb(TEXT))
                .text_center()
                .truncate()
                .into_any_element(),
            );
        }

        let mut history_row = Vec::new();
        if can_undo {
            history_row.push(
                button(
                    "撤销布局",
                    "desk-bundle-undo",
                    move |app, _, cx| {
                        app.edit_bundle(cx, |state| {
                            state.undo();
                        });
                    },
                    cx,
                )
                .w(px(76.))
                .min_w(px(0.))
                .border_1()
                .bg(rgb(PANEL))
                .border_color(rgb(BORDER))
                .text_color(rgb(TEXT))
                .text_center()
                .truncate()
                .into_any_element(),
            );
        }
        if can_redo {
            history_row.push(
                button(
                    "重做布局",
                    "desk-bundle-redo",
                    move |app, _, cx| {
                        app.edit_bundle(cx, |state| {
                            state.redo();
                        });
                    },
                    cx,
                )
                .w(px(76.))
                .min_w(px(0.))
                .border_1()
                .bg(rgb(PANEL))
                .border_color(rgb(BORDER))
                .text_color(rgb(TEXT))
                .text_center()
                .truncate()
                .into_any_element(),
            );
        }

        let mut menu =
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap_1()
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_mouse_down_out(cx.listener(|app, _, _, cx| app.close_stroke_menu(cx)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .children(CHOICES.into_iter().map(
                            |(mode, label, short, selector, width)| {
                                let active = selected == mode;
                                button(
                                    if compact { short } else { label },
                                    selector,
                                    move |app, _, cx| app.save_stroke(mode, cx),
                                    cx,
                                )
                                .w(px(width))
                                .min_w(px(0.))
                                .border_1()
                                .bg(rgb(if active { ACCENT_SOFT } else { PANEL }))
                                .border_color(rgb(if active { ACCENT } else { BORDER }))
                                .text_color(rgb(if active { ACCENT } else { TEXT }))
                                .text_center()
                                .truncate()
                            },
                        )),
                );
        if show_tools {
            let mut tools = menu.child(div().flex().items_center().gap_1().children(layout_row));
            if !group_row.is_empty() {
                tools = tools.child(div().flex().items_center().gap_1().children(group_row));
            }
            if !history_row.is_empty() {
                tools = tools.child(div().flex().items_center().gap_1().children(history_row));
            }
            menu = tools.child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(TEXT))
                    .child("竖划多条线成组 · 拖动固定，双击恢复自动"),
            );
        }
        Some(menu)
    }
}

const TIE_HINT: &str = "点选连线逐条加入，再次点选可移除；选够后再次点击扎紧确认";

/// The label carries the gesture state and the selection count: idle, the
/// collected count while tying, or the confirm label once two are selected.
fn tie_label(tied: bool, count: usize) -> String {
    match (tied, count) {
        (false, _) => "扎带".to_owned(),
        (true, 0) => "取消扎带".to_owned(),
        (true, 1) => "已选1".to_owned(),
        (true, count) => format!("扎紧{count}"),
    }
}

/// Arming the tie gesture lives in the always-visible pair bar. The label
/// carries the state, the tooltip carries the gesture hint, and the width stays
/// fixed so toggling never shifts the bar controls beside it.
fn tie_button(tied: bool, count: usize, cx: &mut Context<HeronApp>) -> AnyElement {
    let label = tie_label(tied, count);
    let aria = label.clone();
    button(
        label,
        "desk-lines-tie",
        |app, _, cx| app.toggle_tying(cx),
        cx,
    )
    .w(px(64.))
    .min_w(px(0.))
    .border_1()
    .bg(rgb(if tied { ACCENT_SOFT } else { PANEL }))
    .border_color(rgb(if tied { ACCENT } else { BORDER }))
    .text_color(rgb(if tied { ACCENT } else { TEXT }))
    .text_center()
    .truncate()
    .aria_label(aria)
    .tooltip(move |_, cx| {
        cx.new(|_| crate::app::sidebar::NavigationTip(TIE_HINT.to_owned()))
            .into()
    })
    .into_any_element()
}

fn layout_style(index: usize) -> Style {
    match index {
        1 => Style::Plain,
        2 => Style::Parallel,
        3 => Style::Merged,
        _ => Style::Auto,
    }
}
