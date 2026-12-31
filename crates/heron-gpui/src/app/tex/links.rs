use super::*;

impl Target {
    pub(super) fn live(&self, app: &HeronApp) -> bool {
        app.reading_pair
            .as_ref()
            .is_some_and(|p| p.path == self.path)
            && app.editor.as_ref().is_some_and(|e| {
                !e.dirty()
                    && e.file_hash() == self.hash
                    && self.first <= self.last
                    && self.last < e.len_lines()
            })
    }
    pub(super) fn label(&self) -> String {
        format!(
            "L{}–{}",
            self.first.saturating_add(1),
            self.last.saturating_add(1)
        )
    }
    /// An off-file destination only names its file and line; the empty hash
    /// marks that this Target never claims to match the open code.
    pub(super) fn lead_only(&self, app: &HeronApp) -> bool {
        self.hash.is_empty()
            && app
                .reading_pair
                .as_ref()
                .is_some_and(|p| p.path != self.path)
    }
}
impl HeronApp {
    pub(super) fn records(&self) -> impl Iterator<Item = Hit> + '_ {
        self.session
            .iter()
            .flat_map(|s| s.stickies())
            .filter_map(|n| {
                let record = Record::read(n)?;
                Some(Hit {
                    id: n.id.clone(),
                    anchor: n.anchor.clone(),
                    record,
                })
            })
    }
    pub(super) fn write_tex(
        &mut self,
        change: StickyChange,
        stamp: heron_app::StickyStamp,
        finish: bool,
        cx: &mut Context<Self>,
    ) {
        if self.guard_paper_queue(cx) {
            return;
        }
        let Some(s) = &self.session else { return };
        let write = match s.prepare_sticky_change(&stamp, change) {
            Ok(w) => w,
            Err(e) => {
                self.tex_message(e.to_string(), Tone::Error, cx);
                return;
            }
        };
        self.tex.saving = true;
        cx.notify();
        let task = cx.background_executor().spawn(async move { write.run() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |a, cx| {
                a.tex.saving = false;
                let Some(s) = a.session.as_mut() else { return };
                match result.and_then(|receipt| s.finish_sticky_write(receipt)) {
                    Ok(id) => {
                        if finish {
                            a.tex.insert = None
                        }
                        a.tex.moving = None;
                        a.tex.cutting = false;
                        a.tex.pair = None;
                        a.refresh_sticky_history(&id);
                        a.tex_message("已保存到本机数据库", Tone::Success, cx)
                    }
                    Err(e) => a.tex_message(e.to_string(), Tone::Error, cx),
                }
            });
        })
        .detach()
    }
    pub(super) fn bind_passage(&mut self, cx: &mut Context<Self>) {
        if self.tex.pair.take().is_some() {
            cx.notify();
            return;
        }
        let Some(d) = &self.tex.draft else { return };
        let range = d.field.state.read(cx).selected_range();
        if d.file.is_none() || d.field.text(cx) != d.original {
            self.tex_message("先保存手稿，再选择需要关联的 LaTeX", Tone::Warn, cx);
            return;
        }
        if range.is_empty() {
            self.tex_message("请先选中 LaTeX 源码", Tone::Warn, cx);
            return;
        }
        self.tex.pair = Some(Binding::Passage {
            start: range.start,
            end: range.end,
        });
        self.tex_message("在右侧单击或拖选行号建立关联", Tone::Info, cx)
    }
    pub(in crate::app) fn tex_gutter(
        &mut self,
        first: usize,
        last: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (Some(pair), Some(editor)) = (&self.reading_pair, &self.editor) else {
            return false;
        };
        if self.tex.pair.is_none() {
            if first != last {
                return false;
            }
            let hits = self
                .records()
                .filter(|hit| match &hit.record {
                    Record::Formula { targets, .. } => {
                        self.sticky_matches(&hit.anchor)
                            && targets
                                .iter()
                                .any(|t| t.live(self) && t.first <= first && t.last >= first)
                    }
                    Record::Passage { target: t, .. } => {
                        t.live(self) && t.first <= first && t.last >= first
                    }
                })
                .collect::<Vec<_>>();
            if hits.is_empty() {
                return false;
            }
            if hits.len() == 1 {
                self.jump_tex(hits.into_iter().next().unwrap(), w, cx);
            } else {
                self.tex.hits = hits;
                cx.notify()
            }
            return true;
        }
        if editor.dirty() {
            self.tex_message("请先保存源码，再关联", Tone::Warn, cx);
            return true;
        }
        let target = Target {
            path: pair.path.clone(),
            hash: editor.file_hash().into(),
            first: first.min(last),
            last: first.max(last),
        };
        if !target.live(self) {
            return true;
        }
        match self.tex.pair.take() {
            Some(Binding::Passage { start, end }) => {
                let (Some(d), Some(s)) = (&self.tex.draft, &self.session) else {
                    return true;
                };
                let Some(file) = &d.file else { return true };
                if !self.tex.open
                    || d.field.text(cx) != d.original
                    || d.original.get(start..end).is_none()
                {
                    return true;
                }
                let before = &d.original[..start];
                let anchor = StickyAnchor::Source {
                    path: d.path.clone(),
                    file_hash: file.file_hash().into(),
                    line: before.bytes().filter(|b| *b == b'\n').count() as u32 + 1,
                    column_utf16: before
                        .rsplit('\n')
                        .next()
                        .unwrap_or("")
                        .encode_utf16()
                        .count() as u32
                        + 1,
                    dx_milli: 0,
                    dy_milli: 0,
                };
                let body = Record::Passage { start, end, target }.body();
                if s.stickies()
                    .iter()
                    .any(|n| n.anchor == anchor && n.body == body)
                {
                    self.tex_message("此处已关联", Tone::Info, cx);
                    return true;
                }
                self.write_tex(
                    StickyChange::Create { body, anchor },
                    s.sticky_stamp(),
                    false,
                    cx,
                );
            }
            Some(Binding::Formula) => {
                if let Some(d) = self.tex.insert.as_mut() {
                    if !d.targets.contains(&target) {
                        d.targets.push(target)
                    }
                    self.tex_message("已选择代码范围，保存后生效", Tone::Info, cx)
                }
            }
            None => {}
        }
        true
    }
    pub(super) fn jump_target(&mut self, t: &Target, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .reading_pair
            .as_ref()
            .is_some_and(|pair| pair.path != t.path)
            && self.editor.as_ref().is_some_and(|editor| !editor.dirty())
        {
            self.open_paired_source(&t.path, None, w, cx);
        }
        if !t.live(self) {
            self.tex_message(
                format!("请打开并核对 {} · {}", t.path, t.label()),
                Tone::Warn,
                cx,
            );
            return;
        }
        self.set_gutter_selection(t.first, t.last, w, cx);
        self.ensure_editor_line_visible(t.last);
        self.tex_message(format!("{} · {}", t.path, t.label()), Tone::Info, cx)
    }
    fn jump_tex(&mut self, hit: Hit, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.tex.insert.is_some() || self.tex.saving {
            self.tex_message("请先完成当前编辑", Tone::Warn, cx);
            return false;
        }
        self.tex.cutting = false;
        self.tex.moving = None;
        self.tex.pair = None;
        self.tex.hits.clear();
        match hit.anchor {
            StickyAnchor::Paper { page, .. } => {
                if self.tex.open {
                    self.close_tex(w, cx)
                }

                self.tex.hidden = false;
                self.tex.folded.remove(&hit.id);
                if !self.go_to_pdf_page(page.saturating_sub(1) as usize, cx) {
                    return false;
                }
                self.tex.reveal = Some(hit.id);
                cx.notify()
            }
            StickyAnchor::Source {
                path, file_hash, ..
            } => {
                let Record::Passage { start, end, .. } = hit.record else {
                    return false;
                };
                self.open_tex(path.clone(), w, cx);
                if let Some(d) = self.tex.draft.as_ref().filter(|d| {
                    self.tex.open
                        && d.path == path
                        && d.file.as_ref().is_some_and(|f| f.file_hash() == file_hash)
                        && d.field.text(cx) == d.original
                        && d.original.get(start..end).is_some()
                }) {
                    d.field
                        .state
                        .update(cx, |s, cx| s.set_selections(vec![(start..end, false)], cx));
                } else {
                    self.tex_message("手稿版本已改变，关联待核对", Tone::Warn, cx);
                    return false;
                }
            }
        }
        true
    }
    fn entry_label(hit: &Hit) -> String {
        match (&hit.anchor, &hit.record) {
            (StickyAnchor::Source { path, line, .. }, Record::Passage { target, .. }) => format!(
                "{} · {line}  ↔  {}",
                path.rsplit('/').next().unwrap_or(path),
                target.label()
            ),
            (StickyAnchor::Paper { page, .. }, Record::Formula { text, targets, .. }) => {
                let label = targets
                    .first()
                    .map(|t| format!("{}  ", t.label()))
                    .unwrap_or_default();
                format!(
                    "P{page}  {label}{}",
                    text.trim().lines().next().unwrap_or("")
                )
            }
            _ => String::new(),
        }
    }
    pub(in crate::app) fn tex_index(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mut items: Vec<_> = self
            .records()
            .filter(|h| {
                matches!(h.record, Record::Passage { .. })
                    || self
                        .document
                        .as_ref()
                        .is_some_and(|d| d.path == h.anchor.path())
            })
            .collect();
        if items.is_empty() {
            return None;
        }
        items.sort_by_key(|h| match &h.anchor {
            StickyAnchor::Paper { page, y_ppm, .. } => (1, *page, *y_ppm),
            StickyAnchor::Source { line, .. } => (0, *line, 0),
        });
        let mut list = div()
            .id("tex-index")
            .max_h(px(128.))
            .overflow_y_scroll()
            .px(px(8.))
            .text_size(px(self.nav_font));
        for hit in items {
            let valid =
                matches!(hit.record, Record::Passage { .. }) || self.sticky_matches(&hit.anchor);
            let label = Self::entry_label(&hit);
            list = list.child(
                design::controls::press_button(
                    div()
                        .id(SharedString::from(format!("tex-index-{}", hit.id)))
                        .role(gpui::Role::Button)
                        .aria_label(label.clone())
                        .cursor_pointer()
                        .rounded(px(4.))
                        .px(px(6.))
                        .py(px(4.))
                        .truncate()
                        .text_color(rgb(if valid { tokens::ACCENT } else { tokens::WARN }))
                        .hover(|b| b.bg(rgba(tokens::HOVER_RGBA)))
                        .child(if valid {
                            label
                        } else {
                            format!("待核对 · {label}")
                        }),
                    cx.listener(move |a, _: &ClickEvent, w, cx| {
                        if !valid {
                            a.tex_message("论文版本已改变，请核对原文", Tone::Warn, cx);
                            return;
                        }
                        if a.jump_tex(hit.clone(), w, cx) {
                            let target = match &hit.record {
                                Record::Passage { target, .. } => Some(target),
                                Record::Formula { targets, .. } => targets.first(),
                            };
                            if let Some(t) = target {
                                a.jump_target(t, w, cx);
                            }
                        }
                    }),
                )
                .immediate_feedback(),
            );
        }
        Some(
            div()
                .flex_none()
                .child(
                    div()
                        .px(px(12.))
                        .py(px(5.))
                        .text_size(px(self.nav_font))
                        .text_color(rgb(MUTED))
                        .child("手稿与插入内容"),
                )
                .child(list)
                .into_any_element(),
        )
    }
    pub(super) fn tex_targets(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.tex.draft.as_ref()?;
        let mut bar = row().flex_wrap().bg(rgb(tokens::SIDEBAR));
        let mut any = false;
        for hit in self.records().filter(|h| h.anchor.path() == d.path) {
            let Record::Passage { start, end, target } = hit.record else {
                continue;
            };
            let StickyAnchor::Source { file_hash, .. } = hit.anchor else {
                continue;
            };
            any = true;
            let valid = d.file.as_ref().is_some_and(|f| f.file_hash() == file_hash)
                && d.original == d.field.text(cx)
                && d.original.get(start..end).is_some();
            let label = if valid {
                format!(
                    "第 {} 行 ↔ {}",
                    d.original[..start].matches('\n').count() + 1,
                    target.label()
                )
            } else {
                "手稿待核对".into()
            };
            bar = bar
                .relative()
                .when(valid, |bar| {
                    bar.child(self.tex_port(vec![target.clone()], tokens::ACCENT, cx))
                })
                .child(tool(
                    format!("tex-passage-{}", hit.id),
                    label,
                    valid,
                    cx,
                    move |a, w, cx| {
                        if valid {
                            if let Some(d) = &a.tex.draft {
                                d.field.state.update(cx, |s, cx| {
                                    s.set_selections(vec![(start..end, false)], cx)
                                })
                            }
                            a.jump_target(&target, w, cx)
                        } else {
                            a.tex_message("手稿版本已改变，旧选区待核对", Tone::Warn, cx)
                        }
                    },
                ))
        }
        any.then(|| bar.into_any_element())
    }
    pub(in crate::app) fn tex_choices(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.tex.hits.is_empty() && self.tex.pair.is_none() {
            return None;
        }
        let mut bar =
            row()
                .flex_wrap()
                .bg(rgb(tokens::ACCENT_SOFT))
                .child(if self.tex.pair.is_some() {
                    "点击行号或拖选代码"
                } else {
                    "选择关联"
                });
        for hit in self.tex.hits.iter().cloned() {
            let label = match &hit.record {
                Record::Passage { .. } => Self::entry_label(&hit),
                Record::Formula { text, .. } => text.chars().take(22).collect(),
            };
            bar = bar.child(tool(
                format!("tex-hit-{}", hit.id),
                label,
                false,
                cx,
                move |a, w, cx| {
                    a.jump_tex(hit.clone(), w, cx);
                },
            ))
        }
        Some(
            bar.child(tool("tex-clear", "取消", false, cx, |a, _, cx| {
                a.tex.hits.clear();
                a.tex.pair = None;
                cx.notify()
            }))
            .into_any_element(),
        )
    }
}
