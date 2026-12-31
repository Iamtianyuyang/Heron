use super::*;
use crate::app::design::tokens;
use layout::RESTORE_WIDTH;

/// Reference pane width where the paired source stops using [`tokens::CODE`].
const PAIRED_NARROW: f32 = 800.;
/// Reference pane width that earns the largest paired source type.
const PAIRED_WIDE: f32 = 1100.;
/// Largest paired source size.
const PAIRED_MAX: f32 = 15.;
/// Half-point ramp so a resize settles instead of jittering.
const PAIRED_STEP: f32 = 0.5;

/// Maps a reference pane width to the paired source size. The narrower of the
/// reference and the available source width decides, so an oversized PDF pane
/// cannot widen type the source column cannot hold. Below 800 DIP the default
/// 12.5 stays; from 800 to 1100 it ramps in half points to the 15 cap.
fn paired_code_size_for(reference: f32, available: f32) -> f32 {
    let width = reference.min(available).max(0.);
    let ratio = ((width - PAIRED_NARROW) / (PAIRED_WIDE - PAIRED_NARROW)).clamp(0., 1.);
    let steps = ((ratio * (PAIRED_MAX - tokens::CODE)) / PAIRED_STEP).round();
    (tokens::CODE + steps * PAIRED_STEP).clamp(tokens::CODE, PAIRED_MAX)
}

impl HeronApp {
    pub(in crate::app) fn both_panes_visible(&self) -> bool {
        self.reading_pair
            .as_ref()
            .is_some_and(|pair| !pair.split.geometry.single())
            && self
                .session
                .as_ref()
                .is_some_and(|session| session.split_layout().collapsed.is_none())
    }

    /// Source type for paired reading. Only the document view with a visible
    /// pair adapts; every other surface keeps [`tokens::CODE`]. The width comes
    /// from the frame, never from persisted state, and the reference stays the
    /// fit width so the wheel cannot rewrap the source.
    pub(in crate::app) fn paired_code_size(&self) -> f32 {
        if self.center_view != CenterView::Document || !self.both_panes_visible() {
            return tokens::CODE;
        }
        let Some(pair) = self.reading_pair.as_ref() else {
            return tokens::CODE;
        };
        let paper = pair.paper_pane_width();
        let room = pair.split.geometry.width - paper - pair.split.wire_gap;
        let available = f32::from(room.max(px(0.)));
        let reference = if self.tex.open {
            let Some(width) = self.tex.paired_type_width() else {
                return tokens::CODE;
            };
            width
        } else {
            f32::from(crate::app::pdf::zoom::width(paper, 1.))
        };
        paired_code_size_for(reference, available)
    }

    /// The seam shelf only exists on a wide, uncollapsed, paired PDF split
    /// where two 52 DIP targets fit between the panes. Every other layout keeps
    /// the toolbar controls, so the same commands are never shown twice.
    pub(in crate::app) fn tool_shelf_visible(&self) -> bool {
        self.center_view == CenterView::Document
            && !self.tex.open
            && self.both_panes_visible()
            && self
                .document
                .as_ref()
                .is_some_and(|document| document.pdf.is_some())
            && self
                .session
                .as_ref()
                .is_some_and(|session| session.stroke_mode() != heron_app::StrokeMode::Hidden)
            && self
                .reading_pair
                .as_ref()
                .is_some_and(|pair| pair.split.wire_gap >= px(126.))
    }

    fn shelf_icon(&self, index: usize) -> Option<AnyElement> {
        let pack = self.tool_library[index].pack.as_ref()?;
        Some(
            gpui::img(pack.icons[index].clone())
                .w(px(46.))
                .h(px(36.))
                .object_fit(gpui::ObjectFit::Contain)
                .into_any_element(),
        )
    }

