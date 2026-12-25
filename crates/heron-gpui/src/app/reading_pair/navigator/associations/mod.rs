use super::*;
use heron_app::session::associations::{Hit, Index, Version};

mod activate;
#[cfg(test)]
mod tests;
mod view;

#[derive(Default)]
pub(super) struct State {
    index: Option<Arc<Index>>,
    task: Option<gpui::Task<()>>,
    scroll: UniformListScrollHandle,
    pending: Option<activate::Pending>,
}

impl HeronApp {
    pub(in crate::app) fn reset_association_search(&mut self) {
        self.desk.associations = State::default();
    }

    pub(in crate::app) fn refresh_changed_associations(&mut self, cx: &mut Context<Self>) {
        if self.search_open
            && self.search_mode == SearchMode::Associations
            && self.desk.associations.index.as_ref().is_some_and(|index| {
                Some(index.version()) != self.session.as_ref().map(Version::current)
            })
        {
            self.refresh_search(cx);
        }
    }

    pub(in crate::app) fn search_associations(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.as_ref() else {
            self.reset_association_search();
            self.search_loading = false;
            self.search_error = Some("项目尚未打开".into());
            cx.notify();
            return;
        };
        let version = Version::current(session);
        let state = &mut self.desk.associations;
        if state
            .index
            .as_ref()
            .is_some_and(|index| index.version() != version)
        {
            state.index = None;
        }
        let index = state
            .index
            .get_or_insert_with(|| Arc::new(Index::new(session, role_label)))
            .clone();
        let generation = self.search_generation;
        let query = self.search_query.clone();
        self.search_loading = true;
        let worker = cx.background_executor().spawn(async move {
            index.search(&query).map(|hits| {
                hits.into_iter()
                    .map(SearchResult::Association)
                    .collect::<Vec<_>>()
            })
        });
        state.task = Some(cx.spawn(async move |this, cx| {
            let result = worker.await;
            let _ = this.update(cx, |app, cx| {
                if !app.search_open
                    || app.search_mode != SearchMode::Associations
                    || generation != app.search_generation
                {
                    return;
                }
                if app.session.as_ref().map(Version::current) != Some(version) {
                    app.refresh_search(cx);
                    return;
                }
                app.search_loading = false;
                match result {
                    Ok(rows) => {
                        app.search_results = rows;
                        app.desk
                            .associations
                            .scroll
                            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
                    }
                    Err(error) => {
                        app.desk.associations.index = None;
                        app.search_error = Some(error);
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(in crate::app) fn scroll_association(&self, next: usize) {
        self.desk
            .associations
            .scroll
            .scroll_to_item(next, gpui::ScrollStrategy::Nearest);
    }
}
