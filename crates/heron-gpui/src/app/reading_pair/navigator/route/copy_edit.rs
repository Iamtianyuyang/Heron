use super::*;

fn names(text: &str) -> impl Iterator<Item = &str> {
    text.split(|value: char| !value.is_alphanumeric() && value != '_')
        .filter(|word| word.chars().any(char::is_alphabetic))
}

fn same_statement(before: &str, after: &str) -> bool {
    names(before).next().is_some() && names(before).eq(names(after))
}

impl HeronApp {
    pub(in crate::app) fn showing_copy_edit(&self, link: &str) -> bool {
        self.reading_pair
            .as_ref()
            .and_then(|pair| pair.navigator.current.as_ref())
            .is_some_and(|current| {
                current.key.link == link && matches!(current.route, Route::CopyEdit)
            })
    }

    pub(super) fn preview_copy_edit(
        &self,
        link: &Link,
        region: &Region,
        key: Arc<Key>,
        cx: &mut Context<Self>,
    ) {
        let (Some(session), Some(editor), Some(document), Some(area)) = (
            &self.session,
            &self.editor,
            &self.document,
            &region.theory.area,
        ) else {
            return;
        };
        let anchor = &link.code;
        if anchor.start != anchor.end
            || anchor.start_column.is_some()
            || anchor.end_column.is_some()
            || area.page.checked_sub(1).map(|page| page as usize) != key.page
            || !document
                .pdf_digest
                .as_ref()
                .is_some_and(|digest| area.digest.eq_ignore_ascii_case(digest))
            || !anchor
                .start
                .checked_sub(1)
                .and_then(|line| editor.line_text(line as usize))
                .is_some_and(|line| same_statement(&anchor.snippet, &line))
        {
            return;
        }
        let Ok(context) = session.research_copy_context() else {
            return;
        };
        let paper = document.path.clone();
        let page = area.page;
        let path = anchor.path.clone();
        let line = anchor.start;
        let request = key.clone();
        let task = cx.background_executor().spawn(async move {
            context
                .preview_checkpoint_range(&paper, page, &request.link, &path, &request.file_hash)
                .is_ok_and(|range| range == (line, line))
        });
        cx.spawn(async move |this, cx| {
            if !task.await {
                return;
            }
            let _ = this.update(cx, |app, cx| {
                if app.pair_key().as_ref() != Some(&key) {
                    return;
                }
                let Some(current) = app
                    .reading_pair
                    .as_mut()
                    .and_then(|pair| pair.navigator.current.as_mut())
                else {
                    return;
                };
                if Arc::ptr_eq(&current.key, &key) {
                    current.route = Route::CopyEdit;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_matching_statement_names_can_preview_a_copy_edit() {
        assert!(same_statement(
            "n = tf.constant(steps - 1)",
            "n = tf.constant(steps - 2)"
        ));
        assert!(same_statement("return model(x, t)", "# return model(x, t)"));
        assert!(!same_statement("return model(x, t)", "return other(t)"));
        assert!(!same_statement("return model(x, t)", ""));
        assert!(!same_statement("123", "2"));
    }
}
