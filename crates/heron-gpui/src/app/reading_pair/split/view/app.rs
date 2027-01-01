use super::*;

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

    pub(super) fn shelf_icon(&self, index: usize) -> Option<AnyElement> {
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
