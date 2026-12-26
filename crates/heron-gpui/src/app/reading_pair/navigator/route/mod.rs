use super::*;
use heron_domain::links::Region;

mod copy_edit;
mod source;
mod view;

pub(super) struct Current {
    pub(super) key: Arc<Key>,
    pub(super) route: Route,
}

#[derive(PartialEq)]
pub(super) struct Key {
    link: String,
    region: String,
    revision: u64,
    page: Option<usize>,
    paper: u64,
    source: u64,
    file_hash: String,
    outline: (u64, bool, bool),
    blocked: bool,
    checkpoint: Option<((u32, u32), bool)>,
    highlight: Option<(usize, usize)>,
}

pub(super) enum Route {
    Empty,
    OffPage {
        page: usize,
        line: u32,
    },
    Review,
    CopyEdit,
    Located {
        title: SharedString,
        color: u32,
        symbol: Option<SharedString>,
        file: SharedString,
        lines: (u32, u32),
    },
}

impl HeronApp {
    pub(in crate::app::reading_pair) fn route_off_page(&self) -> bool {
        self.reading_pair
            .as_ref()
            .and_then(|pair| pair.navigator.current.as_ref())
            .is_some_and(|current| matches!(current.route, Route::OffPage { .. }))
    }

    pub(in crate::app::reading_pair) fn located_wire(&self, id: &str) -> bool {
        self.reading_pair
            .as_ref()
            .and_then(|pair| pair.navigator.current.as_ref())
            .is_some_and(|current| {
                current.key.link == id && matches!(current.route, Route::Located { .. })
            })
    }

    fn pair_key(&self) -> Option<Key> {
        let selected = self.selected_link.as_ref()?;
        let editor = self.editor.as_ref()?;
        let outline = &self.code_outline;
        Some(Key {
            link: selected.clone(),
            region: self.selected_region.clone()?,
            revision: self.session.as_ref()?.state().registry_revision,
            page: self
                .document
                .as_ref()?
                .pdf
                .as_ref()
                .map(|pdf| pdf.current_page),
            paper: self.pdf_generation,
            source: if editor.dirty() { 0 } else { editor.revision() },
            file_hash: editor.file_hash().to_owned(),
            outline: if editor.dirty() {
                (0, false, true)
            } else {
                (
                    outline.request,
                    outline.memory_report.is_some(),
                    outline.stale,
                )
            },
            blocked: editor.dirty()
                || self.editor_error.is_some()
                || self.editor_marked_range.is_some()
                || self.snapshot_ui.checkpoint_blocks(selected),
            checkpoint: self.snapshot_ui.checkpoint_source(
                selected,
                &self.reading_pair.as_ref()?.path,
                editor.file_hash(),
            ),
            highlight: self.highlight,
        })
    }

    pub(in crate::app) fn prepare_pair_route(&mut self, cx: &mut Context<Self>) {
        let Some(pair) = &self.reading_pair else {
            return;
        };
        let key = self.pair_key();
        if pair.navigator.current.as_ref().map(|current| &*current.key) == key.as_ref() {
            return;
        }
        let next = key.map(|value| {
            let key = Arc::new(value);
            let route = self
                .resolve_pair_route(pair, &key, cx)
                .unwrap_or(Route::Empty);
            Current { key, route }
        });
        if let Some(pair) = &mut self.reading_pair {
            pair.navigator.current = next;
        }
    }

    fn resolve_pair_route(
        &self,
        pair: &ReadingPair,
        key: &Arc<Key>,
        cx: &mut Context<Self>,
    ) -> Option<Route> {
        let file = &self.session.as_ref()?.registry().file;
        let paper = self.document.as_ref()?;
        let link = file.links.iter().find(|link| link.id == key.link)?;
        if link.muted
            || link.region_id.as_ref() != Some(&key.region)
            || link.theory.path != paper.path
            || link.code.path != pair.path
        {
            return None;
        }
        let region = file.regions.iter().find(|region| region.id == key.region)?;
        if region.muted || region.theory.path != paper.path {
            return None;
        }
        let lines = match self.link_source(link) {
            source::LinkSource::Located(lines) => lines,
            source::LinkSource::Blocked => return Some(Route::Review),
            source::LinkSource::Changed => {
                if self.can_preview_copy_edit() {
                    self.preview_copy_edit(link, region, key.clone(), cx);
                }
                return Some(Route::Review);
            }
        };
        if let Some(pdf) = &paper.pdf {
            let area = region.theory.area.as_ref()?;
            let page = area.page.checked_sub(1)? as usize;
            if page >= pdf.document.page_count()
                || !area
                    .digest
                    .eq_ignore_ascii_case(paper.pdf_digest.as_deref()?)
            {
                return Some(Route::Review);
            }
            if page != pdf.current_page {
                return Some(Route::OffPage {
                    page,
                    line: lines.0,
                });
            }
        } else if paper.markdown.is_none() || self.highlight.is_none() {
            return None;
        }
        let title = paper_title(region).unwrap_or_else(|| {
            self.fetch_pair_caption(region, key.clone(), cx);
            format!("第 {} 页 · 原文框", key.page.unwrap_or_default() + 1)
        });
        let mark = self.parameter_mark(&link.id);
        let tone = mark.map_or(region.color.unwrap_or_default(), |mark| mark.tone);
        Some(Route::Located {
            title: title.into(),
            color: PALETTE[tone as usize % PALETTE.len()],
            symbol: self.route_symbol(link, lines).map(Into::into),
            file: Path::new(&pair.path)
                .file_name()?
                .to_string_lossy()
                .into_owned()
                .into(),
            lines,
        })
    }

    fn fetch_pair_caption(&self, region: &Region, key: Arc<Key>, cx: &mut Context<Self>) {
        let Some(pdf) = self.document.as_ref().and_then(|paper| paper.pdf.as_ref()) else {
            return;
        };
        let Some(area) = region.theory.area.clone() else {
            return;
        };
        let page = pdf.current_page;
        let cached = pdf.texts.get(&page).cloned();
        let document = pdf.document.clone();
        let task = cx.background_executor().spawn(async move {
            let text = cached.or_else(|| document.page_text(page).ok().map(Arc::new))?;
            let title = anchors::extract_text(&text, &area).and_then(|value| caption(&value));
            Some((text, title))
        });
        cx.spawn(async move |this, cx| {
            let Some((text, title)) = task.await else {
                return;
            };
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
                if !Arc::ptr_eq(&current.key, &key) {
                    return;
                }
                if let Some(pdf) = app.document.as_mut().and_then(|paper| paper.pdf.as_mut()) {
                    pdf.insert_text(page, text);
                }
                if let (Route::Located { title: label, .. }, Some(value)) =
                    (&mut current.route, title)
                {
                    *label = value.into();
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

fn caption(value: &str) -> Option<String> {
    let first = value.lines().find(|line| !line.trim().is_empty())?;
    Some(truncate_text(first, 48).replace('\t', " "))
}

fn paper_title(region: &Region) -> Option<String> {
    let generated = region.theory.area.as_ref().is_some_and(|area| {
        region.label == format!("第 {} 页 · 原文框", area.page)
            || region
                .label
                .strip_prefix(&format!("第 {} 页 · 第 ", area.page))
                .and_then(|suffix| suffix.strip_suffix(" 行"))
                .is_some_and(|line| line.parse::<u32>().is_ok())
    });
    (!generated)
        .then(|| caption(&region.label))
        .flatten()
        .or_else(|| caption(&region.summary))
        .or_else(|| caption(&region.theory.start.text))
}