    /// One unboxed shelf at the top of the gap: scissors cut the PDF page and
    /// the buckle arms the tie gesture. The active command carries a thin
    /// underline; both keep the pair bar's debug selectors for the E2E checks.
    pub(in crate::app) fn tool_shelf(
        &self,
        paper: gpui::Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.tool_shelf_visible() {
            return div().into_any_element();
        }
        let cutting = self.shelf_cutting();
        let (armed, count) = self.tying_shelf_state().unwrap_or((false, 0));
        let cut_tip = if cutting {
            "取消剪开"
        } else {
            "剪开论文，插入 LaTeX"
        }
        .to_string();
        let tie_tip = if !armed {
            "扎带 · 逐条点选或竖划多条线".to_string()
        } else if count >= 2 {
            format!("点击扎紧 {count} 条线 · Esc 取消")
        } else {
            format!("已选 {count} 条 · 再次点选可移除")
        };

        let cut_fallback = div()
            .text_size(px(15.))
            .text_color(gpui::rgb(tokens::MUTED))
            .child("剪刀")
            .into_any_element();
        let tie_fallback = div()
            .text_size(px(15.))
            .text_color(gpui::rgb(tokens::MUTED))
            .child("扎带")
            .into_any_element();

        let cut = div()
            .id("desk-shelf-cut")
            .occlude()
            .aria_label(cut_tip.clone())
            .debug_selector(|| "tex-cut".into())
            .flex()
            .items_center()
            .justify_center()
            .w(px(52.))
            .h(px(40.))
            .rounded(px(6.))
            .cursor_pointer()
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .hover(|style| style.bg(gpui::rgba(tokens::BORDER_RGBA)))
            .when(cutting, |style| {
                style.border_b_2().border_color(gpui::rgb(tokens::ACCENT))
            })
            .tooltip(move |_, cx| {
                cx.new(|_| crate::app::sidebar::NavigationTip(cut_tip.clone()))
                    .into()
            })
            .on_click(cx.listener(|app, _, _, cx| app.shelf_toggle_cut(cx)))
            .child(self.shelf_icon(0).unwrap_or(cut_fallback));

        let mut tie = div()
            .id("desk-shelf-tie")
            .occlude()
            .aria_label(tie_tip.clone())
            .debug_selector(|| "desk-lines-tie".into())
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .w(px(52.))
            .h(px(40.))
            .rounded(px(6.))
            .cursor_pointer()
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .hover(|style| style.bg(gpui::rgba(tokens::BORDER_RGBA)))
            .when(armed, |style| {
                style.border_b_2().border_color(gpui::rgb(tokens::ACCENT))
            })
            .tooltip(move |_, cx| {
                cx.new(|_| crate::app::sidebar::NavigationTip(tie_tip.clone()))
                    .into()
            })
            .on_click(cx.listener(|app, _, _, cx| app.toggle_tying(cx)))
            .child(self.shelf_icon(1).unwrap_or(tie_fallback));
        if armed && count > 0 {
            tie = tie.child(
                div()
                    .absolute()
                    .bottom(px(1.))
                    .right(px(2.))
                    .px(px(2.))
                    .rounded(px(3.))
                    .bg(gpui::rgb(tokens::PANEL))
                    .text_size(px(12.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(gpui::rgb(tokens::ACCENT))
                    .child(count.to_string()),
            );
        }

        div()
            .absolute()
            .left(paper - px(55.))
            .top(px(8.))
            .w(px(106.))
            .h(px(40.))
            .occlude()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.))
            .child(cut)
            .child(tie)
            .into_any_element()
    }

