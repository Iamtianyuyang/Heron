use super::*;
use heron_app::{DirectoryCursor, DirectoryPage, TreeEntry};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

mod icons;
mod keyboard;
mod loading;
mod rows;
#[cfg(test)]
mod tests;
mod view;

use rows::Row;

#[derive(Default)]
struct Directory {
    entries: BTreeSet<Rc<TreeEntry>>,
    next: Option<DirectoryCursor>,
    loading: Option<Arc<AtomicBool>>,
    loaded: bool,
    skipped: usize,
    error: Option<String>,
    retry_child: Option<String>,
}

impl Directory {
    fn cancel(&mut self) {
        if let Some(request) = self.loading.take() {
            request.store(true, Ordering::Relaxed);
        }
    }

    fn weight(&self) -> usize {
        self.entries.len() + self.next.as_ref().map_or(0, DirectoryCursor::buffered_len) + 1
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub(super) struct FileTree {
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    directories: HashMap<String, Directory>,
    expanded: HashSet<String>,
    folded: VecDeque<String>,
    rows: Vec<Row>,
    count: usize,
    selected: Option<usize>,
    reveal: Option<String>,
    pub(super) await_initial_document: bool,
}

impl FileTree {
    pub(super) fn new(cx: &mut Context<HeronApp>) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::default(),
            directories: HashMap::new(),
            expanded: HashSet::new(),
            folded: VecDeque::new(),
            rows: Vec::new(),
            count: 0,
            selected: None,
            reveal: None,
            await_initial_document: false,
        }
    }

    fn expand(&mut self, path: &str) {
        if self.expanded.insert(path.to_string()) {
            self.folded.retain(|other| other != path);
        }
    }

    fn collapse(&mut self, path: &str) {
        const FOLDED_BUDGET: usize = 20_000;
        let prefix = format!("{path}/");
        self.expanded.retain(|other| {
            if other != path && !other.starts_with(&prefix) {
                return true;
            }
            if let Some(branch) = self.directories.get_mut(other) {
                branch.cancel();
                self.folded.push_back(other.clone());
            }
            false
        });
        let mut weight: usize = self
            .folded
            .iter()
            .map(|key| self.directories[key].weight())
            .sum();
        while weight > FOLDED_BUDGET {
            let Some(oldest) = self.folded.pop_front() else {
                break;
            };
            if let Some(branch) = self.directories.remove(&oldest) {
                weight -= branch.weight();
            }
        }
        self.rebuild();
    }
}

impl HeronApp {
    fn current_file(&self) -> Option<&str> {
        self.reading_pair
            .as_ref()
            .map(|pair| pair.path.as_str())
            .or_else(|| {
                self.document
                    .as_ref()
                    .filter(|document| document.error.is_none())
                    .map(|document| document.path.as_str())
            })
    }

    pub(super) fn refresh_tree(&mut self, cx: &mut Context<Self>) {
        self.tree = FileTree::new(cx);
        self.tree.reveal = self.current_file().map(str::to_owned);
        self.read_tree_page("", None, cx);
    }

    pub(super) fn reveal_current_file(&mut self, cx: &mut Context<Self>) {
        self.tree.await_initial_document = false;
        self.tree.reveal = self.current_file().map(str::to_owned);
        self.continue_reveal(cx);
    }
}
