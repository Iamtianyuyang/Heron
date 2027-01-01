use super::*;
use std::collections::HashMap;

/// Compute once per index so narrowing a filter never changes the identity of a row.
pub(in crate::app) fn duplicate_labels<'a>(
    modules: impl Iterator<Item = (&'a str, &'a str)>,
) -> HashMap<String, String> {
    let mut groups: HashMap<&str, Vec<&str>> = HashMap::new();
    for (name, path) in modules {
        groups.entry(name).or_default().push(path);
    }
    let mut labels = HashMap::new();
    for paths in groups.values().filter(|paths| paths.len() > 1) {
        let parent = |path: &'a str| path.rsplit_once('/').map_or(".", |(p, _)| p);
        for &path in paths {
            let folder = parent(path);
            let label = folder
                .rmatch_indices('/')
                .map(|(i, _)| &folder[i + 1..])
                .find(|suffix| {
                    !paths
                        .iter()
                        .any(|&other| other != path && Path::new(parent(other)).ends_with(suffix))
                })
                .unwrap_or(folder);
            labels.insert(path.to_owned(), label.to_owned());
        }
    }
    labels
}

impl AlgorithmUiState {
    fn visible(&self) -> Vec<&AlgorithmModule> {
        self.index.as_ref().map_or_else(Vec::new, |i| {
            filter_modules(&i.modules, &self.query, self.filter)
        })
    }

    fn extras(&self) -> usize {
        self.index
            .as_ref()
            .filter(|_| self.unregistered_open)
            .map_or(0, |i| i.unregistered.len())
    }

    // Empty-filter feedback and the indexing limit occupy separate rows but are
    // never selectable. The first extra row is the group title.
    fn extras_heading(&self, count: usize) -> usize {
        self.index.as_ref().map_or(0, |i| {
            count.max(usize::from(!i.modules.is_empty())) + usize::from(i.truncated_files > 0)
        })
    }

    pub(in crate::app) fn reset_list(&mut self) {
        self.extra_cursor = None;
        self.scroll.scroll_to_top_of_item(0);
    }
}

impl HeronApp {
    pub(in crate::app) fn toggle_algorithm_unregistered(&mut self, cx: &mut Context<Self>) {
        let ui = &mut self.algorithm_ui;
        ui.unregistered_open = !ui.unregistered_open;
        ui.extra_cursor = None;
        let visible = ui.visible();
        if ui.unregistered_open {
            ui.scroll
                .scroll_to_top_of_item(ui.extras_heading(visible.len()));
        } else {
            let target = visible
                .iter()
                .position(|m| ui.selected_id.as_deref() == Some(&m.id))
                .unwrap_or(0);
            ui.scroll.scroll_to_item(target);
        }
        cx.notify();
    }

    pub(in crate::app) fn on_module_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from_search = self.algorithm_focus.is_focused(window);
        let key = event.keystroke.key.as_str();
        let activate = matches!(key, "enter" | "space");
        if event.keystroke.modifiers.modified()
            || self.algorithm_ui.marked_range.is_some()
            || from_search && !matches!(key, "down" | "enter")
            || event.is_held && activate
        {
            return;
        }
        if key == "escape" {
            window.focus(&self.root_focus, cx);
            cx.stop_propagation();
            return;
        }
        let ui = &self.algorithm_ui;
        let rows = ui.visible();
        let count = rows.len();
        let len = count + ui.extras();
        if len == 0 || from_search && rows.is_empty() {
            return;
        }
        let current = ui
            .extra_cursor
            .map(|pos| count + pos)
            .or_else(|| {
                rows.iter()
                    .position(|m| ui.selected_id.as_deref() == Some(&m.id))
            })
            .filter(|&pos| pos < len);
        let target = match key {
            _ if from_search => 0,
            "home" => 0,
            "end" => len - 1,
            "down" => current.map_or(0, |pos| (pos + 1).min(len - 1)),
            "up" => current.map_or(len - 1, |pos| pos.saturating_sub(1)),
            "space" | "enter" => current.unwrap_or(0),
            _ => return,
        };
        let selected = rows.get(target).map(|m| m.id.clone());
        let heading = ui.extras_heading(count);
        self.algorithm_ui.clear_input_focus();
        window.focus(&self.workspace_list_focus, cx);
        if let Some(id) = selected {
            self.algorithm_ui.scroll.scroll_to_item(target);
            self.select_algorithm_module(&id, cx);
        } else {
            let pos = target - count;
            self.algorithm_ui.extra_cursor = Some(pos);
            self.algorithm_ui.scroll.scroll_to_item(heading + pos + 1);
            if activate && current == Some(target) {
                if let Some(path) = self
                    .algorithm_ui
                    .index
                    .as_ref()
                    .and_then(|i| i.unregistered.get(pos))
                    .map(|f| f.path.clone())
                {
                    self.open_algorithm_source(&path, None, cx);
                }
            }
        }
        cx.stop_propagation();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_labels_use_the_shortest_distinct_parent() {
        let labels = duplicate_labels(
            [
                ("setup", "code/setup.py"),
                ("setup", "code/hopper/setup.py"),
                ("setup", "code/a/layer/setup.py"),
                ("setup", "code/b/layer/setup.py"),
                ("unique", "code/b/unique.py"),
            ]
            .into_iter(),
        );
        assert_eq!(labels.len(), 4);
        assert_eq!(labels["code/setup.py"], "code");
        assert_eq!(labels["code/hopper/setup.py"], "hopper");
        assert_eq!(labels["code/a/layer/setup.py"], "a/layer");
        assert_eq!(labels["code/b/layer/setup.py"], "b/layer");
    }
}
