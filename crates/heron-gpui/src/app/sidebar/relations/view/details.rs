use super::*;

/// A PDF text layer drops the visual layout of formulas. Show a short
/// lead-in, leaving the source box as the reference for the complete text.
fn passage_excerpt(value: &str) -> Option<String> {
    const LIMIT: usize = 132;
    let mut lines = value.lines().map(str::trim).filter(|line| !line.is_empty());
    let first = lines.next()?;
    let second = lines.next().unwrap_or_default();
    let excerpt = [first, second]
        .into_iter()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ");
    if excerpt.chars().count() > LIMIT {
        return Some(truncate_text(&excerpt, LIMIT));
    }
    if lines.next().is_some() {
        return Some(format!("{excerpt}…"));
    }
    Some(excerpt)
}

#[test]
fn pdf_preview_preserves_a_short_lead_without_flattening_later_equations() {
    assert_eq!(passage_excerpt(" \n \t "), None);
    assert_eq!(
        passage_excerpt("First   line\nsecond").as_deref(),
        Some("First line second")
    );
    assert_eq!(
        passage_excerpt("  第一个条件\n\n第二个条件\nsqrt(α)\nt...").as_deref(),
        Some("第一个条件 第二个条件…")
    );
    let long = passage_excerpt(&"步".repeat(150)).unwrap();
    assert_eq!(long.chars().count(), 133);
    assert!(long.ends_with('…'));
}

impl State {
    fn compact(&self) -> bool {
        self.height < px(780.)
    }
    fn link_height(&self) -> f32 {
        if self.compact() {
            32.
        } else {
            52.
        }
    }
}

impl HeronApp {
    pub(super) fn relation_details(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let session = self.session.as_ref()?;
        let state = &self.sidebar.relations;
        let passage = state.current()?;
        let file = &session.registry().file;
        let region = &file.regions[passage.region];
        let count = passage.links.len();
        let processor = cx.processor(|app, range: Range<usize>, window, cx| {
            range
                .filter_map(|i| app.relation_target(i, window, cx))
                .collect()
        });
        let link = state
            .selected_code(session)
            .map(|n| &file.links[passage.links[n]]);
        let note = link
            .filter(|l| !l.note.trim().is_empty())
            .map(|l| ("代码批注", &l.id, &l.note))
            .or_else(|| {
                (!region.summary.trim().is_empty()).then_some((
                    "段落摘要",
                    &region.id,
                    &region.summary,
                ))
            });
        let excerpt = if note.is_none() && count > 0 {
            self.cached_passage_text(region)
                .and_then(|text| passage_excerpt(&text))
        } else {
            None
        };
        let note = note.or_else(|| {
            excerpt
                .as_ref()
                .map(|text| ("原文摘录 · 纯文本", &region.id, text))
        });
        let mut panel = div()
            .w_full()
            .flex_none()
            .max_h(gpui::relative(0.64))
            .flex()
            .flex_col()
            .bg(rgb(PANEL))
            .pb(px(8.))
            .border_t_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .debug_selector(|| "relation-details".into())
            .child(heading("对应代码", count));
        if count == 0 {
            panel = panel.child(
                div()
                    .px(px(tokens::SECTION_GAP))
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(MUTED))
                    .line_height(px(20.))
                    .child("还没有关联。将段落旁的圆点拖到代码块即可连接。"),
            );
        } else {
            panel = panel.child(
                div()
                    .id("relation-implementations")
                    .relative()
                    .overflow_hidden()
                    .h(px(state.link_height() * count.min(4) as f32))
                    .min_h(px(state.link_height()))
                    .w_full()
                    .child(
                        uniform_list("relation-targets", count, processor)
                            .size_full()
                            .track_scroll(&state.code_scroll),
                    )
                    .child(Scrollbar::vertical(&state.code_scroll).viewport_from_layout()),
            );
        }
        if let Some((kind, id, text)) = note {
            let label = format!("relation-note-{id}");
            let message = text.trim().to_owned();
            panel = panel.child(
                div()
                    .flex()
                    .flex_col()
                    .min_h(px(64.))
                    .h(px(if state.compact() {
                        76.
                    } else if state.rows.len() < 5 && count <= 3 {
                        216.
                    } else if state.height < px(980.) {
                        116.
                    } else {
                        136.
                    }))
                    .mx(px(tokens::SECTION_GAP))
                    .mt(px(8.))
                    .pt(px(8.))
                    .pb(px(4.))
                    .border_t_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .mb(px(4.))
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(MUTED))
                            .child(Icon::Note.draw(14., MUTED))
                            .child(kind),
                    )
                    .child(
                        div()
                            .id(gpui::SharedString::from(label.clone()))
                            .debug_selector(move || label.clone())
                            .w_full()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .text_size(px(tokens::BODY))
                            .line_height(px(20.))
                            .text_color(rgb(TEXT))
                            .whitespace_normal()
                            .child(message),
                    ),
            );
        }
        Some(panel.into_any_element())
    }

    fn relation_target(
        &self,
        n: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let session = self.session.as_ref()?;
        let state = &self.sidebar.relations;
        let passage = state.current()?;
        let file = &session.registry().file;
        let link = &file.links[*passage.links.get(n)?];
        let code = &link.code;
        let basename = code.path.rsplit(['/', '\\']).next().unwrap_or(&code.path);
        let range = crate::app::reading_pair::line_range(self.displayed_source_lines(link));
        let symbol = self
            .selected_source_symbol(&link.id)
            .or(code.symbol.as_deref())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| role_label(link.role));
        let tip = format!(
            "{} · {symbol} · {range}\n{}",
            code.path,
            truncate_text(link.note.trim(), 512)
        );
        let cursor = Cursor::Code(n);
        let selected = self.selected_link.as_ref() == Some(&link.id);
        let focused = state.cursor == cursor && self.sidebar.relation_focus.is_focused(window);
        let version = Version::current(session);
        let identity = format!(
            "link-{}-{}-{}",
            version.generation, version.revision, link.id
        );
        let color = if selected { ACCENT } else { MUTED };
        let button = entry(
            identity,
            format!("relation-{}", link.id),
            tip,
            selected,
            focused,
        )
        .h(px(state.link_height() - 2.))
        .px(px(6.))
        .on_click(
            cx.listener(move |app, _, window, cx| app.activate_relation(cursor, false, window, cx)),
        )
        .when(state.compact(), |row| {
            row.child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_ellipsis_middle()
                    .child(basename.to_owned()),
            )
            .child(
                div()
                    .flex_none()
                    .font_family(code_font())
                    .text_size(px(tokens::CAPTION))
                    .child(range.clone()),
            )
        })
        .when(!state.compact(), |row| {
            row.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .w_full()
                            .min_w(px(0.))
                            .child(Icon::Code.draw(14., color))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_ellipsis_middle()
                                    .font_weight(if selected {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .child(basename.to_owned()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(4.))
                            .w_full()
                            .min_w(px(0.))
                            .items_center()
                            .text_color(rgb(color))
                            .font_family(code_font())
                            .text_size(px(tokens::CAPTION))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_ellipsis_middle()
                                    .child(symbol.to_owned()),
                            )
                            .child(div().flex_none().child(range)),
                    ),
            )
        });
        Some(
            div()
                .h(px(state.link_height()))
                .px(px(6.))
                .child(button)
                .into_any_element(),
        )
    }
}
