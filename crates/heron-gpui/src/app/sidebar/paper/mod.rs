use super::*;

mod chapters;
#[cfg(test)]
mod tests;
mod view;

pub(in crate::app) use chapters::Chapters;

const GROUP: usize = 25;

#[derive(Default)]
pub(in crate::app) struct Index {
    chapters: Chapters,
    scroll: UniformListScrollHandle,
    current: Option<usize>,
    location: Option<usize>,
    selected: Option<ContextTarget>,
    selected_focus: Option<FocusHandle>,
    grid: bool,
    group: usize,
    revision: Option<u64>,
    marks: HashMap<usize, usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ContextTarget {
    Chapter(usize),
    Page(usize),
}

impl From<Chapters> for Index {
    fn from(chapters: Chapters) -> Self {
        Self {
            chapters,
            ..Self::default()
        }
    }
}

impl Index {
    pub(in crate::app) fn markdown(model: &MarkdownModel, ranges: &[(usize, usize)]) -> Self {
        Chapters::markdown(model, ranges).into()
    }

    fn show_grid(&self) -> bool {
        self.grid || self.chapters.rows.is_empty()
    }

    fn pages(&self, page: usize, total: usize) -> Range<usize> {
        if self.show_grid() {
            let start = self.group * GROUP;
            return start..(start + GROUP).min(total);
        }
        let count = total.min(if total > 999 { 3 } else { 5 });
        let start = page.saturating_sub(count / 2).min(total - count);
        start..start + count
    }

    fn follow(&mut self, location: usize) {
        if self.location == Some(location) {
            return;
        }
        self.group = location.saturating_sub(1) / GROUP;
        let current = self.chapters.at(location);
        if self.location.is_none() || self.current != current {
            self.scroll
                .scroll_to_item_strict(current.unwrap_or(0), gpui::ScrollStrategy::Top);
        }
        self.current = current;
        self.location = Some(location);
    }

    fn count_marks(&mut self, session: &ProjectSession, path: &str, digest: &str, pages: usize) {
        let revision = session.state().registry_revision;
        if self.revision == Some(revision) {
            return;
        }
        self.marks.clear();
        let path = normalize_path(path);
        for region in &session.registry().file.regions {
            let Some(area) = &region.theory.area else {
                continue;
            };
            if !region.muted
                && area.digest.eq_ignore_ascii_case(digest)
                && normalize_path(&region.theory.path) == path
                && (1..=pages).contains(&(area.page as usize))
                && area.left < area.right
                && area.top < area.bottom
                && area.right <= 1_000_000
                && area.bottom <= 1_000_000
            {
                *self.marks.entry(area.page as usize).or_default() += 1;
            }
        }
        self.revision = Some(revision);
    }
}

impl HeronApp {
    fn select_paper_context(
        &mut self,
        target: ContextTarget,
        cx: &mut Context<Self>,
    ) -> FocusHandle {
        if self.sidebar.paper.selected == Some(target) {
            if let Some(focus) = self.sidebar.paper.selected_focus.clone() {
                return focus;
            }
        }
        self.sidebar.paper.selected = Some(target);
        let focus = cx.focus_handle().tab_stop(true);
        self.sidebar.paper.selected_focus = Some(focus.clone());
        focus
    }

    pub(in crate::app) fn toggle_paper_grid(&mut self, cx: &mut Context<Self>) {
        self.sidebar.paper.grid = !self.sidebar.paper.grid;
        self.sidebar.paper.location = None;
        self.sidebar.paper.selected = None;
        self.sidebar.paper.selected_focus = None;
        cx.notify();
    }

    pub(in crate::app) fn reset_paper_index(&mut self) {
        self.sidebar.paper = Index::default();
        if matches!(
            self.code_outline.sidebar_mode,
            SidebarMode::Paper | SidebarMode::Relations
        ) {
            self.code_outline.sidebar_mode = SidebarMode::Files;
        }
    }

    pub(in crate::app) fn paper_index_label(&self) -> Option<&'static str> {
        if !self.can_pair_source() {
            return None;
        }
        let document = self.document.as_ref()?;
        if document.pdf.is_some() {
            Some("论文目录")
        } else if document.markdown.is_some() && !self.sidebar.paper.chapters.rows.is_empty() {
            Some("文档目录")
        } else {
            None
        }
    }

    pub(in crate::app) fn prepare_paper_index(&mut self) {
        if self.code_outline.sidebar_mode != SidebarMode::Paper {
            self.sidebar.paper.location = None;
            return;
        }
        if self.paper_index_label().is_none() {
            self.code_outline.sidebar_mode = SidebarMode::Files;
            return;
        }
        let Some(document) = &self.document else {
            return;
        };
        let index = &mut self.sidebar.paper;
        if let Some(pdf) = &document.pdf {
            index.follow(pdf.current_page + 1);
            if let (Some(session), Some(digest)) = (&self.session, &document.pdf_digest) {
                index.count_marks(session, &document.path, digest, pdf.document.page_count());
            }
        } else {
            index.follow(document.line as usize);
        }
    }

    fn visit_paper_location(&mut self, location: usize, cx: &mut Context<Self>) -> bool {
        if self.paper_index_label().is_none() || location == 0 {
            return false;
        }
        let Some(document) = &self.document else {
            return false;
        };
        if document.pdf.is_some() {
            if !self.go_to_pdf_page(location - 1, cx) {
                return false;
            }
        } else {
            if location > document.lines.len() || self.guard_paper_navigation(cx) {
                return false;
            }
            if let Some(document) = &mut self.document {
                document.line = location as u32;
            }
            self.scroll_markdown_to_line(location as u32);
            self.save_current_reading_position(false, cx);
        }
        self.sidebar.paper.grid = false;
        self.sidebar.paper.location = None;
        self.sidebar.paper.selected = None;
        self.sidebar.paper.selected_focus = None;
        self.reveal_pair_side(false, cx);
        self.dismiss_pair_drawer(cx);
        cx.notify();
        true
    }
}
