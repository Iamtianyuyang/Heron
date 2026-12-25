use super::*;
use heron_app::ReadingPairPreference;
use heron_domain::links::CodeAnchor;

#[cfg(test)]
mod tests;

pub(super) enum Baseline<'a> {
    File(&'a str),
    Link(&'a CodeAnchor),
}

impl Baseline<'_> {
    pub(super) fn matches(&self, editor: &EditorDocument) -> bool {
        match self {
            Self::File(hash) => editor.file_hash() == *hash,
            Self::Link(code) => HeronApp::code_anchor_matches(editor, code),
        }
    }
}

impl HeronApp {
    pub(in crate::app) fn remember_pdf_choice(&mut self, cx: &mut Context<Self>) {
        if self.restoring_reading || self.center_view != CenterView::Document {
            return;
        }
        let Some(paper) = self
            .document
            .as_ref()
            .filter(|paper| paper.is_pdf && paper.error.is_none())
        else {
            return;
        };
        let Some(digest) = paper.pdf_digest.as_ref() else {
            self.pending_pdf_choice = Some(self.pdf_generation);
            return;
        };
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let source = if let Some(pair) = &self.reading_pair {
            let Some(editor) = self.editor.as_ref() else {
                return;
            };
            let Some(path) = editor.path() else { return };
            if self.editor_error.is_some()
                || !path.starts_with(session.root())
                || heron_domain::paths::relative_path(session.root(), path) != pair.path
            {
                return;
            }
            Some((pair.path.clone(), editor.file_hash().to_owned()))
        } else {
            None
        };
        let request = session.request_reading_pair(ReadingPairPreference {
            document_path: paper.path.clone(),
            pdf_digest: digest.clone(),
            source,
        });
        self.dispatch_preference(request, cx);
    }

    pub(in crate::app) fn restore_pdf_choice(&mut self, cx: &mut Context<Self>) {
        if self.reading_pair.is_some() || !self.can_pair_source() || self.has_parked_source_drafts()
        {
            return;
        }
        let (Some(session), Some(paper)) = (&self.session, &self.document) else {
            return;
        };
        if !session.has_reading_choice(&paper.path) {
            self.restoring_reading = true;
            self.resume_pdf_pair(cx);
            self.restoring_reading = false;
            return;
        }
        let Some(choice) = session
            .reading_pair(&paper.path)
            .filter(|choice| Some(&choice.pdf_digest) == paper.pdf_digest.as_ref())
        else {
            self.status = Status {
                tone: Tone::Warn,
                message: "上次阅读的论文或对照信息已变化，请重新选择源码".into(),
            };
            return;
        };
        let Some((path, hash)) = choice.source.clone() else {
            return;
        };
        let file = &session.registry().file;
        let link = file
            .links
            .iter()
            .find(|link| {
                !link.muted
                    && Some(&link.id) == self.selected_link.as_ref()
                    && link.region_id == self.selected_region
                    && file.regions.iter().any(|region| {
                        !region.muted
                            && Some(&region.id) == self.selected_region.as_ref()
                            && region.theory.path == paper.path
                            && region
                                .theory
                                .area
                                .as_ref()
                                .is_some_and(|area| area.digest == choice.pdf_digest)
                    })
            })
            .cloned();
        if let Some(link) = link
            .as_ref()
            .filter(|link| !same_source(&link.code.path, &path))
        {
            if self
                .switch_checked_source(
                    &link.code.path,
                    drafts::Request::Linked(None),
                    Some(Baseline::Link(&link.code)),
                    cx,
                )
                .is_some()
            {
                self.finish_pair_resume(Some(link), cx);
                return;
            }
        }
        if self
            .switch_checked_source(
                &path,
                drafts::Request::Linked(None),
                Some(Baseline::File(&hash)),
                cx,
            )
            .is_some()
        {
            self.finish_pair_resume(link.as_ref().filter(|link| link.code.path == path), cx);
        }
    }

    fn finish_pair_resume(&mut self, link: Option<&Link>, cx: &mut Context<Self>) {
        if let Some(pair) = &mut self.reading_pair {
            pair.sidebar_open = false;
        }
        if !self.editor.as_ref().is_some_and(EditorDocument::dirty) && self.editor_error.is_none() {
            if let Some(link) = link {
                self.focus_pdf_target(&link.id, legacy_source_line(link), cx);
            }
        }
    }
}