    pub(in crate::app) fn render_split_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let sidebar = self.sidebar_width(window);
        let dragging = self.panel_gesture_active();
        let dock = self.mcp_ui.open;
        let Some(pair) = &mut self.reading_pair else {
            return div().into_any_element();
        };
        let previous = pair.split.inspector;
        let geometry = Geometry::workspace(window.viewport_size(), dock, pair, sidebar, dragging);
        let lost_sidebar = !pair.sidebar_visible()
            && (self.outline_focus.is_focused(window)
                || self.sidebar.handle_focused(window)
                || self.sidebar.relation_focus.is_focused(window));
        let lost_inspector = previous != Inspector::Hidden
            && !pair.inspector_visible()
            && pair.split.inspector_focus.contains_focused(window, cx);
        if pair.split.geometry != geometry && pair.split.press.is_some() {
            self.cancel_split(cx);
        }
        let (Some(pair), Some(session)) = (&mut self.reading_pair, &self.session) else {
            return div().into_any_element();
        };
        pair.split.geometry = geometry;
        let mut columns = pair
            .split
            .columns(session.split_layout(), self.editor_focus.is_focused(window));
        let triple = self
            .tex
            .resolve_columns(geometry.width)
            .filter(|_| columns.hidden.is_none());
        self.tex.set_columns(triple);
        if let Some(widths) = triple {
            columns.paper = widths.pair;
        }
        let gap = pair.split.gap_for(
            geometry.width,
            columns.paper,
            triple.is_some(),
            columns.hidden,
        );
        pair.split.wire_gap = gap;
        let paper_width = if columns.hidden.is_none() {
            columns.paper - px(1.) - gap * 0.5
        } else {
            columns.paper
        };
        pair.split
            .reflow_page(paper_width, &pair.anchors.scroll, self.pdf_zoom.factor());
        if lost_sidebar {
            self.code_outline.clear_input_focus();
        }
        if lost_sidebar || lost_inspector {
            self.restore_pair_edit_focus(window, cx);
        }
        let pair = self.reading_pair.as_ref().unwrap();
        let split = &pair.split;
        let mut workspace = div()
            .relative()
            .flex()
            .flex_row()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .overflow_hidden()
            .child(self.sticky_capture(geometry.left, geometry.width, cx));
        if geometry.left > px(0.) {
            workspace = workspace.child(self.render_sidebar(geometry.left, cx));
        }
        if columns.hidden == Some(CollapsedPane::Paper) {
            workspace = workspace.child(split.restore_strip(CollapsedPane::Paper, window, cx));
        } else {
            workspace = workspace.child(
                div()
                    .flex_none()
                    .flex()
                    .h_full()
                    .w(paper_width)
                    .min_w(px(0.))
                    .overflow_hidden()
                    .child(self.render_center(window, cx)),
            );
        }
        if gap > px(0.) {
            workspace = workspace.child(split.gap_lane(gap, cx));
        }
        if columns.hidden == Some(CollapsedPane::Source) {
            workspace = workspace.child(split.restore_strip(CollapsedPane::Source, window, cx));
        } else {
            workspace = workspace.child(self.render_source_pane(cx));
        }
        if let Some(widths) = triple {
            workspace = workspace
                .children(self.render_pair_wires(cx))
                .child(self.tex_dividers(widths, geometry.left, cx));
        } else if columns.hidden.is_none() {
            let entity = cx.entity();
            workspace = workspace
                .child(split.handle(columns.paper, window, cx))
                .children(split.guide())
                .children(self.render_pair_wires(cx))
                .child(
                    gpui::canvas(
                        |_, _, _| (),
                        move |_, _, window, cx| {
                            if entity.read(cx).pressing_split() {
                                window.set_window_cursor_style(gpui::CursorStyle::ResizeColumn);
                            }
                            Self::capture_split(entity.clone(), window);
                        },
                    )
                    .absolute()
                    .size_full(),
                )
                .child(split.seam_core(columns.paper, cx))
                .child(self.tool_shelf(geometry.left + columns.paper, cx));
        }
        let paper_visible = columns.hidden != Some(CollapsedPane::Paper);
        let right = geometry.width;
        let seam = if paper_visible {
            columns.paper
        } else {
            px(RESTORE_WIDTH)
        };
        workspace = workspace.child(self.sticky_pins(geometry.left, right, seam, cx));
        if self.editing_paper_note() {
            let (offset, width) = if self.editing_source_sticky() {
                if columns.hidden != Some(CollapsedPane::Source) && right - seam >= px(160.) {
                    (seam, right - seam)
                } else {
                    (px(0.), right)
                }
            } else if paper_visible {
                (px(0.), paper_width.min(right))
            } else {
                (px(0.), right)
            };
            workspace = workspace.children(self.render_paper_note_editor(
                geometry.left + offset,
                width,
                paper_visible,
                cx,
            ));
        }
        if pair.inspector_visible() {
            workspace = workspace.child(
                div()
                    .id("desk-pair-inspector")
                    .debug_selector(|| "desk-pair-inspector".into())
                    .track_focus(&split.inspector_focus)
                    .flex_none()
                    .w(px(tokens::INSPECTOR_WIDTH))
                    .h_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .border_l_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .bg(rgb(tokens::PANEL))
                    .occlude()
                    .when_some(self.inspector_stickies(cx), |panel, notes| {
                        panel.child(notes)
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_hidden()
                            .child(self.render_pair_inspector(window, cx)),
                    ),
            );
        }
        if split.drawer {
            workspace = workspace.child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .h_full()
                    .flex()
                    .occlude()
                    .shadow_lg()
                    .child(self.render_sidebar(
                        sidebar.unwrap_or(px(if self.has_relation_tab() {
                            tokens::INSPECTOR_WIDTH
                        } else {
                            tokens::SIDEBAR_WIDTH
                        })),
                        cx,
                    )),
            );
        }
        workspace.into_any_element()
    }
}

