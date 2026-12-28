use super::*;

impl HeronApp {
    pub(in crate::app) fn focus_file_tree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.guard_file_composition(cx) {
            self.focus_source(window, cx);
            return;
        }
        window.focus(&self.tree.focus, cx);
        cx.notify();
    }

    pub(in crate::app) fn file_tree_focused(&self, window: &Window) -> bool {
        self.tree.focus.is_focused(window)
    }

    pub(super) fn activate_tree_row(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.guard_file_composition(cx) {
            self.focus_source(window, cx);
            return;
        }
        let Some(row) = self
            .tree
            .rows
            .get(index)
            .filter(|row| self.tree.selectable(row))
            .cloned()
        else {
            return;
        };
        if let Row::Entry(entry) = &row {
            if !entry.is_dir {
                if self.request_tex_file(&entry.path, cx) {
                    self.dismiss_pair_drawer(cx);
                    return;
                }
                if self.activate_file_with_drafts(&entry.path, window, cx) {
                    return;
                }
                if self.can_pair_source() && heron_app::has_cbm_source_extension(&entry.path) {
                    if self.open_tree_source(&entry.path, window, cx) {
                        self.dismiss_pair_drawer(cx);
                    }
                    return;
                }
                if self.guard_parked_source_drafts(cx) {
                    return;
                }
            }
        }
        self.tree.selected = Some(index);
        self.focus_file_tree(window, cx);
        self.tree.await_initial_document = false;
        match row {
            Row::Entry(entry) if entry.is_dir => {
                let path = &entry.path;
                self.tree.reveal = None;
                if self.tree.expanded.contains(path) {
                    self.tree.collapse(path);
                } else {
                    self.tree.expand(path);
                    if self
                        .tree
                        .directories
                        .get(path)
                        .is_some_and(|branch| branch.loaded)
                    {
                        self.tree.rebuild();
                    } else {
                        self.read_tree_page(path, None, cx);
                    }
                }
            }
            Row::Entry(entry) => {
                if self.component.is_none()
                    || !self
                        .document
                        .as_ref()
                        .is_some_and(|doc| doc.path == entry.path)
                {
                    self.open_document(&entry.path, cx);
                }
                self.edit_selected_source(&entry.path, window, cx);
                self.dismiss_pair_drawer(cx);
            }
            Row::Footer(path) => {
                let branch = &self.tree.directories[&path];
                let retry = branch.retry_child.clone();
                if let Some(child) = &retry {
                    if self.tree.reveal.is_none() {
                        self.tree.reveal = Some(child.clone());
                    }
                } else if branch.loaded && branch.skipped > 0 && branch.next.is_none() {
                    self.tree.directories.remove(&path);
                }
                self.read_tree_page(&path, retry, cx);
            }
        }
    }

    pub(super) fn on_tree_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.modifiers.modified() || !self.tree.focus.is_focused(window) {
            return;
        }
        let key = event.keystroke.key.as_str();
        let tree = &self.tree;
        let Some(index) = tree.selected else { return };
        let row = &tree.rows[index];
        let expanded = row
            .directory()
            .is_some_and(|path| tree.expanded.contains(path));
        let next = match key {
            "home" => tree.rows.iter().position(|row| tree.selectable(row)),
            "end" => tree.rows.iter().rposition(|row| tree.selectable(row)),
            "up" => (0..index)
                .rev()
                .find(|&target| tree.selectable(&tree.rows[target])),
            "down" => {
                (index + 1..tree.rows.len()).find(|&target| tree.selectable(&tree.rows[target]))
            }
            "left" if !expanded => tree.index_of(row.parent()),
            "right" if expanded => tree
                .rows
                .get(index + 1)
                .filter(|child| Some(child.parent()) == row.directory() && tree.selectable(child))
                .map(|_| index + 1),
            "right" if row.directory().is_none() => None,
            "left" | "right" | "enter" | "space" => {
                if !event.is_held {
                    self.activate_tree_row(index, window, cx);
                }
                None
            }
            _ => return,
        };
        if let Some(index) = next {
            self.tree.reveal = None;
            self.tree.select(index);
            cx.notify();
        }
        cx.stop_propagation();
    }
}
