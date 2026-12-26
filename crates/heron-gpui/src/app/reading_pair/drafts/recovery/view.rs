use super::*;

impl HeronApp {
    pub(in crate::app) fn source_recovery_status(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let recovery = &self.source_recovery;
        let row = div()
            .min_w(px(0.))
            .max_w(relative(1.))
            .flex()
            .items_center()
            .gap(px(tokens::GRID))
            .font_features(self.numerals.features())
            .text_size(px(tokens::CAPTION));
        let failure = recovery
            .writes
            .failure()
            .map(|(path, message)| format!("{path}：{message}"))
            .or_else(|| recovery.index_error.clone())
            .or_else(|| {
                recovery
                    .read_error
                    .as_ref()
                    .map(|(path, message)| format!("{path}：{message}"))
            });
        if let Some(error) = failure {
            return Some(
                row.text_color(rgb(tokens::DANGER))
                    .child(
                        div()
                            .id("source-draft-error")
                            .debug_selector(|| "source-draft-error".into())
                            .min_w(px(0.))
                            .max_w(px(320.))
                            .truncate()
                            .child(format!("本地草稿未同步 · {error}"))
                            .tooltip(move |_, cx| {
                                cx.new(|_| sidebar::NavigationTip(error.clone())).into()
                            }),
                    )
                    .child(toolbar_button(
                        "重试",
                        "source-draft-retry",
                        Self::retry_source_recovery,
                        cx,
                    ))
                    .when(recovery.read_error.is_some(), |row| {
                        row.child(toolbar_button(
                            "稍后处理",
                            "source-draft-dismiss",
                            |app, cx| {
                                app.source_recovery.read_error = None;
                                cx.notify();
                            },
                            cx,
                        ))
                    })
                    .into_any_element(),
            );
        }
        let active = self.recovery_path();
        let restored = active
            .and_then(source_key)
            .is_some_and(|key| recovery.restored.contains(&key));
        let row = row.when(restored, |row| {
            row.child(
                div()
                    .debug_selector(|| "source-draft-restored".into())
                    .min_w(px(0.))
                    .truncate()
                    .text_color(rgb(tokens::OK))
                    .child("已恢复本地草稿"),
            )
        });
        let Some(path) = recovery.available.front().cloned() else {
            if self.pending_draft_pdf.is_some() {
                return Some(
                    row.child(
                        div()
                            .debug_selector(|| "draft-pdf-loading".into())
                            .min_w(px(0.))
                            .truncate()
                            .text_color(rgb(tokens::MUTED))
                            .child("正在读取 PDF…"),
                    )
                    .into_any_element(),
                );
            }
            return restored.then(|| row.into_any_element());
        };
        let open = path.clone();
        let copy = path.clone();
        let count = recovery.available.len();
        Some(
            row.child(
                div()
                    .id("source-draft-available")
                    .debug_selector(|| "source-draft-available".into())
                    .min_w(px(0.))
                    .max_w(px(240.))
                    .truncate()
                    .text_ellipsis_middle()
                    .text_color(rgb(tokens::WARN))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(format!("待恢复 {count} · {path}"))
                    .tooltip(move |_, cx| cx.new(|_| sidebar::NavigationTip(path.clone())).into()),
            )
            .child(window_toolbar_button(
                "打开",
                "source-draft-open",
                move |app, window, cx| app.open_source_backup(&open, window, cx),
                cx,
            ))
            .child(toolbar_button(
                "复制",
                "source-draft-copy",
                move |app, cx| {
                    if let Ok(Some(draft)) = app.read_source_backup(&copy, cx) {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(draft.text));
                        app.status = Status {
                            tone: Tone::Info,
                            message: format!("已复制本地草稿 · {copy}"),
                        };
                        cx.notify();
                    }
                },
                cx,
            ))
            .when(count > 1, |row| {
                row.child(toolbar_button(
                    "下一份",
                    "source-draft-next",
                    |app, cx| {
                        let available = &mut app.source_recovery.available;
                        if available.len() > 1 {
                            available.rotate_left(1);
                            cx.notify();
                        }
                    },
                    cx,
                ))
            })
            .into_any_element(),
        )
    }

    fn open_source_backup(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.source_recovery.available(path) || self.guard_file_composition(cx) {
            return;
        }
        if self.activate_file_with_drafts(path, window, cx) {
            return;
        }
        if self.can_pair_source() {
            self.open_tree_source(path, window, cx);
        } else {
            self.open_document(path, cx);
            self.edit_selected_source(path, window, cx);
        }
    }

    fn retry_source_recovery(&mut self, cx: &mut Context<Self>) {
        let recovery = &mut self.source_recovery;
        if recovery.index_error.is_some() {
            if let Some(session) = &self.session {
                recovery.load_index(session);
            }
        }
        if let Some((path, _)) = recovery.read_error.take() {
            let _ = self.read_source_backup(&path, cx);
        }
        self.retry_backups(cx);
    }
}
