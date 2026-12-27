//! The paper index stays in place when changing implementation. Only the lower
//! list is replaced. Both lists are projections of the same versioned registry.
use super::*;
use heron_app::session::associations::{Hit, Version};
use heron_domain::links::Region;

mod keyboard;
mod view;

#[derive(Default)]
pub(super) struct State {
    key: Option<(Version, String)>,
    link_count: usize,
    rows: Vec<Row>,
    passages: Vec<Passage>,
    scroll: UniformListScrollHandle,
    code_scroll: UniformListScrollHandle,
    selected: (Option<String>, Option<String>),
    active: Option<usize>,
    cursor: Cursor,
    height: Pixels,
    visible: bool,
}

#[derive(Clone, Copy)]
enum Row {
    Page(u32),
    Passage(usize),
}

struct Passage {
    region: usize,
    row: usize,
    depth: usize,
    links: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cursor {
    Paper(usize),
    Code(usize),
}

impl Default for Cursor {
    fn default() -> Self {
        Self::Paper(0)
    }
}

impl State {
    fn current(&self) -> Option<&Passage> {
        self.passages.get(self.active?)
    }

    fn rebuild(&mut self, session: &ProjectSession, path: &str) {
        let version = Version::current(session);
        if self
            .key
            .as_ref()
            .is_some_and(|(v, p)| *v == version && p == path)
        {
            return;
        }
        let file = &session.registry().file;
        let mut grouped = HashMap::<&str, Vec<usize>>::new();
        for (i, link) in file.links.iter().enumerate() {
            if !link.muted && link.theory.path == path {
                if let Some(id) = link.region_id.as_deref() {
                    grouped.entry(id).or_default().push(i);
                }
            }
        }
        let mut regions: Vec<_> = file
            .regions
            .iter()
            .enumerate()
            .filter(|(_, r)| !r.muted && r.theory.path == path)
            .collect();
        // The toolbar also counts Markdown links. Use this same registry
        // revision rather than scanning all regions for every link each frame.
        let link_count = regions
            .iter()
            .filter_map(|(_, region)| grouped.get(region.id.as_str()))
            .map(Vec::len)
            .sum();
        regions.retain(|(_, r)| r.theory.area.is_some());
        regions.sort_by_key(|(_, r)| r.theory.area.as_ref().map(|a| (a.page, a.top, a.left)));
        // Walk the tree in reading order. Adjacent algorithms often start
        // at the same height, so sorting all their steps together interleaves
        // the two lists. Strict containment also excludes malformed cycles.
        let by_id: HashMap<_, _> = regions.iter().map(|(i, r)| (r.id.as_str(), *i)).collect();
        let mut children = HashMap::<usize, Vec<_>>::new();
        let mut roots = Vec::new();
        for (index, region) in regions {
            let Some(area) = &region.theory.area else {
                continue;
            };
            if let Some(&parent) = region
                .parent_id
                .as_deref()
                .and_then(|id| by_id.get(id))
                .filter(|&&p| {
                    file.regions[p]
                        .theory
                        .area
                        .as_ref()
                        .is_some_and(|parent| parent.strictly_contains(area))
                })
            {
                children.entry(parent).or_default().push((area, index));
            } else {
                roots.push((index, 0usize));
            }
        }
        roots.reverse();
        if self
            .key
            .as_ref()
            .is_none_or(|(v, p)| v.generation != version.generation || p != path)
        {
            *self = Self::default();
        }
        self.link_count = link_count;
        self.rows.clear();
        self.passages.clear();
        self.selected = (None, None);
        self.active = None;
        self.cursor = Cursor::default();
        let mut previous = None;
        while let Some((region, depth)) = roots.pop() {
            let r = &file.regions[region];
            if let Some(mut row) = children.remove(&region) {
                crate::app::reading_pair::sort_band(&mut row);
                roots.extend(row.into_iter().rev().map(|(_, i)| (i, (depth + 1).min(3))));
            }
            let Some(area) = r.theory.area.as_ref() else {
                continue;
            };
            if previous != Some(area.page) {
                self.rows.push(Row::Page(area.page));
                previous = Some(area.page);
            }
            let mut links = grouped.remove(r.id.as_str()).unwrap_or_default();
            links.sort_by_key(|i| {
                let code = &file.links[*i].code;
                (&code.path, code.start, code.end)
            });
            self.rows.push(Row::Passage(self.passages.len()));
            self.passages.push(Passage {
                region,
                row: self.rows.len() - 1,
                depth,
                links,
            });
        }
        self.key = Some((version, path.to_owned()));
    }

