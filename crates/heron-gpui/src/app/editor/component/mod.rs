use super::*;
use gpui::Focusable;
use gpui_component::input::{
    EditorState, InputEditsEvent, Position as EditorPosition, RopeExt, TabSize,
};
use gpui_component::{Theme, ThemeMode};
use heron_editor::ComponentEdit;

mod selection;
#[cfg(test)]
mod tests;
mod view;

pub(in crate::app) struct Component {
    pub(in crate::app) state: Entity<EditorState>,
    _edits: gpui::Subscription,
    _cursor: gpui::Subscription,
}

impl Component {
    pub(in crate::app) fn initialize(cx: &mut Context<HeronApp>) {
        if !cx.has_global::<Theme>() {
            gpui_component::init(cx);
            Theme::change(ThemeMode::Light, None, cx);
            Theme::update(cx, |theme| {
                theme.highlight_theme = syntax::editor_theme().clone()
            });
            #[cfg(not(target_os = "macos"))]
            cx.bind_keys([gpui::KeyBinding::new(
                "ctrl-shift-z",
                gpui_component::input::Redo,
                Some("HeronSource"),
            )]);
        }
    }

    fn new(source: String, window: &mut Window, cx: &mut Context<HeronApp>) -> Self {
        let state = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("python")
                .line_number(true)
                .indent_guides(true)
                .tab_size(TabSize {
                    tab_size: 4,
                    hard_tabs: false,
                })
                .soft_wrap(true)
                .default_value(source)
        });
        let edits = cx.subscribe_in(&state, window, HeronApp::component_edits);
        let cursor = cx.observe(&state, HeronApp::component_cursor);
        Self {
            state,
            _edits: edits,
            _cursor: cursor,
        }
    }

    pub(in crate::app) fn jump(&self, line: usize, cx: &mut Context<HeronApp>) {
        self.state.update(cx, |state, cx| {
            let target = EditorPosition::new(line as u32, 0);
            state.unfold_at(target, cx);
            let offset = state.text().position_to_offset(&target);
            state.set_selections(vec![(offset..offset, false)], cx);
        });
    }

    pub(in crate::app) fn focus(&self, window: &mut Window, cx: &mut Context<HeronApp>) {
        self.state.update(cx, |state, cx| state.focus(window, cx));
    }

    pub(in crate::app) fn checkpoint(&self, cx: &mut Context<HeronApp>) {
        self.state
            .update(cx, |state, cx| state.set_selections(state.selections(), cx));
    }
}

impl HeronApp {
    pub(in crate::app) fn guard_component_composition(&mut self, cx: &mut Context<Self>) -> bool {
        if !self
            .component
            .as_ref()
            .is_some_and(|component| component.state.read(cx).is_composing())
        {
            return false;
        }
        self.status = Status {
            tone: Tone::Warn,
            message: "请先完成输入法选字，或按 Esc 取消选字".into(),
        };
        cx.notify();
        true
    }

    pub(in crate::app) fn edit_selected_source(
        &mut self,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.center_view != CenterView::Document
            || self.reading_pair.is_some()
            || !self.document.as_ref().is_some_and(|doc| doc.path == path)
            || (!self.editor.as_ref().is_some_and(Syntax::uses_component)
                && !self.source_recovery.available(path))
        {
            return;
        }
        if !self.editing {
            self.start_editing(window, cx);
        } else {
            self.focus_source(window, cx);
        }
    }

    pub(in crate::app) fn start_component(
        &mut self,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.center_view != CenterView::Document || self.reading_pair.is_some() {
            return false;
        }
        if self.component.is_none() {
            let Some(editor) = self.editor.as_mut() else {
                return false;
            };
            if !Syntax::uses_component(editor) || !editor.enable_component_mirror() {
                return false;
            }
            self.component = Some(Component::new(editor.lf_text(), window, cx));
        }
        let Some(component) = &self.component else {
            return false;
        };
        let state = component.state.read(cx);
        if state.text().offset_to_point(state.cursor()).row != line {
            component.jump(line, cx);
        }
        component.focus(window, cx);
        self.component_cursor(component.state.clone(), cx);
        cx.notify();
        true
    }

    pub(in crate::app) fn focus_source(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(component) = &self.component {
            component.focus(window, cx);
        } else {
            window.focus(&self.editor_focus, cx);
            window.notify_text_input_changed(&self.editor_focus);
            window.notify_text_selection_changed(&self.editor_focus);
        }
    }

    fn owns_component(&self, state: &Entity<EditorState>) -> bool {
        self.component
            .as_ref()
            .is_some_and(|component| component.state == *state)
    }

    fn component_edits(
        &mut self,
        state: &Entity<EditorState>,
        event: &InputEditsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.owns_component(state) {
            return;
        }
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let edits = event.edits().iter().map(|(edit, after)| ComponentEdit {
            start: (edit.start_position.row, edit.start_position.column),
            end: (edit.old_end_position.row, edit.old_end_position.column),
            replacement: after.slice(edit.start_byte..edit.new_end_byte).to_string(),
        });
        if let Err(error) = editor.apply_component_edits(edits) {
            let source = editor.lf_text();
            state.update(cx, |state, cx| state.set_value(source, window, cx));
            self.status = Status {
                tone: Tone::Error,
                message: format!("未应用本次输入，已恢复上次内容并重置撤销历史：{error}"),
            };
        } else {
            self.component_cursor(state.clone(), cx);
            self.source_edited(cx);
        }
        cx.notify();
    }
}