impl Split {
    /// Neutral dotted breathing room between the document and its source. The
    /// canvas paints faint 1 DIP dots on a 16 DIP grid instead of adding child
    /// elements per dot, and the thin side rules keep the gap readable as a
    /// seam. The grip on the right edge adjusts the strip width.
    fn gap_lane(&self, gap: Pixels, cx: &mut Context<HeronApp>) -> impl IntoElement {
        let dot = rgba((tokens::BORDER_RGBA & 0xffff_ff00) | 0x66);
        div()
            .id("desk-pair-gap")
            .debug_selector(|| "desk-pair-gap".into())
            .flex_none()
            .flex()
            .h_full()
            .w(gap)
            .overflow_hidden()
            .bg(rgb(0xf8f9f7))
            .border_l_1()
            .border_r_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let step = 16.;
                        let origin_x = f32::from(bounds.origin.x);
                        let origin_y = f32::from(bounds.origin.y);
                        let end_x = origin_x + f32::from(bounds.size.width);
                        let end_y = origin_y + f32::from(bounds.size.height);
                        let mut y = origin_y + step * 0.5;
                        while y < end_y {
                            let mut x = origin_x + step * 0.5;
                            while x < end_x {
                                window.paint_quad(gpui::fill(
                                    gpui::Bounds {
                                        origin: gpui::point(px(x), px(y)),
                                        size: gpui::size(px(1.), px(1.)),
                                    },
                                    dot,
                                ));
                                x += step;
                            }
                            y += step;
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(self.gap_grip(cx))
    }

    /// Small draggable grip on the right edge of the strip. It only claims the
    /// top 44 DIP, so ports and wires farther down keep their own clicks, and a
    /// double click restores the automatic width.
    fn gap_grip(&self, cx: &mut Context<HeronApp>) -> impl IntoElement {
        div()
            .id("desk-pair-gap-grip")
            .debug_selector(|| "desk-pair-gap-grip".into())
            .role(gpui::Role::Button)
            .aria_label("调整连线条宽度，双击恢复自动")
            .group("desk-pair-gap-grip")
            .absolute()
            .top(px(0.))
            .right(px(0.))
            .w(px(6.))
            .h(px(44.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_col_resize()
            .hover(|style| style.bg(rgba((tokens::ACCENT << 8) | 0x22)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, event: &gpui::MouseDownEvent, window, cx| {
                    app.start_gap_split(event, window, cx);
                }),
            )
            .child(
                div()
                    .w(px(3.))
                    .h(px(18.))
                    .rounded_full()
                    .bg(rgb(tokens::DISABLED)),
            )
            .child(
                div()
                    .absolute()
                    .top(px(46.))
                    .right(px(2.))
                    .w(px(148.))
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .bg(rgb(tokens::TEXT))
                    .text_color(rgb(tokens::PANEL))
                    .text_size(px(tokens::CAPTION))
                    .opacity(0.)
                    .group_hover("desk-pair-gap-grip", |style| style.opacity(1.))
                    .child("拖动调宽 · 双击恢复"),
            )
    }
}

impl Split {
    /// 分隔条可拖热区：接缝 ±2px 始终最上层。分隔条是界面 chrome，不参与
    /// 「端口 > 把手 > 框体 > 空白」这套内容命中（design/s3 §六，PM 已裁）。
    fn seam_core(&self, width: Pixels, cx: &mut Context<HeronApp>) -> impl IntoElement {
        div()
            .id("desk-split-core")
            .debug_selector(|| "desk-split-core".into())
            .absolute()
            .left(self.geometry.left + width - px(2.))
            .top(px(0.))
            .w(px(4.))
            .h_full()
            .cursor_col_resize()
            .hover(|style| style.bg(rgba((tokens::ACCENT << 8) | 0x22)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, event: &gpui::MouseDownEvent, window, cx| {
                    // 端口命中热区内让位给端口：不 start_split、不 stop_propagation，事件冒泡到端口层。
                    if app.port_hit_at(event.position) {
                        return;
                    }
                    app.start_split(event, None, window, cx);
                }),
            )
    }

    fn handle(
        &self,
        width: Pixels,
        window: &Window,
        cx: &mut Context<HeronApp>,
    ) -> impl IntoElement {
        let active = self.focus.is_focused(window);
        div()
            .id("desk-split")
            .debug_selector(|| "desk-split".into())
            .child({
                let entity = cx.entity();
                gpui::canvas(
                    move |bounds, _, cx| {
                        let app = entity.read(cx);
                        if app.collecting_sticky_obstacles() {
                            app.record_sticky_obstacle(bounds);
                        }
                    },
                    |_, _, _, _| (),
                )
                .absolute()
                .size_full()
            })
            .absolute()
            .left(self.geometry.left + width - px(3.))
            .top(px(0.))
            .w(px(6.))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .track_focus(&self.focus)
            .cursor_col_resize()
            .hover(|style| style.bg(rgba((tokens::ACCENT << 8) | 0x22)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, event, window, cx| {
                    app.start_split(event, None, window, cx);
                }),
            )
            .child(div().w(px(3.)).h(px(26.)).rounded_full().bg(rgb(if active {
                tokens::ACCENT
            } else {
                tokens::DISABLED
            })))
    }

    fn restore_strip(
        &self,
        hidden: CollapsedPane,
        _window: &Window,
        cx: &mut Context<HeronApp>,
    ) -> impl IntoElement {
        let (arrow, name) = match hidden {
            CollapsedPane::Paper => ("›", ["原", "文"]),
            CollapsedPane::Source => ("‹", ["代", "码"]),
        };
        let button = div()
            .id("desk-restore-split")
            .debug_selector(|| "desk-restore-split".into())
            .role(gpui::Role::Button)
            .aria_label(if hidden == CollapsedPane::Paper {
                "展开原文"
            } else {
                "展开代码"
            })
            .flex_none()
            .w(px(RESTORE_WIDTH))
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(tokens::GRID))
            .cursor_pointer()
            .bg(rgb(tokens::BG))
            .text_size(px(tokens::CAPTION))
            .text_color(rgb(tokens::MUTED))
            .hover(|style| {
                style
                    .bg(rgb(tokens::ACCENT_SOFT))
                    .text_color(rgb(tokens::ACCENT))
            })
            .child(div().text_size(px(tokens::TITLE)).child(arrow))
            .children(name);
        crate::app::design::controls::press_button(
            button,
            cx.listener(|app, _: &gpui::ClickEvent, window, cx| app.restore_split(window, cx)),
        )
        .with_focus_handle(self.focus.clone())
    }

    fn guide(&self) -> Option<AnyElement> {
        let press = self.press.as_ref()?;
        let position = press.guide?;
        let geometry = self.geometry;
        let target = geometry.target(position, 0.5);
        let width = geometry.paper(target.ratio);
        let (offset, label) = if let Some(side) = target.collapsed {
            let label = match side {
                CollapsedPane::Paper => "松开收起原文",
                CollapsedPane::Source => "松开收起代码",
            };
            (
                (position - geometry.left).clamp(px(4.), geometry.width - px(4.)),
                label.to_owned(),
            )
        } else {
            let percent = ((width / geometry.width) * 100.).round() as u32;
            (width, format!("原文 {percent}% · 代码 {}%", 100 - percent))
        };
        let hint = (offset - px(74.)).clamp(px(0.), geometry.width - px(148.));
        Some(
            div()
                .absolute()
                .left(geometry.left + offset - px(1.))
                .top(px(0.))
                .debug_selector(|| "desk-split-guide".into())
                .h_full()
                .w(px(2.))
                .bg(rgb(tokens::ACCENT))
                .child(
                    div()
                        .absolute()
                        .top(press.hint_top())
                        .left(hint - offset)
                        .w(px(148.))
                        .h(px(26.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(tokens::CONTROL_RADIUS))
                        .bg(rgb(tokens::TEXT))
                        .text_color(rgb(tokens::PANEL))
                        .text_size(px(tokens::CAPTION))
                        .child(label),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod paired_type_tests {
    use super::*;

    #[test]
    fn narrow_reference_keeps_the_default_size() {
        assert_eq!(paired_code_size_for(0., 2000.), tokens::CODE);
        assert_eq!(paired_code_size_for(799.9, 2000.), tokens::CODE);
        assert_eq!(paired_code_size_for(800., 2000.), tokens::CODE);
    }

    #[test]
    fn wide_reference_reaches_and_holds_the_cap() {
        assert_eq!(paired_code_size_for(1100., 5000.), PAIRED_MAX);
        assert_eq!(paired_code_size_for(1600., 5000.), PAIRED_MAX);
        assert_eq!(paired_code_size_for(f32::MAX, f32::MAX), PAIRED_MAX);
    }

    #[test]
    fn ramp_is_monotonic_and_quantized_to_half_points() {
        let mut previous = tokens::CODE;
        let mut width = 0.;
        while width <= 1600. {
            let size = paired_code_size_for(width, 4000.);
            assert!(size >= previous, "{width} regressed");
            assert!(
                (tokens::CODE..=PAIRED_MAX).contains(&size),
                "{size} escaped"
            );
            assert!(
                ((size - tokens::CODE) / PAIRED_STEP % 1.).abs() < f32::EPSILON,
                "{size} is off the half-point ramp"
            );
            previous = size;
            width += 7.;
        }
    }

    #[test]
    fn available_source_width_wins_over_the_reference() {
        assert_eq!(paired_code_size_for(1200., 650.), tokens::CODE);
        assert_eq!(paired_code_size_for(1200., 900.), 13.5);
        assert_eq!(
            paired_code_size_for(1200., 900.),
            paired_code_size_for(900., 2000.)
        );
    }
}

#[cfg(test)]
mod panel_tests {
    use super::*;
    use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
    use gpui::{TestAppContext, VisualTestContext};

    fn divider(view: &mut VisualTestContext) -> Pixels {
        view.run_until_parked();
        view.debug_bounds("desk-split").unwrap().center().x
    }

    #[gpui::test]
    fn panel_toggles_preserve_dirty_selection_and_align_viewports(cx: &mut TestAppContext) {
        let fixture = setup_pdf_project(false);
        let (app, view) =
            cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
        view.simulate_resize(size(px(1920.), px(1080.)));
        app.update_in(view, |app, _, cx| {
            app.open_document("papers/fixture.pdf", cx)
        });
        pump_visual_until(view, &app, |app| page_loaded(app, 0));
        click(view, "desk-edit-source");
        click(view, "desk-toggle-inspector");
        view.simulate_input("draft ");
        view.simulate_keystrokes("shift-left");
        let initial = app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().selection());
        assert_ne!(initial.start, initial.end);
        let layout = app.read_with(&*view, |app, _| {
            app.session.as_ref().unwrap().split_layout()
        });
        assert_eq!(divider(view), px(928.));
        for (toggle, expected, inspector) in [
            ("desk-toggle-inspector", 1072., false),
            ("desk-toggle-sidebar", 960., false),
            ("desk-toggle-inspector", 816., true),
            ("desk-toggle-sidebar", 928., true),
        ] {
            click(view, toggle);
            assert_eq!(divider(view), px(expected));
            let top = view.debug_bounds("desk-top-bar").unwrap().bottom();
            let pdf = view.debug_bounds("pdf-scroll").unwrap();
            let editor = view.debug_bounds("editor-scroll").unwrap();
            assert_eq!(top, px(tokens::TOPBAR_HEIGHT + tokens::BAR));
            assert_eq!(pdf.top(), top);
            assert_eq!(editor.top(), top);
            let gap = view.debug_bounds("desk-pair-gap").unwrap();
            assert_eq!(gap.left(), pdf.right());
            assert_eq!(editor.left(), gap.right() + px(1.));
            let midpoint = gap.left() + gap.size.width * 0.5;
            assert!((divider(view) - midpoint - px(1.)).abs() <= px(1.));
            let panel = view.debug_bounds("desk-pair-inspector");
            assert_eq!(panel.is_some(), inspector);
            if let Some(panel) = panel {
                assert_eq!(panel.left(), editor.right());
                assert_eq!(panel.size.width, px(tokens::INSPECTOR_WIDTH));
            }
            app.update_in(view, |app, window, _| {
                let editor = app.editor.as_ref().unwrap();
                assert_eq!(app.session.as_ref().unwrap().split_layout(), layout);
                assert!(app.editor_focus.is_focused(window));
                assert!(editor.dirty() && editor.text().contains("draft "));
                assert_eq!(editor.selection(), initial);
            });
        }
        app.update_in(view, |app, _, _| app.editor_marked_range = Some(0..1));
        click(view, "desk-associations");
        click(view, "desk-toggle-sidebar");
        assert_eq!(divider(view), px(928.));
        app.update_in(view, |app, window, _| {
            assert_eq!(app.editor_marked_range.take(), Some(0..1));
            assert!(app.editor_focus.is_focused(window));
            assert_eq!(app.editor.as_ref().unwrap().selection(), initial);
        });
        view.simulate_resize(size(px(1366.), px(768.)));
        assert_eq!(divider(view), px(651.));
        assert!(view.debug_bounds("desk-pair-inspector").is_some());
        click(view, "desk-toggle-inspector");
        assert!(view.debug_bounds("desk-pair-inspector").is_none());
        click(view, "desk-toggle-inspector");
        let drawer = view.debug_bounds("desk-pair-inspector").unwrap();
        let under = view.debug_bounds("editor-scroll").unwrap();
        assert!(under.right() <= drawer.left());
        view.simulate_click(drawer.center(), gpui::Modifiers::none());
        view.run_until_parked();
        app.update_in(view, |app, window, _| {
            assert_eq!(app.editor.as_ref().unwrap().selection(), initial);
            let split = &app.reading_pair.as_ref().unwrap().split;
            assert_eq!(split.inspector, Inspector::Drawer);
            assert!(split.inspector_focus.is_focused(window));
        });
        view.simulate_keystrokes("escape");
        assert_eq!(divider(view), px(795.));
        assert!(view.debug_bounds("desk-pair-inspector").is_none());
        app.update_in(view, |app, window, _| {
            assert!(app.editor_focus.is_focused(window));
            assert_eq!(app.editor.as_ref().unwrap().selection(), initial);
        });
        view.simulate_resize(size(px(1920.), px(1080.)));
        assert_eq!(divider(view), px(1072.));
        click(view, "sidebar-width");
        app.update_in(view, |app, window, _| {
            assert!(app.sidebar.handle_focused(window));
        });
        click(view, "desk-toggle-sidebar");
        assert_eq!(divider(view), px(960.));
        assert!(view.debug_bounds("sidebar-width").is_none());
        app.update_in(view, |app, window, _| {
            assert!(!app.sidebar.handle_focused(window));
            assert!(app.editor_focus.is_focused(window));
            let editor = app.editor.as_ref().unwrap();
            assert!(editor.dirty() && editor.text().contains("draft "));
            assert_eq!(editor.selection(), initial);
        });
    }
}
