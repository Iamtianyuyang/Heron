use super::*;
use heron_domain::links::Region;

impl HeronApp {
    pub(in crate::app) fn check_pdf_excerpt(&self, link: &Link, region: Option<&Region>) -> bool {
        region.is_some_and(|item| {
            item.theory.area.is_some()
                && item.theory.path == link.theory.path
                && link.region_id.as_ref() == Some(&item.id)
        }) && !self.can_preview_copy_edit()
            && legacy_source_line(link).is_none()
    }

    pub(in crate::app) fn pdf_excerpt(&self, session: &ProjectSession, link: &Link) -> CodeExcerpt {
        let code = &link.code;
        let mut excerpt = CodeExcerpt {
            checked_link: Some(link.id.clone()),
            path: code.path.clone(),
            start: code.start,
            end: code.end,
            lines: Vec::new(),
            error: None,
        };
        let loaded;
        let editor = match (&self.reading_pair, &self.editor) {
            (Some(pair), Some(editor))
                if pair.path == code.path && !editor.dirty() && self.editor_error.is_none() =>
            {
                editor
            }
            _ => match EditorDocument::open_project(session, &code.path) {
                Ok(editor) => {
                    loaded = editor;
                    &loaded
                }
                Err(error) => {
                    excerpt.error = Some(format!("待核对 · {error}"));
                    return excerpt;
                }
            },
        };
        if Self::code_anchor_matches(editor, code) {
            editor.visit_lines(code.start as usize - 1..code.end as usize, |index, line| {
                excerpt.lines.push((index + 1, line.to_owned()));
            });
        } else {
            excerpt.error = Some("待核对 · 源码与关联时的内容不一致".into());
        }
        excerpt
    }

    pub(in crate::app) fn inspector_link_title(
        &self,
        link: &Link,
        region: Option<&Region>,
    ) -> String {
        let title = format!(
            "{} · {}",
            role_label(link.role),
            truncate_text(&link.code.path, 28)
        );
        if self.check_pdf_excerpt(link, region) {
            let Some(excerpt) = self
                .excerpt
                .as_ref()
                .filter(|excerpt| excerpt.checked_link.as_ref() == Some(&link.id))
            else {
                return title;
            };
            if excerpt.error.is_some() {
                return format!("{title} · 待核对");
            }
        }
        format!("{title}:{}-{}", link.code.start, link.code.end)
    }

    pub(in crate::app) fn edit_linked_source(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(excerpt) = &self.excerpt else {
            return;
        };
        let path = excerpt.path.clone();
        let line = excerpt.checked_link.is_none().then_some(excerpt.start);
        if !self.open_paired_source(&path, line, window, cx)
            || line.is_some()
            || self.selected_link.is_some()
            || self
                .reading_pair
                .as_ref()
                .is_none_or(|pair| pair.path != path)
        {
            return;
        }
        let Some(id) = self
            .excerpt
            .as_ref()
            .and_then(|item| item.checked_link.as_ref())
        else {
            return;
        };
        let Some(session) = &self.session else { return };
        if let Some(link) = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| &link.id == id)
        {
            if self.matches_code_anchor(&link.code) {
                self.jump_to_source_line(link.code.start, cx);
            }
        }
    }
}
