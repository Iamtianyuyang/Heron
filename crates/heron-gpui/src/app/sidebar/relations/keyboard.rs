use super::*;

impl State {
    fn step(&mut self, key: &str, session: &ProjectSession) {
        let code_count = self.current().map_or(0, |p| p.links.len());
        let step = |n: usize, count: usize| match key {
            "up" => n.saturating_sub(1),
            "down" => (n + 1).min(count.saturating_sub(1)),
            "home" => 0,
            "end" => count.saturating_sub(1),
            _ => n,
        };
        self.cursor = match self.cursor {
            Cursor::Paper(n) if key == "right" && self.active == Some(n) && code_count > 0 => {
                Cursor::Code(self.selected_code(session).unwrap_or_default())
            }
            Cursor::Paper(n) => Cursor::Paper(step(n, self.passages.len())),
            Cursor::Code(_) if key == "left" || code_count == 0 => {
                Cursor::Paper(self.active.unwrap_or_default())
            }
            Cursor::Code(n) => Cursor::Code(step(n, code_count)),
        };
        match self.cursor {
            Cursor::Paper(n) => {
                if let Some(p) = self.passages.get(n) {
                    self.scroll
                        .scroll_to_item(p.row, gpui::ScrollStrategy::Nearest);
                }
            }
            Cursor::Code(n) => self
                .code_scroll
                .scroll_to_item(n, gpui::ScrollStrategy::Nearest),
        }
    }
}

impl HeronApp {
    pub(super) fn relation_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.sidebar.relation_focus.is_focused(window) || event.keystroke.modifiers.modified() {
            return;
        }
        let Some(session) = &self.session else { return };
        let state = &mut self.sidebar.relations;
        let key = event.keystroke.key.as_str();
        match key {
            "enter" | "space" => {
                let cursor = state.cursor;
                self.activate_relation(cursor, true, window, cx);
            }
            "up" | "down" | "right" | "left" | "home" | "end" => state.step(key, session),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn activate_relation(
        &mut self,
        cursor: Cursor,
        keyboard: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = &self.session else { return };
        let state = &self.sidebar.relations;
        if state
            .key
            .as_ref()
            .is_none_or(|(v, _)| *v != Version::current(session))
        {
            return;
        }
        let (passage, n) = match cursor {
            Cursor::Paper(i) => {
                let Some(passage) = state.passages.get(i) else {
                    return;
                };
                let at = (state.active == Some(i))
                    .then(|| state.selected_code(session))
                    .flatten();
                (passage, at.unwrap_or_default())
            }
            Cursor::Code(i) => {
                let Some(passage) = state.current() else {
                    return;
                };
                (passage, i)
            }
        };
        let id = session.registry().file.regions[passage.region].id.clone();
        let target = passage
            .links
            .get(n)
            .and_then(|index| Hit::at(session, passage.region, *index));
        if let Some(hit) = target {
            self.navigate_association(hit, Some(window), cx);
        } else if matches!(cursor, Cursor::Paper(_))
            && passage.links.is_empty()
            && !self.guard_navigation_composition(window, cx)
            && !self.guard_file_composition(cx)
        {
            self.select_region(&id, cx);
            if self.selected_region.as_ref() == Some(&id) {
                self.dismiss_pair_drawer(cx);
            }
        }
        if self.selected_region.as_ref() == Some(&id) {
            self.sidebar.relations.cursor = cursor;
            if keyboard
                && self
                    .reading_pair
                    .as_ref()
                    .is_some_and(|p| p.sidebar_visible())
                && !self.search_open
            {
                window.focus(&self.sidebar.relation_focus, cx);
            }
        }
        cx.notify();
    }
}
