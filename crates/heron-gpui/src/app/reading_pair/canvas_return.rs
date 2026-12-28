//! A canvas visit borrows the document. Keep the actual source editor, split
//! and paper anchors together, just as the writing workspace parks its editor.
use super::*;
use heron_app::session::associations::Hit;

pub(in crate::app) struct CanvasPair {
    pair: ReadingPair,
    editor: SavedDocumentEditor,
    sidebar: SidebarMode,
    region: Option<String>,
    link: Option<String>,
}

impl HeronApp {
    pub(in crate::app) fn suspend_canvas_pair(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(mut pair) = self.reading_pair.take() else {
            return true;
        };
        let Some(editor) = self.take_page_editor() else {
            self.reading_pair = Some(pair);
            self.status = Status {
                tone: Tone::Warn,
                message: "源码尚未就绪，请稍后再打开画布".into(),
            };
            cx.notify();
            return false;
        };
        self.reset_shared_editor_state();
        self.editor = pair.paper_editor.take();
        self.editor_crlf = pair.paper_crlf;
        // A compact drawer must not cover the reading surface on return.
        pair.split.drawer = false;
        self.canvas.return_pair = Some(Box::new(CanvasPair {
            pair,
            editor,
            sidebar: self.code_outline.sidebar_mode,
            region: self.selected_region.clone(),
            link: self.selected_link.clone(),
        }));
        self.reveal_current_file(cx);
        self.clear_code_outline_for_document();
        self.reload_code_outline(cx);
        true
    }

    pub(in crate::app) fn canvas_kept_pair_selection(&self) -> bool {
        self.canvas.return_pair.as_ref().is_some_and(|saved| {
            self.selected_region == saved.region && self.selected_link == saved.link
        })
    }

    pub(in crate::app) fn resume_canvas_pair(&mut self, cx: &mut Context<Self>) {
        let Some(saved) = self.canvas.return_pair.take() else {
            return;
        };
        let CanvasPair {
            mut pair,
            editor,
            sidebar,
            region,
            link,
        } = *saved;
        pair.paper_editor = self.editor.take();
        self.reset_shared_editor_state();
        self.reading_pair = Some(pair);
        self.restore_page_editor(editor);
        self.set_sidebar_mode(sidebar, cx);
        self.reveal_current_file(cx);
        self.clear_code_outline_for_document();
        self.reload_code_outline(cx);

        if region != self.selected_region || link != self.selected_link {
            // Card selection is independent from the paper viewport. Follow a
            // new, unambiguous target through the same checks as the sidebar.
            self.set_selected_source_code_link(None);
            if let Some(hit) = self.canvas_return_hit() {
                self.navigate_association(hit, None, cx);
            } else {
                self.sync_pdf_selection(cx);
            }
        }
    }

    fn canvas_return_hit(&self) -> Option<Hit> {
        let session = self.session.as_ref()?;
        let file = &session.registry().file;
        let paper = &self.document.as_ref()?.path;
        let id = self.selected_region.as_ref()?;
        let region = file
            .regions
            .iter()
            .position(|item| &item.id == id && !item.muted && &item.theory.path == paper)?;
        let mut targets = file.links.iter().enumerate().filter(|(_, item)| {
            !item.muted
                && item.region_id.as_ref() == Some(id)
                && self
                    .selected_link
                    .as_ref()
                    .is_none_or(|chosen| &item.id == chosen)
        });
        let (link, _) = targets.next()?;
        if targets.next().is_some() {
            return None;
        }
        Hit::at(session, region, link)
    }
}
