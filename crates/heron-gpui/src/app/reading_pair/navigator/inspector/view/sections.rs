use super::*;
use crate::app::design::controls::card;

impl Controls<'_> {
    pub(super) fn summary(&self, details: &Details<'_>, cx: &mut Context<HeronApp>) -> AnyElement {
        let page = match details.region {
            Some(region) => page_label(region).unwrap_or_else(|| {
                if self.app.document.as_ref().is_some_and(|paper| paper.is_pdf) {
                    "原文引文".into()
                } else {
                    "Markdown".into()
                }
            }),
            None => "代码块".into(),
        };
        let count = if details.count == 0 {
            "未关联".to_owned()
        } else {
            format!("{} 条关联", details.count)
        };
        let mut surface = tokens::surface()
            .border_color(rgba(0))
            .rounded(px(0.))
            .shadow(Vec::new())
            .id("inspector-summary-surface")
            .debug_selector(|| "inspector-summary-surface".into())
            .flex_none()
            .w_full()
            .min_w(px(0.))
            .py(px(GRID))
            .flex()
            .flex_col()
            .gap(px(2. * GRID))
            .child(
                row()
                    .child(
                        caption(page.clone())
                            .text_color(rgb(tokens::ACCENT))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .flex_1(),
                    )
                    .child(caption(count)),
            );
        if let Some(region) = details.region {
            let title = paper_title(region, self.app.inspector_route());
            let file = filename(&region.theory.path);
            let name = format!("{title}，{page}，{}", region.theory.path);
            let endpoint = section()
                .child(label(truncate_text(&title, 96)).text_size(px(tokens::TITLE)))
                .when(title != file, |block| {
                    block.child(caption(file.to_owned()).text_ellipsis_middle())
                });
            surface = if details.link.is_some() {
                surface.child(self.actionable(
                    Action::Paper,
                    format!("定位原文，{name}"),
                    endpoint,
                    cx,
                ))
            } else {
                surface.child(
                    endpoint
                        .id("inspector-paper-summary")
                        .role(gpui::Role::Label)
                        .aria_label(name.clone())
                        .tooltip(move |_, cx| {
                            cx.new(|_| sidebar::NavigationTip(name.clone())).into()
                        }),
                )
            };
        }
        if let Some(code) = details.code {
            let target = Target::new(code, self.app.inspector_route());
            let name = format!("定位源码，{}", target.description(&code.path));
            let endpoint = section()
                .bg(rgb(tokens::SIDEBAR))
                .px(px(2. * GRID))
                .child(caption("源码"))
                .child(
                    row()
                        .child(
                            label(target.name.to_owned())
                                .flex_1()
                                .text_ellipsis_middle(),
                        )
                        .child(
                            label(target.range)
                                .text_color(rgb(tokens::ACCENT))
                                .max_w(relative(0.45)),
                        ),
                )
                .when(target.name != target.file, |block| {
                    block.child(caption(target.file.to_owned()).text_ellipsis_middle())
                });
            surface = surface.child(self.actionable(Action::Source, name, endpoint, cx));
        }
        card(format!("inspector-summary-{}", details.id), surface).into_any_element()
    }

    pub(super) fn commands(
        &self,
        details: &Details<'_>,
        cx: &mut Context<HeronApp>,
    ) -> Option<gpui::Div> {
        if !self.app.document.as_ref().is_some_and(|paper| paper.is_pdf) {
            return None;
        }
        let edit = details.region.is_some() && !self.app.editing_paper_note();
        let wire = matches!(self.app.inspector_route(), Some(Route::Located { .. }))
            && details
                .link
                .is_some_and(|link| self.app.editable_wire(link));
        if !edit && !wire {
            return None;
        }
        let title = match (details.link.is_some(), details.note.trim().is_empty()) {
            (true, true) => "写批注",
            (true, false) => "编辑批注",
            (false, true) => "添加摘要",
            (false, false) => "编辑摘要",
        };
        let buttons = row()
            .gap(px(GRID))
            .flex_wrap()
            .when(edit, |buttons| {
                buttons.child(self.control(Action::Note, title, cx))
            })
            .when(wire, |buttons| {
                buttons
                    .child(div().flex_1())
                    .child(self.control(Action::Replace, "改接", cx))
                    .child(self.control(Action::Disconnect, "断开", cx))
            });
        Some(section().child(buttons))
    }

    pub(super) fn status(
        &self,
        details: &Details<'_>,
        cx: &mut Context<HeronApp>,
    ) -> Option<gpui::Div> {
        match self.app.inspector_route() {
            Some(Route::Located { .. })
                if self.app.has_parked_source_drafts()
                    && details
                        .link
                        .is_some_and(|link| self.app.editable_wire(link)) =>
            {
                Some(caption("先处理其他源码草稿，再修改关联"))
            }
            Some(Route::Located { .. }) => None,
            Some(Route::OffPage { .. })
                if self.guard.is_none()
                    && self.app.inspector_allowed(Action::Paper, Some(details)) =>
            {
                Some(caption("选择原文标题返回关联页"))
            }
            Some(Route::CopyEdit) => Some(caption("副本已修改，原行仅供对照")),
            None if details.link.is_none()
                && (details.region.is_some()
                    || self.app.inspector_allowed(Action::Source, Some(details))) =>
            {
                None
            }
            _ if self.guard.is_some() => None,
            _ => Some(
                row()
                    .child(caption("位置待核对").flex_1().text_color(rgb(tokens::WARN)))
                    .child(self.control(Action::Retry, "重新核对", cx)),
            ),
        }
    }

    pub(super) fn note(
        &self,
        details: &Details<'_>,
        cx: &mut Context<HeronApp>,
    ) -> Option<gpui::Div> {
        let linked = details.link.is_some();
        if details.note.trim().is_empty() {
            return None;
        }
        let title = if linked {
            "关联批注"
        } else {
            "原文摘要"
        };
        let note: SharedString = details.note.to_owned().into();
        Some(
            section()
                .child(row().child(label(title).flex_1()).child(self.control(
                    Action::Copy,
                    "复制全文",
                    cx,
                )))
                .child(
                    div()
                        .id("pair-inspector-note")
                        .role(gpui::Role::Label)
                        .debug_selector(|| "pair-inspector-note".into())
                        .aria_label(title)
                        .aria_description(note.clone())
                        .w_full()
                        .min_w(px(0.))
                        .flex_none()
                        .overflow_hidden()
                        .whitespace_normal()
                        .text_color(rgb(tokens::TEXT))
                        .text_size(px(tokens::BODY))
                        .line_height(px(5. * GRID))
                        .child(note),
                ),
        )
    }
}
