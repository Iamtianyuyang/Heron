use super::*;
use gpui_component::input::{default_context_menu, Editor, Redo, Replace, Search, Undo};

impl HeronApp {
    fn capture_composing_action<Action>(
        &mut self,
        _: &Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.guard_component_composition(cx) {
            self.focus_source(window, cx);
            cx.stop_propagation();
        }
    }

    fn dispatch_source_history(
        &mut self,
        action: impl gpui::Action,
        fallback: fn(&mut Self, &mut Window, &mut Context<Self>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if (self.component.is_none() && !self.standalone_source())
            || !self.editing
            || self.center_view != CenterView::Document
            || self.inspector_edit.is_some()
            || self.search_open
            || self.mcp_ui.field.active.is_some()
        {
            return false;
        }
        self.focus_source(window, cx);
        if self.guard_file_composition(cx) {
            return true;
        }
        if self.component.is_some() {
            window.dispatch_action(Box::new(action), cx);
        } else {
            fallback(self, window, cx);
        }
        true
    }

    pub(in crate::app) fn undo_toolbar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dispatch_source_history(Undo, Self::undo_editor, window, cx) {
            self.undo_action(cx);
        }
    }

    pub(in crate::app) fn redo_toolbar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dispatch_source_history(Redo, Self::redo_editor, window, cx) {
            self.redo_action(cx);
        }
    }
}

impl Component {
    pub(in crate::app) fn view(&self, font_size: f32, cx: &mut Context<HeronApp>) -> AnyElement {
        let menu_state = self.state.clone();
        let paste_state = self.state.clone();
        let app = cx.weak_entity();
        let editor = Editor::new(&self.state)
            .aria_label("Python 源码")
            .appearance(false)
            .bordered(false)
            .font_family(code_font())
            .text_size(px(font_size))
            .line_height(px(crate::app::design::tokens::source_leading(font_size)))
            .h(relative(1.))
            .context_menu(move |menu, _, cx| {
                let menu = menu
                    .menu("撤销", Box::new(Undo))
                    .menu("重做", Box::new(Redo))
                    .separator();
                default_context_menu(menu, menu_state.read(cx).context_menu_capabilities())
            })
            .on_paste(move |item, window, cx| {
                let Some(text) = item.text() else {
                    return false;
                };
                if text.contains(['\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}']) {
                    let _ = app.update(cx, |app, cx| {
                        app.status = Status {
                            tone: Tone::Warn,
                            message: "粘贴内容包含不支持的换行符，未修改源码".into(),
                        };
                        cx.notify();
                    });
                    return true;
                }
                if !paste_state.read(cx).focus_handle(cx).is_focused(window) || !text.contains('\r')
                {
                    return false;
                }
                let count = paste_state.read(cx).selections().len();
                if count > 1
                    && text.split_terminator('\n').count() == count
                    && !text.replace("\r\n", "\n").contains('\r')
                {
                    return false;
                }
                paste_state.update(cx, |state, cx| {
                    state.replace(normalize_line_endings(&text, false), window, cx)
                });
                true
            });
        div()
            .id("editor-scroll")
            .key_context("HeronSource")
            .debug_selector(|| "editor-scroll".to_string())
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_hidden()
            .capture_action(cx.listener(HeronApp::capture_composing_action::<Search>))
            .capture_action(cx.listener(HeronApp::capture_composing_action::<Replace>))
            .capture_action(cx.listener(HeronApp::capture_composing_action::<Undo>))
            .capture_action(cx.listener(HeronApp::capture_composing_action::<Redo>))
            .on_action(|_: &Undo, _, cx| cx.stop_propagation())
            .on_action(|_: &Redo, _, cx| cx.stop_propagation())
            .relative()
            .child({
                let entity = cx.entity();
                gpui::canvas(
                    move |bounds, window, cx| {
                        entity.read(cx).record_sticky_component(bounds, window, cx);
                    },
                    |_, _, _, _| (),
                )
                .absolute()
                .size_full()
            })
            .child(editor)
            .into_any_element()
    }
}
