use std::cell::Cell;

use gpui::{MouseButton, Point};
use heron_domain::links::{
    CodeAnchor, PageArea, QuoteAnchor, Region, Review, Role, Source, TheoryAnchor, TheoryRange,
};

use super::*;

mod adjust;
mod alignment;
mod blocks;
pub(super) use blocks::Side;
mod drawing;
mod gestures;
mod motion;
mod parameters;
pub(super) use parameters::layout::blank as blank_paper;
pub(in crate::app) use parameters::sort_band;
mod records;
mod routing;
#[cfg(test)]
pub(super) mod tests;

#[derive(Default)]
pub(super) struct PageAnchors {
    layout: Cell<Option<PageLayout>>,
    alignment: Cell<alignment::Alignment>,
    draft: Option<Draft>,
    paper_pending: Option<PaperPending>,
    adjustment: Option<adjust::Adjustment>,
    blocks: blocks::Blocks,
    paper_queue: Option<blocks::PaperQueue>,
    ink: RefCell<routing::InkRows>,
    cache_key: Option<(u64, usize)>,
    links: Vec<(usize, usize)>,
    destination_links: Vec<(usize, usize)>,
    regions_may_repeat: bool,
    children: HashMap<String, Vec<(usize, usize)>>,
    parameters: parameters::Index,
    badge_layout: RefCell<parameters::LayoutCache>,
    gutter_space: Pixels,
    pub(super) scroll: ScrollHandle,
    reveal: Cell<Option<parameters::Reveal>>,
    revealed: Cell<Option<parameters::RevealedFrame>>,
    cue: Option<(String, Instant, bool)>,
    motion: motion::Motion,
}

/// What the MCP sampler may see of the in-progress paper rectangle. Geometry in
/// document coordinates plus two lifecycle flags; no pointer state, no ids.
pub(in crate::app) struct PaperDraftSnapshot {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
    /// The rectangle was dragged on a parameter name (`Draft::records` would
    /// name it after the parameter instead of the page).
    pub parameter: bool,
    /// The user is still holding the mouse button.
    pub dragging: bool,
}

impl PageAnchors {
    pub(in crate::app) fn draft_snapshot(&self) -> Option<PaperDraftSnapshot> {
        let draft = self.draft?;
        Some(PaperDraftSnapshot {
            left: draft.start.x.min(draft.end.x),
            top: draft.start.y.min(draft.end.y),
            right: draft.start.x.max(draft.end.x),
            bottom: draft.start.y.max(draft.end.y),
            parameter: draft.parameter,
            dragging: draft.dragging,
        })
    }
}

pub(super) fn extract_text(page: &PageText, area: &PageArea) -> Option<String> {
    page.text_in_rect(NormalizedRect {
        x: area.left as f32 / UNIT,
        y: area.top as f32 / UNIT,
        width: (area.right - area.left) as f32 / UNIT,
        height: (area.bottom - area.top) as f32 / UNIT,
    })
}

