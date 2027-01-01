//! `app.rs` 拆出的帧渲染与退出。

use super::*;

impl Render for HeronApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(debug_assertions)]
        if let Some(probe) = self.drag_cache_probe() {
            probe.roots.inc();
            if window.is_window_hovered() {
                probe.roots_hovered.inc();
            }
        }
        self.expire_close_draft(cx);
        self.expire_sticky_gesture(cx);
        self.refresh_changed_associations(cx);
        if !self.boot_focus {
            self.boot_focus = true;
            if window.focused(cx).is_none() {
                window.focus(&self.root_focus, cx);
            }
        }
        self.numerals.inherit(window.text_style().font_features);
        self.prepare_tex(window, cx);
        self.prepare_pair_motion(window, cx);
        self.prepare_pdf_selection(window, cx);
        self.prepare_paper_index();
        self.prepare_relations(window.viewport_size().height);
        let content = self.render_workspace(window, cx);
        div()
            .id("heron-root")
            .debug_selector(|| "heron-root".to_string())
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .font_family(ui_font())
            .track_focus(&self.root_focus)
            .capture_any_mouse_down(cx.listener(|app, _, _, cx| app.interrupt_pair_motion(cx)))
            .when(self.sidebar_context_menu_open(), |root| {
                root.capture_key_down(cx.listener(Self::on_sidebar_context_menu_key))
            })
            .capture_key_down(cx.listener(|app, _, _, cx| app.interrupt_pair_motion(cx)))
            .capture_key_down(cx.listener(Self::tex_keys))
            .capture_key_down(cx.listener(Self::inline_actions_key))
            .capture_key_down(cx.listener(Self::on_desk_history_key_down))
            .capture_key_down(cx.listener(Self::on_sticky_key))
            .capture_key_down(cx.listener(Self::on_sidebar_drag_key))
            .capture_key_down(cx.listener(Self::on_split_key))
            .when(self.confirming_file_reload(), |root| {
                root.capture_key_down(cx.listener(|app, event: &gpui::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape"
                        && !app.search_open
                        && !app.pair_menu_open()
                        && !app.choosing_stroke()
                        && app.center_view == CenterView::Document
                        && app.confirming_file_reload()
                        && !app.guard_file_composition(cx)
                    {
                        app.cancel_file_reload(window, cx);
                        cx.stop_propagation();
                    }
                }))
            })
            .capture_key_down(|event, window, cx| {
                if event.keystroke.key == "f11" && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    if !event.is_held {
                        window.toggle_fullscreen();
                    }
                }
            })
            .when(self.research_copy_open(), |root| {
                root.capture_key_down(cx.listener(Self::on_research_copy_key))
            })
            .when(self.pair_menu_open(), |root| {
                root.capture_key_down(cx.listener(Self::on_pair_menu_key))
            })
            .when(self.shell_menu_open(), |root| {
                root.capture_key_down(cx.listener(Self::on_shell_menu_key))
            })
            .when(self.choosing_stroke(), |root| {
                root.capture_key_down(cx.listener(|app, event: &gpui::KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        app.close_stroke_menu(cx);
                        cx.stop_propagation();
                    }
                }))
            })
            .capture_key_down(cx.listener(|app, event: &gpui::KeyDownEvent, window, cx| {
                if app.handle_pdf_annotation_key(event, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(Self::on_root_key_down))
            .child(self.render_top_bar(window, cx))
            .child(content)
            .children(self.render_checkpoint_summary(cx))
            .child(self.render_status_bar(cx))
            .children(chrome::window_resize_handles(
                window,
                self.custom_title_bar(),
            ))
            .children(self.render_inline_actions(window, cx))
            .children(self.render_pair_menu(window.viewport_size().width, cx))
            .children(self.render_shell_menu(cx))
            .children(self.render_sidebar_context_menu(window, cx))
            .children(self.render_search_overlay(cx))
            .children(self.render_research_copy_dialog(cx))
    }
}
