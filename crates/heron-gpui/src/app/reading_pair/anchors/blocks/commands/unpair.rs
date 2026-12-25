use super::*;

pub(in crate::app::reading_pair::anchors::blocks) struct Unpair {
    pub(in crate::app::reading_pair::anchors::blocks) selection: records::PendingLink,
    generation: u64,
    revision: u64,
    paper: u64,
}

impl Unpair {
    pub(in crate::app::reading_pair::anchors::blocks) fn is_current(&self, app: &HeronApp) -> bool {
        app.session.as_ref().is_some_and(|session| {
            session.generation() == self.generation
                && session.state().registry_revision == self.revision
        }) && app.pdf_generation == self.paper
            && self.selection.is_current(app)
            && app.page_links().any(|(area, link, _)| {
                link.id == self.selection.id
                    && app.can_unpair(link)
                    && app.document.as_ref().is_some_and(|document| {
                        document
                            .pdf
                            .as_ref()
                            .is_some_and(|pdf| area.page as usize == pdf.current_page + 1)
                    })
            })
    }
}

impl HeronApp {
    fn can_unpair(&self, link: &Link) -> bool {
        self.parameter_mark(&link.id).is_some()
            && self.editable_link(link)
            && self.editor_marked_range.is_none()
            && !self.has_parked_source_drafts()
            && !self.editing_paper_note()
            && !self.research_copy_open()
            && !self.pair_menu_open()
            && self
                .reading_pair
                .as_ref()
                .is_some_and(|pair| pair.path == link.code.path)
            && self.session.as_ref().is_some_and(|session| {
                session.registry().file.regions.iter().any(|region| {
                    Some(&region.id) == self.selected_region.as_ref()
                        && Some(&region.id) == link.region_id.as_ref()
                        && region.review == Review::Confirmed
                        && !region.muted
                })
            })
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn unpair_request(
        &self,
        link: &Link,
    ) -> Option<Arc<Unpair>> {
        if !self.can_unpair(link) || self.paper_box_active() {
            return None;
        }
        let session = self.session.as_ref()?;
        Some(Arc::new(Unpair {
            selection: records::PendingLink::new(
                self,
                self.editor.as_ref()?,
                link.id.clone(),
                None,
            ),
            generation: session.generation(),
            revision: session.state().registry_revision,
            paper: self.pdf_generation,
        }))
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn choose_unpair(
        &mut self,
        request: &Arc<Unpair>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.paper_box_active() || !request.is_current(self) {
            return;
        }
        let protected = self
            .page_links()
            .any(|(_, link, _)| link.id == request.selection.id && self.wire_has_content(link));
        window.focus(&self.root_focus, cx);
        if !protected {
            self.start_block_change(Action::Unpair(request.clone(), false), cx);
        } else if let Some(pair) = &mut self.reading_pair {
            pair.anchors.blocks.operation = Some(Operation::Unpair(request.clone()));
            cx.notify();
        }
    }
}