    fn selected_code(&self, session: &ProjectSession) -> Option<usize> {
        let id = self.selected.1.as_ref()?;
        let links = &session.registry().file.links;
        self.current()?
            .links
            .iter()
            .position(|n| &links[*n].id == id)
    }

    fn follow(&mut self, session: &ProjectSession, region: &Option<String>, link: &Option<String>) {
        if &self.selected.0 == region && &self.selected.1 == link {
            return;
        }
        let changed = &self.selected.0 != region;
        self.selected.0.clone_from(region);
        self.selected.1.clone_from(link);
        let file = &session.registry().file;
        if changed {
            self.active = self
                .passages
                .iter()
                .position(|p| Some(&file.regions[p.region].id) == region.as_ref());
            self.code_scroll = UniformListScrollHandle::new();
            self.cursor = Cursor::Paper(self.active.unwrap_or_default());
            if let Some(passage) = self.current() {
                self.scroll
                    .scroll_to_item(passage.row, gpui::ScrollStrategy::Nearest);
            }
        }
        if let Some(code) = self.selected_code(session) {
            self.code_scroll
                .scroll_to_item(code, gpui::ScrollStrategy::Nearest);
            if matches!(self.cursor, Cursor::Code(_)) {
                self.cursor = Cursor::Code(code);
            }
        }
    }
}

fn title(region: &Region) -> String {
    let page = region
        .theory
        .area
        .as_ref()
        .map(|a| a.page)
        .unwrap_or_default();
    [&region.label, &region.summary, &region.theory.start.text]
        .into_iter()
        .find(|s| !s.trim().is_empty())
        .map(|s| truncate_text(s.trim(), 180))
        .unwrap_or_else(|| format!("第 {page} 页原文框"))
}

impl HeronApp {
    pub(in crate::app) fn has_relation_tab(&self) -> bool {
        self.reading_pair.is_some()
            && self.paper_index_label().is_some()
            && self.document.as_ref().is_some_and(|doc| doc.is_pdf)
    }

    // A page number is meaningful only in the exact PDF imported with the link.
    pub(in crate::app) fn first_paper_hit(&mut self, region: Option<&str>) -> Option<Hit> {
        let session = self.session.as_ref()?;
        let paper = self.document.as_ref()?;
        let pdf = paper.pdf.as_ref()?;
        let page = pdf.current_page + 1;
        let first_visit = region.is_none() && page == 1 && paper.pending_pdf_page.is_none();
        let digest = paper.pdf_digest.as_ref()?;
        let state = &mut self.sidebar.relations;
        state.rebuild(session, &paper.path);
        let file = &session.registry().file;
        state.passages.iter().find_map(|passage| {
            let r = &file.regions[passage.region];
            let area = r.theory.area.as_ref()?;
            if (!first_visit && area.page as usize != page)
                || !(1..=pdf.document.page_count()).contains(&(area.page as usize))
                || !area.digest.eq_ignore_ascii_case(digest)
                || region.is_some_and(|id| r.id != id)
            {
                return None;
            }
            passage.links.iter().find_map(|&n| {
                if region.is_none() && !session.root().join(&file.links[n].code.path).is_file() {
                    return None;
                }
                Hit::at(session, passage.region, n)
            })
        })
    }

    pub(in crate::app) fn paper_link_count(&self) -> usize {
        self.sidebar.relations.link_count
    }

    pub(in crate::app) fn prepare_relations(&mut self, height: Pixels) {
        if self.reading_pair.is_none() {
            self.sidebar.relations.visible = false;
            return;
        }
        let show_index =
            self.code_outline.sidebar_mode == SidebarMode::Relations && self.has_relation_tab();
        let (Some(session), Some(paper)) = (&self.session, &self.document) else {
            return;
        };
        let state = &mut self.sidebar.relations;
        state.rebuild(session, &paper.path);
        if !show_index {
            state.visible = false;
            return;
        }
        state.follow(session, &self.selected_region, &self.selected_link);
        let visible = self
            .reading_pair
            .as_ref()
            .is_some_and(|pair| pair.sidebar_visible());
        if (visible && !state.visible) || state.height != height {
            if let Some(passage) = state.current() {
                state
                    .scroll
                    .scroll_to_item(passage.row, gpui::ScrollStrategy::Center);
            }
            if let Some(code) = state.selected_code(session) {
                state
                    .code_scroll
                    .scroll_to_item(code, gpui::ScrollStrategy::Nearest);
            }
        }
        state.height = height;
        state.visible = visible;
    }
}
