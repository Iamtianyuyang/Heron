use super::*;

type LabelBounds = std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<Pixels>>>>;

pub(super) fn track(content: gpui::Div, enabled: bool) -> (gpui::Div, Option<LabelBounds>) {
    if !enabled {
        return (content, None);
    }
    let bounds = LabelBounds::default();
    let position = bounds.clone();
    let content = content.on_children_prepainted(move |children, _, _| {
        position.set(children.last().copied());
    });
    (content, Some(bounds))
}

pub(super) fn traverse(event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut gpui::App) {
    let modifiers = event.keystroke.modifiers;
    if event.keystroke.key != "tab"
        || modifiers.control
        || modifiers.platform
        || modifiers.alt
        || window.default_prevented()
    {
        return;
    }
    if modifiers.shift {
        window.focus_prev(cx);
    } else {
        window.focus_next(cx);
    }
    cx.stop_propagation();
}

impl Controls<'_> {
    pub(super) fn pinned_commands(
        &self,
        window: &Window,
        cx: &mut Context<HeronApp>,
    ) -> Option<gpui::Div> {
        let pair = self.app.reading_pair.as_ref()?;
        let pinned = &pair.navigator.inspector.pinned;
        pinned.replace(None);
        let details = self.details?;
        if !pair.inspector_docked()
            || window.viewport_size().height < px(720.)
            || self.guard.is_some()
            || !self.app.inspector_allowed(Action::Note, self.details)
            || details
                .link
                .is_some_and(|link| self.app.parameter_mark(&link.id).is_some())
        {
            return None;
        }
        let commands = self.commands(details, cx)?;
        pinned.replace(Some(self.event.clone()?));
        Some(commands.px(px(4. * GRID)))
    }
}

impl HeronApp {
    pub(in crate::app::reading_pair) fn inspector_owns_actions(&self) -> bool {
        let Some(pair) = &self.reading_pair else {
            return false;
        };
        pair.inspector_docked()
            && pair
                .navigator
                .inspector
                .pinned
                .borrow()
                .as_ref()
                .is_some_and(|event| self.inspector_event_current(event))
    }
}
