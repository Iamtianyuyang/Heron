use super::*;
use crate::app::design::tokens;
use layout::RESTORE_WIDTH;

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
        let paper_width = if columns.hidden.is_none() {
            columns.paper - px(1.)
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
                .child(split.seam_core(columns.paper, cx));
        }
        let paper_visible = columns.hidden != Some(CollapsedPane::Paper);
        let right = if split.inspector == Inspector::Drawer {
            (geometry.width - px(tokens::INSPECTOR_WIDTH)).max(px(0.))
        } else {
            geometry.width
        };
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
                    .when(split.inspector == Inspector::Drawer, |panel| {
                        panel.absolute().right(px(0.)).top(px(0.)).shadow_lg()
                    })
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
            assert_eq!(pdf.right() + px(1.), px(expected));
            assert_eq!(editor.left(), px(expected));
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
        assert_eq!(divider(view), px(795.));
        assert!(view.debug_bounds("desk-pair-inspector").is_some());
        click(view, "desk-toggle-inspector");
        assert!(view.debug_bounds("desk-pair-inspector").is_none());
        click(view, "desk-toggle-inspector");
        let drawer = view.debug_bounds("desk-pair-inspector").unwrap();
        let under = view.debug_bounds("editor-scroll").unwrap();
        assert!(under.contains(&drawer.center()));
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
