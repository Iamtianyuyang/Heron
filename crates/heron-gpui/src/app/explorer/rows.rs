use super::*;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum Row {
    Entry(Rc<TreeEntry>),
    Footer(String),
}

impl Row {
    pub(super) fn parent(&self) -> &str {
        match self {
            Self::Entry(entry) => entry.path.rsplit_once('/').map_or("", |(parent, _)| parent),
            Self::Footer(path) => path,
        }
    }

    pub(super) fn directory(&self) -> Option<&str> {
        match self {
            Self::Entry(entry) if entry.is_dir => Some(&entry.path),
            _ => None,
        }
    }
}

impl FileTree {
    pub(in crate::app) fn meta(&self) -> String {
        format!("{} 项", self.count)
    }

    pub(in crate::app) fn index_of(&self, path: &str) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| matches!(row, Row::Entry(entry) if entry.path == path))
    }

    pub(super) fn active(&self) -> Option<&Row> {
        self.selected.and_then(|index| self.rows.get(index))
    }

    pub(super) fn selectable(&self, row: &Row) -> bool {
        match row {
            Row::Entry(_) => true,
            Row::Footer(path) => {
                let branch = &self.directories[path];
                branch.loading.is_none()
                    && (branch.error.is_some() || branch.next.is_some() || branch.skipped > 0)
            }
        }
    }

    pub(super) fn select(&mut self, index: usize) {
        self.selected = Some(index);
        self.scroll
            .scroll_to_item(index, gpui::ScrollStrategy::Nearest);
    }

    fn push_children(&self, path: &str, stack: &mut Vec<Row>) {
        let Some(branch) = self.directories.get(path) else {
            return;
        };
        if branch.loading.is_some()
            || branch.error.is_some()
            || branch.next.is_some()
            || branch.skipped > 0
            || branch.entries.is_empty()
        {
            stack.push(Row::Footer(path.to_string()));
        }
        stack.extend(branch.entries.iter().rev().cloned().map(Row::Entry));
    }

    pub(super) fn rebuild(&mut self) {
        let active = self.active().cloned();
        self.rows.clear();
        self.count = 0;
        let mut stack = Vec::new();
        self.push_children("", &mut stack);
        while let Some(row) = stack.pop() {
            if let Some(path) = row.directory().filter(|path| self.expanded.contains(*path)) {
                self.push_children(path, &mut stack);
            }
            self.count += usize::from(matches!(row, Row::Entry(_)));
            self.rows.push(row);
        }
        self.selected = active
            .and_then(|selected| self.rows.iter().position(|row| row == &selected))
            .or_else(|| self.rows.iter().position(|row| self.selectable(row)));
    }
}
