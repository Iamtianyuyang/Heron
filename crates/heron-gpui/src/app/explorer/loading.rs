use super::*;

enum Response {
    Page(DirectoryPage),
    Child(TreeEntry),
}

impl HeronApp {
    pub(super) fn read_tree_page(
        &mut self,
        path: &str,
        child: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(context) = self.session.as_ref().map(ProjectSession::directory_context) else {
            return;
        };
        let branch = self.tree.directories.entry(path.to_string()).or_default();
        if branch.loading.is_some() {
            return;
        }
        let token = Arc::new(AtomicBool::new(false));
        branch.loading = Some(token.clone());
        branch.error = None;
        branch.retry_child = None;
        let cursor = branch.next.clone();
        let generation = context.generation();
        let parent = path.to_string();
        let task = cx.background_executor().spawn(async move {
            let result = match &child {
                Some(target) => context.child(target, &token).map(Response::Child),
                None => context
                    .page(&parent, cursor.as_ref(), &token)
                    .map(Response::Page),
            };
            (
                parent,
                child,
                token,
                result.map_err(|error| error.to_string()),
            )
        });
        self.tree.rebuild();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (path, child, token, result) = task.await;
            let _ = this.update(cx, |app, cx| {
                let tree = &mut app.tree;
                let Some(directory) = tree.directories.get_mut(&path) else {
                    return;
                };
                if app
                    .session
                    .as_ref()
                    .is_none_or(|session| session.generation() != generation)
                    || !directory
                        .loading
                        .as_ref()
                        .is_some_and(|active| Arc::ptr_eq(active, &token))
                {
                    return;
                }
                directory.loading = None;
                let mut first_new = None;
                let mut preferred_file = None;
                if child.as_ref().is_none_or(|expected| {
                    tree.reveal.as_ref().is_some_and(|target| {
                        target == expected || target.starts_with(&format!("{expected}/"))
                    })
                }) {
                    match result {
                        Ok(Response::Page(page)) => {
                            preferred_file = page.preferred_file;
                            directory.loaded = true;
                            directory.next = page.next;
                            directory.skipped = page.skipped;
                            for entry in page.entries {
                                let entry = Rc::new(entry);
                                if directory.entries.insert(entry.clone()) && first_new.is_none() {
                                    first_new = Some(entry);
                                }
                            }
                        }
                        Ok(Response::Child(entry)) => {
                            directory.entries.insert(Rc::new(entry));
                        }
                        Err(error) => {
                            directory.error = Some(error);
                            directory.retry_child = child;
                        }
                    }
                }
                let was_footer =
                    matches!(tree.active(), Some(Row::Footer(parent)) if parent == &path);
                tree.rebuild();
                if was_footer {
                    if let Some(index) = first_new.and_then(|entry| tree.index_of(&entry.path)) {
                        tree.select(index);
                    }
                }
                if path.is_empty() && tree.await_initial_document && tree.directories[""].loaded {
                    app.open_root_fallback(preferred_file, cx);
                }
                app.continue_reveal(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn open_root_fallback(&mut self, candidate: Option<String>, cx: &mut Context<Self>) {
        self.tree.await_initial_document = false;
        if self.document.is_some()
            || self.center_view != CenterView::Document
            || self.editing
            || self.search_open
        {
            return;
        }
        if let Some(path) = candidate {
            self.restoring_reading = true;
            self.open_document(&path, cx);
            self.restore_reading_selection(cx);
            self.open_initial_pair(cx);
            self.restoring_reading = false;
        }
    }

    pub(super) fn continue_reveal(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.tree.reveal.clone() else {
            return;
        };
        let mut parent = "";
        let mut changed = false;
        for end in target
            .match_indices('/')
            .map(|(index, _)| index)
            .chain([target.len()])
        {
            let child = &target[..end];
            let branch = self.tree.directories.get(parent);
            if branch
                .is_some_and(|directory| directory.loading.is_some() || directory.error.is_some())
            {
                if changed {
                    self.tree.rebuild();
                }
                return;
            }
            let Some(branch) = branch.filter(|directory| directory.loaded) else {
                self.read_tree_page(parent, None, cx);
                return;
            };
            let Some(entry) = branch.entries.iter().find(|entry| entry.path == child) else {
                self.read_tree_page(parent, Some(child.to_string()), cx);
                return;
            };
            if !entry.is_dir || end == target.len() {
                break;
            }
            if !self.tree.expanded.contains(child) {
                self.tree.expand(child);
                changed = true;
            }
            parent = child;
        }
        if changed {
            self.tree.rebuild();
        }
        if let Some(index) = self.tree.index_of(&target) {
            // When switching from a passage to files, show the current source
            // with its neighbours. At a page boundary keep the next action in view.
            if self.has_relation_tab()
                || matches!(self.tree.rows.get(index + 1), Some(Row::Footer(_)))
            {
                self.tree.selected = Some(index);
                self.tree
                    .scroll
                    .scroll_to_item(index, gpui::ScrollStrategy::Center);
            } else {
                self.tree.select(index);
            }
        }
        self.tree.reveal = None;
    }
}
