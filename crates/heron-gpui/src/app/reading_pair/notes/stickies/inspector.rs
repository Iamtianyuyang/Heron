use super::*;

impl HeronApp {
    pub(in crate::app::reading_pair) fn inspector_stickies(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let session = self
            .session
            .as_ref()
            .filter(|session| !session.stickies().is_empty())?;
        let version = Version::read(self)?;
        let mut list = div()
            .id("desk-sticky-list")
            .max_h(px(32. * tokens::GRID))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(tokens::GRID));
        let mut count = 0;
        for note in session.stickies() {
            if crate::app::tex::is_record(note) {
                continue;
            }
            let relevant = match &note.anchor {
                StickyAnchor::Paper { path, .. } => {
                    self.document.as_ref().is_some_and(|doc| doc.path == *path)
                }
                StickyAnchor::Source { path, .. } => version.source.as_ref() == Some(path),
            };
            if !relevant {
                continue;
            }
            count += 1;
            let valid = self.sticky_matches(&note.anchor);
            let heading = if valid {
                match &note.anchor {
                    StickyAnchor::Paper { page, .. } => format!("第 {page} 页"),
                    StickyAnchor::Source { line, .. } => format!("L{line}"),
                }
            } else {
                "位置待核".into()
            };
            let mut row = div()
                .id(format!("sticky-row-{}", note.id))
                .flex_none()
                .flex()
                .items_center()
                .when(!valid, |item| {
                    item.debug_selector(|| "desk-sticky-review".into())
                })
                .min_w(px(0.))
                .gap(px(tokens::GRID))
                .hover(|style| style.bg(rgb(tokens::BG)))
                .text_size(px(tokens::CAPTION))
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(if valid { tokens::MUTED } else { tokens::DANGER }))
                        .child(heading),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .text_size(px(tokens::BODY))
                        .text_color(rgb(tokens::TEXT))
                        .child(pins::preview(note)),
                );
            if valid {
                let edit = version.clone();
                let id = note.id.clone();
                let anchor = note.anchor.clone();
                let remove = version.clone();
                let delete_id = note.id.clone();
                let original = note.anchor.clone();
                row = row
                    .child(
                        button(
                            "编辑",
                            "desk-sticky-edit",
                            move |app, window, cx| {
                                app.open_sticky(
                                    edit.clone(),
                                    Some(id.clone()),
                                    anchor.clone(),
                                    window,
                                    cx,
                                );
                            },
                            cx,
                        )
                        .w(px(36.)),
                    )
                    .child(
                        button(
                            "删除",
                            "desk-sticky-delete",
                            move |app, window, cx| {
                                if remove.current(app) && app.sticky_matches(&original) {
                                    app.change_sticky(
                                        remove.clone(),
                                        StickyChange::Delete {
                                            id: delete_id.clone(),
                                        },
                                        window,
                                        cx,
                                    );
                                } else {
                                    app.sticky_error("便签已变化，请重新选择", cx);
                                }
                            },
                            cx,
                        )
                        .w(px(36.))
                        .text_color(rgb(tokens::DANGER)),
                    );
            }
            list = list.child(row);
        }
        (count > 0).then(|| {
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(2. * tokens::GRID))
                .px(px(4. * tokens::GRID))
                .py(px(2. * tokens::GRID))
                .bg(rgb(tokens::PANEL))
                .border_t_1()
                .border_color(rgba(tokens::BORDER_RGBA))
                .child(
                    div()
                        .text_size(px(tokens::BODY))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(tokens::TEXT))
                        .child(format!("便签 · {count}")),
                )
                .child(list)
                .into_any_element()
        })
    }
}
