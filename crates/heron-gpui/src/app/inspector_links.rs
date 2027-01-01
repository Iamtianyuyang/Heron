//! `app.rs` 拆出的检查器链接收集。

use super::*;

impl HeronApp {
    pub(crate) fn pdf_excerpt_available(&self) -> bool {
        self.excerpt.as_ref().is_some_and(|excerpt| {
            self.inspector_links().paper_source.as_ref() == Some(&excerpt.path)
        })
    }

    pub(crate) fn inspector_links(&self) -> Ref<'_, InspectorLinkCache> {
        let paper = self
            .document
            .as_ref()
            .filter(|_| self.standalone_pdf())
            .map(|doc| doc.path.as_str());
        let paper_link = paper.and(self.selected_link.as_deref());
        let (generation, revision) = self
            .session
            .as_ref()
            .map(|session| (session.generation(), session.state().registry_revision))
            .unwrap_or((0, 0));
        {
            let cache = self.inspector_links.borrow();
            if cache.generation == generation
                && cache.revision == revision
                && cache.paper_path.as_deref() == paper
                && cache.paper_link.as_deref() == paper_link
                && cache.selected_region == self.selected_region
            {
                return cache;
            }
        }
        let mut cache = self.inspector_links.borrow_mut();
        cache.generation = generation;
        cache.revision = revision;
        cache.selected_region = self.selected_region.clone();
        cache.paper_path = paper.map(str::to_owned);
        cache.paper_link = paper_link.map(str::to_owned);
        cache.paper_source = paper.and_then(|path| {
            self.excerpt_link()
                .filter(|link| link.theory.path == path)
                .map(|link| link.code.path.clone())
        });
        cache.region_count = 0;
        cache.link_count = 0;
        cache.links.clear();
        cache.total = 0;
        if let Some(session) = &self.session {
            let file = &session.registry().file;
            let mut selected = self.selected_region.as_ref();
            if let Some(path) = paper {
                selected = None;
                for region in file
                    .regions
                    .iter()
                    .filter(|region| region.theory.path == path)
                {
                    cache.region_count += 1;
                    if self.selected_region.as_ref() == Some(&region.id) {
                        selected = Some(&region.id);
                    }
                }
            } else {
                cache.region_count = file.regions.len();
            }
            if selected.is_none() && paper.is_none() {
                cache.link_count = file.links.len();
                cache.total = file.links.len();
                cache.links.extend(file.links.iter().take(30).cloned());
            } else {
                for link in &file.links {
                    if paper.is_some_and(|path| link.theory.path != path) {
                        continue;
                    }
                    cache.link_count += 1;
                    if selected.is_some_and(|id| link.region_id.as_ref() != Some(id)) {
                        continue;
                    }
                    cache.total += 1;
                    if cache.links.len() < 30 {
                        cache.links.push(link.clone());
                    }
                }
            }
        }
        drop(cache);
        self.inspector_links.borrow()
    }

    pub(crate) fn document_inspector_width(&self) -> Pixels {
        px(if self.standalone_pdf() {
            design::tokens::INSPECTOR_WIDTH
        } else {
            INSPECTOR_WIDTH
        })
    }

    pub(crate) fn show_document_inspector(&self, viewport: Pixels) -> bool {
        if self.standalone_pdf() {
            return self.pdf_context_visible(viewport);
        }
        self.show_desk_context() && (!self.mcp_ui.open || viewport >= px(1280.))
    }
}