impl PageAnchors {
    fn saving_hint(&self) -> Option<&'static str> {
        if self.blocks.saving_link() {
            return self.blocks.hint();
        }
        self.adjustment
            .as_ref()
            .filter(|edit| edit.saving())
            .map(adjust::Adjustment::hint)
    }

    fn displayed_area<'a>(&'a self, region: &'a Region) -> Option<&'a PageArea> {
        self.adjustment
            .as_ref()
            .and_then(|edit| edit.preview.get(&region.id))
            .or(region.theory.area.as_ref())
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(in crate::app) struct PageLayout {
    page: Bounds<Pixels>,
    visible: Bounds<Pixels>,
}

#[derive(Clone, Copy, PartialEq)]
struct Draft {
    start: Point<u32>,
    end: Point<u32>,
    dragging: bool,
    parameter: bool,
}

#[derive(Clone, Copy)]
struct PaperPending {
    start: Point<Pixels>,
    previous: Draft,
    activated: bool,
    restore_actions: bool,
}

const UNIT: f32 = 1_000_000.;

impl PageLayout {
    fn normalized(self, position: Point<Pixels>) -> Point<u32> {
        let coordinate = |offset: Pixels, length: Pixels| {
            ((offset / length).clamp(0., 1.) * UNIT).round() as u32
        };
        point(
            coordinate(position.x - self.page.left(), self.page.size.width),
            coordinate(position.y - self.page.top(), self.page.size.height),
        )
    }

    fn rect(self, start: Point<u32>, end: Point<u32>) -> Bounds<Pixels> {
        let horizontal =
            |value: u32| self.page.left() + self.page.size.width * (value as f32 / UNIT);
        let vertical = |value: u32| self.page.top() + self.page.size.height * (value as f32 / UNIT);
        Bounds::from_corners(
            point(horizontal(start.x.min(end.x)), vertical(start.y.min(end.y))),
            point(horizontal(start.x.max(end.x)), vertical(start.y.max(end.y))),
        )
    }

    fn area(self, area: &PageArea) -> Bounds<Pixels> {
        self.rect(point(area.left, area.top), point(area.right, area.bottom))
    }
}

impl HeronApp {
    pub(in crate::app) fn resume_pdf_pair(&mut self, cx: &mut Context<Self>) {
        if self.selected_link.is_none() {
            self.resume_unlinked_pair(cx);
            return;
        }
        let (Some(session), Some(document), Some(link_id), Some(region_id)) = (
            &self.session,
            &self.document,
            &self.selected_link,
            &self.selected_region,
        ) else {
            return;
        };
        let Some(digest) = &document.pdf_digest else {
            return;
        };
        let file = &session.registry().file;
        if self.reading_pair.is_some()
            || !file.regions.iter().any(|region| {
                &region.id == region_id
                    && region.theory.path == document.path
                    && !region.muted
                    && region
                        .theory
                        .area
                        .as_ref()
                        .is_some_and(|area| area.digest.eq_ignore_ascii_case(digest))
            })
        {
            return;
        }
        let Some(link) = file.links.iter().find(|link| {
            &link.id == link_id && link.region_id.as_ref() == Some(region_id) && !link.muted
        }) else {
            return;
        };
        let legacy = legacy_source_line(link);
        let id = link.id.clone();
        if self.load_paired_source(&link.code.path.clone(), None, cx) {
            self.restore_pair_sidebar();
            self.resume_pdf_target(&id, legacy, cx);
        }
    }

    pub(in crate::app) fn prepare_paper_anchors(&mut self) {
        let (Some(pair), Some(session), Some(document)) =
            (&mut self.reading_pair, &self.session, &self.document)
        else {
            return;
        };
        let (Some(pdf), Some(digest)) = (&document.pdf, &document.pdf_digest) else {
            return;
        };
        let anchors = &mut pair.anchors;
        let key = (session.state().registry_revision, pdf.current_page);
        if let Some(editor) = &self.editor {
            anchors.blocks.refresh_editor(editor);
            anchors
                .parameters
                .refresh(session, editor, &pair.path, &document.path, digest);
        }
        if anchors.cache_key == Some(key) {
            return;
        }
        if anchors.saving_hint().is_none() {
            anchors.adjustment = None;
        }
        if anchors
            .cache_key
            .is_some_and(|(_, page)| page != pdf.current_page)
        {
            anchors.layout.set(None);
            anchors.revealed.set(None);
            anchors.interrupt_motion();
            anchors.draft = None;
            anchors.paper_pending = None;
            anchors.blocks.clear_source_code_link();
        }
        let file = &session.registry().file;
        let regions: HashMap<_, _> = file
            .regions
            .iter()
            .enumerate()
            .filter_map(|(index, region)| {
                let area = region.theory.area.as_ref()?;
                (!region.muted
                    && area.page as usize == pdf.current_page + 1
                    && region.theory.path == document.path
                    && area.digest.eq_ignore_ascii_case(digest))
                .then_some((region.id.as_str(), index))
            })
            .collect();
        anchors.blocks.index_parents(file, &regions);
        let mut standalone = regions.values().copied().collect::<HashSet<_>>();
        let mut regions_may_repeat = false;
        anchors.links = file
            .links
            .iter()
            .enumerate()
            .filter_map(|(index, link)| {
                let region = *regions.get(link.region_id.as_deref()?)?;
                let current = !link.muted && link.code.path == pair.path;
                if current
                    || (file.regions[region].summary.trim().is_empty()
                        && anchors
                            .parameters
                            .remote(&file.regions[region].id)
                            .is_none())
                    || self.snapshot_ui.checkpoint_paper_stale(&link.id)
                {
                    regions_may_repeat |= !standalone.remove(&region);
                }
                current.then_some((region, index))
            })
            .collect();
        anchors.destination_links.clear();
        anchors
            .destination_links
            .extend(file.links.iter().enumerate().filter_map(|(index, link)| {
                let region = *regions.get(link.region_id.as_deref()?)?;
                (!link.muted
                    && link.code.path != pair.path
                    && file.regions[region].parent_id.is_none())
                .then_some((region, index))
            }));
        anchors.regions_may_repeat = regions_may_repeat;
        anchors.blocks.refresh_page(session, standalone, &pair.path);
        anchors.children.clear();
        for &(region, link) in &anchors.links {
            if let Some(parent) = &file.regions[region].parent_id {
                anchors
                    .children
                    .entry(parent.clone())
                    .or_default()
                    .push((region, link));
            }
        }
        anchors.cache_key = Some(key);
    }

    pub(in crate::app) fn paper_gesture_active(&self) -> bool {
        self.reading_pair.as_ref().is_some_and(|pair| {
            pair.anchors.draft.is_some_and(|draft| draft.dragging)
                || pair.anchors.paper_pending.is_some()
                || pair
                    .anchors
                    .adjustment
                    .as_ref()
                    .is_some_and(adjust::Adjustment::dragging)
                || pair.anchors.blocks.dragging()
                || pair.margins.dragging()
        })
    }

    pub(in crate::app) fn paper_box_active(&self) -> bool {
        self.paper_anchor_active() || self.margin_write_pending()
    }

    pub(super) fn paper_anchor_active(&self) -> bool {
        self.reading_pair.as_ref().is_some_and(|pair| {
            pair.anchors.draft.is_some()
                || pair.anchors.paper_pending.is_some()
                || pair.anchors.paper_queue.is_some()
                || pair.anchors.adjustment.is_some()
                || pair.anchors.blocks.busy()
        })
    }

    pub(in crate::app::reading_pair) fn paper_page_bounds(&self) -> Option<Bounds<Pixels>> {
        self.reading_pair
            .as_ref()?
            .anchors
            .layout
            .get()
            .map(|layout| layout.page)
    }

    pub(in crate::app) fn page_links(&self) -> impl Iterator<Item = (&PageArea, &Link, u32)> {
        self.indexed_page_links()
            .map(|(_, area, link, color)| (area, link, color))
    }

    // A page wire follows the same ordinary-link rules as the code side:
    // numbered parameters and stale or checkpoint-blocked links get none.
    pub(in crate::app) fn ordinary_page_wire(&self, id: &str) -> bool {
        self.reading_pair
            .as_ref()
            .is_some_and(|pair| !pair.anchors.parameters.numbered(id))
            && !self.snapshot_ui.checkpoint_blocks(id)
            && !self.stale_parameter(id)
    }

    pub(super) fn indexed_page_links(
        &self,
    ) -> impl Iterator<Item = (usize, &PageArea, &Link, u32)> {
        self.indexed_links_for(false)
            .map(|((_, i), area, link, color)| (i, area, link, color))
    }

    fn indexed_links_for(
        &self,
        include_other: bool,
    ) -> impl Iterator<Item = ((usize, usize), &PageArea, &Link, u32)> {
        self.reading_pair
            .as_ref()
            .zip(self.session.as_ref())
            .into_iter()
            .flat_map(move |(pair, session)| {
                let file = &session.registry().file;
                pair.anchors
                    .links
                    .iter()
                    .chain(
                        pair.anchors
                            .destination_links
                            .iter()
                            .filter(move |_| include_other),
                    )
                    .filter_map(move |&(region_index, link_index)| {
                        let region = file.regions.get(region_index)?;
                        let link = file.links.get(link_index)?;
                        if self.snapshot_ui.checkpoint_paper_stale(&link.id) {
                            return None;
                        }
                        let color = self.number_and_color(link).map_or_else(
                            || PALETTE[region.color.unwrap_or_default() as usize % PALETTE.len()],
                            |(_, ink)| ink,
                        );
                        let area = pair.anchors.displayed_area(region)?;
                        Some(((region_index, link_index), area, link, color))
                    })
            })
    }

    pub(in crate::app) fn page_wire_links(
        &self,
    ) -> impl Iterator<Item = ((usize, usize), &PageArea, &Link, u32)> {
        let all = self
            .session
            .as_ref()
            .is_some_and(|session| session.stroke_mode() == heron_app::StrokeMode::All);
        self.indexed_links_for(all)
    }
}
