use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::Bounds;
use heron_domain::links::{CodeAnchor, CodeBlock, Link, Region};

use super::normalize_path;

pub(super) const CANVAS_SHEET_PADDING: f32 = 16.0;
pub(super) const CANVAS_NARROW_WIDTH: f32 = 680.0;
pub(super) const CANVAS_MOVE_THRESHOLD: f32 = 4.0;
pub(super) const CANVAS_RESIZE_THRESHOLD: f32 = 3.0;
pub(super) const CANVAS_HANDLE_HIT_SIZE: f32 = 24.0;
pub(super) const CANVAS_PORT_HIT_RADIUS: f32 = 12.0;
pub(super) const CANVAS_WIRE_HIT_WIDTH: f32 = 12.0;
pub(super) const CANVAS_MIN_CARD_WIDTH: f32 = 180.0;
pub(super) const CANVAS_MIN_CARD_HEIGHT: f32 = 72.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct CanvasPoint {
    pub x: f32,
    pub y: f32,
}

impl CanvasPoint {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn shifted(self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
        }
    }

    pub fn distance(self, other: Self) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        (dx * dx + dy * dy).sqrt()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct CanvasRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl CanvasRect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    pub fn center(self) -> CanvasPoint {
        CanvasPoint::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn contains(self, point: CanvasPoint) -> bool {
        point.x >= self.x
            && point.x <= self.right()
            && point.y >= self.y
            && point.y <= self.bottom()
    }

    pub fn intersects(self, other: Self) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }

    pub fn shifted(self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }

    pub fn inset(self, amount: f32) -> Self {
        Self {
            x: self.x + amount,
            y: self.y + amount,
            width: (self.width - amount * 2.0).max(0.0),
            height: (self.height - amount * 2.0).max(0.0),
        }
    }

    pub fn area(self) -> f32 {
        self.width.max(0.0) * self.height.max(0.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct CanvasViewport {
    pub width: u32,
    pub height: u32,
}

impl CanvasViewport {
    pub fn is_narrow(self) -> bool {
        (self.width as f32) < CANVAS_NARROW_WIDTH
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct CanvasBounds {
    pub origin_x: f32,
    pub origin_y: f32,
    pub width: f32,
    pub height: f32,
}

impl CanvasBounds {
    pub fn from_bounds(bounds: Bounds<gpui::Pixels>) -> Self {
        Self {
            origin_x: f32::from(bounds.origin.x),
            origin_y: f32::from(bounds.origin.y),
            width: f32::from(bounds.size.width).max(1.0),
            height: f32::from(bounds.size.height).max(1.0),
        }
    }

    pub fn local_point(self, window_x: f32, window_y: f32) -> CanvasPoint {
        CanvasPoint::new(window_x - self.origin_x, window_y - self.origin_y)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CanvasTarget {
    Region { id: String },
    LinkNote { link_id: String },
}

impl CanvasTarget {
    pub fn note_key(&self) -> Option<String> {
        match self {
            Self::Region { id } => Some(id.clone()),
            Self::LinkNote { link_id } => Some(format!("link-note:{link_id}")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CanvasMenuSubject {
    Target(CanvasTarget),
    Link { link_id: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CanvasCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl CanvasCorner {
    pub fn is_left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft)
    }

    pub fn is_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight)
    }

    pub fn point(self, rect: CanvasRect) -> CanvasPoint {
        match self {
            Self::TopLeft => CanvasPoint::new(rect.x, rect.y),
            Self::TopRight => CanvasPoint::new(rect.right(), rect.y),
            Self::BottomLeft => CanvasPoint::new(rect.x, rect.bottom()),
            Self::BottomRight => CanvasPoint::new(rect.right(), rect.bottom()),
        }
    }
}

pub(super) const CANVAS_CORNERS: [CanvasCorner; 4] = [
    CanvasCorner::TopLeft,
    CanvasCorner::TopRight,
    CanvasCorner::BottomLeft,
    CanvasCorner::BottomRight,
];

#[derive(Clone, Debug, PartialEq)]
pub(super) enum CanvasHit {
    EditButton {
        target: CanvasTarget,
    },
    ResizeHandle {
        target: CanvasTarget,
        corner: CanvasCorner,
    },
    Port {
        region_id: String,
    },
    CodePort {
        key: String,
    },
    Wire {
        link_id: String,
    },
    CodeCard {
        key: String,
    },
    LinkNote {
        link_id: String,
    },
    Region {
        id: String,
    },
    Empty,
}

#[derive(Clone, Debug)]
pub(super) struct CanvasRegionBox {
    pub id: String,
    pub parent_id: Option<String>,
    pub label: String,
    pub summary: String,
    pub kind: String,
    pub color: u8,
    pub stale: bool,
    pub rect: CanvasRect,
    pub auto_rect: CanvasRect,
    pub output_port: CanvasPoint,
    pub edit_button: CanvasRect,
    pub summary_lines: usize,
}

#[derive(Clone, Debug)]
pub(super) struct CanvasCodeBox {
    pub key: String,
    pub title: String,
    pub snippet: String,
    pub rect: CanvasRect,
    pub input_port: CanvasPoint,
    pub snippet_lines: usize,
}

#[derive(Clone, Debug)]
pub(super) struct CanvasNoteBox {
    pub key: String,
    pub link_id: String,
    pub text: String,
    pub role: String,
    pub color: u8,
    pub stale: bool,
    pub rect: CanvasRect,
    pub auto_rect: CanvasRect,
    pub edit_button: CanvasRect,
    pub text_lines: usize,
}

#[derive(Clone, Debug)]
pub(super) struct CanvasWire {
    pub link_id: String,
    pub region_id: String,
    pub code_key: String,
    pub from: CanvasPoint,
    pub to: CanvasPoint,
    pub color: u8,
    pub has_note: bool,
}

#[derive(Clone, Debug)]
pub(super) struct CanvasBaseScene {
    pub viewport: CanvasViewport,
    pub sheet: CanvasRect,
    pub narrow: bool,
    pub content_height: f32,
    pub regions: Vec<CanvasRegionBox>,
    pub code_cards: Vec<CanvasCodeBox>,
    pub notes: Vec<CanvasNoteBox>,
    pub wires: Vec<CanvasWire>,
    region_indices: HashMap<String, usize>,
    code_indices: HashMap<String, usize>,
}

impl CanvasBaseScene {
    #[allow(clippy::too_many_arguments)] // debt: 参数聚合后再去掉
    pub fn build(
        document_path: &str,
        regions: &[Region],
        links: &[Link],
        code_blocks: &[CodeBlock],
        positions: &[CanvasSavedPosition],
        pdf_page: Option<usize>,
        pdf_digest: Option<&str>,
        viewport: CanvasViewport,
    ) -> Self {
        let width = viewport.width as f32;
        let height = viewport.height as f32;
        let narrow = viewport.is_narrow();
        let sheet = CanvasRect::new(
            CANVAS_SHEET_PADDING,
            CANVAS_SHEET_PADDING,
            (width - CANVAS_SHEET_PADDING * 2.0).max(80.0),
            (height - CANVAS_SHEET_PADDING * 2.0).max(80.0),
        );
        let normalized_document = normalize_path(document_path);
        let page_number = pdf_page.map(|page| page as u32 + 1).unwrap_or(0);
        let position_map: HashMap<(String, String, u32), &CanvasSavedPosition> = positions
            .iter()
            .map(|position| {
                (
                    (
                        normalize_path(&position.document_path),
                        position.note_key.clone(),
                        position.page,
                    ),
                    position,
                )
            })
            .collect();

        let mut visible_regions: Vec<&Region> = regions
            .iter()
            .filter(|region| !region.muted)
            .filter(|region| normalize_path(&region.theory.path) == normalized_document)
            .filter(|region| {
                if let Some(page) = pdf_page {
                    region
                        .theory
                        .area
                        .as_ref()
                        .is_none_or(|area| area.page as usize == page + 1)
                } else {
                    true
                }
            })
            .collect();
        visible_regions.sort_by(|left, right| {
            let left_y = region_anchor_order(left);
            let right_y = region_anchor_order(right);
            left_y
                .partial_cmp(&right_y)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| left.id.cmp(&right.id))
        });

        let margin = if narrow { 12.0 } else { 28.0 };
        let gap = if narrow { 18.0 } else { 28.0 };
        let rail_width = if narrow {
            (width - margin * 2.0).max(120.0)
        } else {
            (width * 0.30).clamp(210.0, 272.0)
        };
        let paper_width = if narrow {
            rail_width
        } else {
            (width - rail_width - margin * 2.0 - gap).max(220.0)
        };
        let paper_x = margin;
        let rail_x = if narrow {
            margin
        } else {
            width - margin - rail_width
        };

        let mut region_boxes = Vec::with_capacity(visible_regions.len());
        let mut note_inputs: Vec<(usize, &Link)> = Vec::new();
        let mut links_by_region: HashMap<&str, Vec<&Link>> = HashMap::new();
        for link in links.iter().filter(|link| !link.muted) {
            if let Some(region_id) = link.region_id.as_deref() {
                links_by_region.entry(region_id).or_default().push(link);
            }
        }
        let mut left_y = margin;
        for region in &visible_regions {
            let region_key = region.id.as_str();
            let stale = region.theory.area.as_ref().is_some_and(|area| {
                pdf_digest.is_some_and(|digest| !area.digest.eq_ignore_ascii_case(digest))
            });
            let summary_lines = estimate_text_lines(&region.summary, paper_width - 24.0, 5, 1);
            let region_height = (64.0 + summary_lines as f32 * 17.0).clamp(88.0, 196.0);
            let auto_rect = CanvasRect::new(paper_x, left_y, paper_width, region_height);
            let mut rect = auto_rect;
            let saved_position = position_map.get(&(
                normalized_document.clone(),
                region_key.to_string(),
                page_number,
            ));
            if let Some(position) = saved_position {
                apply_saved_position(&mut rect, auto_rect, position, width, height);
            }
            let has_saved_height = saved_position.is_some_and(|position| position.height.is_some());
            let max_lines = if has_saved_height {
                ((rect.height - 38.0) / 17.0).floor().max(1.0) as usize
            } else {
                5
            };
            let summary_lines =
                estimate_text_lines(&region.summary, rect.width - 24.0, max_lines, 1);
            if !has_saved_height {
                rect.height = (64.0 + summary_lines as f32 * 17.0).clamp(88.0, 196.0);
                clamp_card_rect(&mut rect, width, height);
            }
            let edit_button = CanvasRect::new(rect.right() - 72.0, rect.y + 9.0, 58.0, 22.0);
            let output_port = if narrow {
                CanvasPoint::new(rect.center().x, rect.bottom())
            } else {
                CanvasPoint::new(rect.right(), rect.center().y)
            };
            let region_index = region_boxes.len();
            region_boxes.push(CanvasRegionBox {
                id: region.id.clone(),
                parent_id: region.parent_id.clone(),
                label: region.label.clone(),
                summary: region.summary.clone(),
                kind: region_kind_label(region.kind),
                color: region.color.unwrap_or(0),
                stale,
                rect,
                auto_rect,
                output_port,
                edit_button,
                summary_lines,
            });
            left_y = auto_rect.bottom() + 10.0;

            if let Some(region_links) = links_by_region.get(region.id.as_str()) {
                for link in region_links {
                    note_inputs.push((region_index, *link));
                }
            }
        }

        let mut note_boxes = Vec::with_capacity(note_inputs.len());
        for (region_index, link) in note_inputs {
            let region_box = &region_boxes[region_index];
            let note_key = format!("link-note:{}", link.id);
            let note_x = if narrow {
                region_box.rect.x
            } else {
                (region_box.rect.x + 22.0).min(width - margin - 160.0)
            };
            let note_width = if narrow {
                region_box.rect.width
            } else {
                (region_box.rect.width - 22.0).max(160.0)
            };
            let display_text = if link.note.trim().is_empty() {
                "添加批注…".to_string()
            } else {
                link.note.clone()
            };
            let text_lines = estimate_text_lines(&display_text, note_width - 24.0, 4, 1);
            let note_height = (56.0 + text_lines as f32 * 17.0).clamp(82.0, 278.0);
            let auto_y = left_y;
            let mut auto_rect = CanvasRect::new(note_x, auto_y, note_width, note_height);
            clamp_card_rect(&mut auto_rect, width, height);
            let mut rect = auto_rect;
            let saved_position =
                position_map.get(&(normalized_document.clone(), note_key.clone(), page_number));
            if let Some(position) = saved_position {
                apply_saved_position(&mut rect, auto_rect, position, width, height);
            }
            let has_saved_height = saved_position.is_some_and(|position| position.height.is_some());
            let max_lines = if has_saved_height {
                ((rect.height - 38.0) / 17.0).floor().max(1.0) as usize
            } else {
                4
            };
            let text_lines = estimate_text_lines(&display_text, rect.width - 24.0, max_lines, 1);
            if !has_saved_height {
                rect.height = (56.0 + text_lines as f32 * 17.0).clamp(82.0, 278.0);
                clamp_card_rect(&mut rect, width, height);
            }
            let edit_button = CanvasRect::new(rect.x + 10.0, rect.bottom() - 30.0, 64.0, 22.0);
            note_boxes.push(CanvasNoteBox {
                key: note_key,
                link_id: link.id.clone(),
                text: link.note.clone(),
                role: role_label(link.role),
                color: region_box.color,
                stale: region_box.stale,
                rect,
                auto_rect,
                edit_button,
                text_lines,
            });
            left_y = auto_rect.bottom() + 8.0;
        }
        if !region_boxes.is_empty() || !note_boxes.is_empty() {
            left_y += margin;
        }

        let mut code_inputs: Vec<(String, String, String)> = Vec::new();
        let mut seen_codes = HashSet::new();
        for block in code_blocks {
            let key = code_key(&block.code);
            if seen_codes.insert(key.clone()) {
                code_inputs.push((
                    key,
                    format!(
                        "{}:{}-{}",
                        block.code.path, block.code.start, block.code.end
                    ),
                    block.code.snippet.clone(),
                ));
            }
        }
        let visible_region_ids: HashSet<&str> = visible_regions
            .iter()
            .map(|region| region.id.as_str())
            .collect();
        for link in links.iter().filter(|link| !link.muted) {
            let belongs = link
                .region_id
                .as_deref()
                .is_some_and(|id| visible_region_ids.contains(id));
            if !belongs {
                continue;
            }
            let key = code_key(&link.code);
            if seen_codes.insert(key.clone()) {
                code_inputs.push((
                    key,
                    format!("{}:{}-{}", link.code.path, link.code.start, link.code.end),
                    link.code.snippet.clone(),
                ));
            }
        }
        let code_start_y = if narrow { left_y } else { margin };
        let mut code_boxes = Vec::with_capacity(code_inputs.len());
        let mut code_y = code_start_y;
        for (key, title, snippet) in code_inputs {
            let snippet_lines = estimate_text_lines(&snippet, rail_width - 24.0, 4, 1);
            let height = (54.0 + snippet_lines as f32 * 16.0).clamp(78.0, 146.0);
            let rect = CanvasRect::new(rail_x, code_y, rail_width, height);
            let input_port = if narrow {
                CanvasPoint::new(rect.center().x, rect.y)
            } else {
                CanvasPoint::new(rect.x, rect.center().y)
            };
            code_boxes.push(CanvasCodeBox {
                key,
                title,
                snippet,
                rect,
                input_port,
                snippet_lines,
            });
            code_y = rect.bottom() + 12.0;
        }

        let cards_bottom = region_boxes
            .iter()
            .map(|region| region.rect.bottom())
            .chain(note_boxes.iter().map(|note| note.rect.bottom()))
            .fold(0.0f32, f32::max);
        let high_water = left_y
            .max(code_y)
            .max(height)
            .max(cards_bottom)
            .max(margin * 2.0 + 80.0);
        let content_height = high_water + 18.0;

        let region_wire_indices: HashMap<&str, usize> = region_boxes
            .iter()
            .enumerate()
            .map(|(index, region)| (region.id.as_str(), index))
            .collect();
        let code_wire_indices: HashMap<&str, usize> = code_boxes
            .iter()
            .enumerate()
            .map(|(index, code)| (code.key.as_str(), index))
            .collect();
        let mut wires = Vec::new();
        for link in links.iter().filter(|link| !link.muted) {
            let Some(&region_index) = link
                .region_id
                .as_deref()
                .and_then(|id| region_wire_indices.get(id))
            else {
                continue;
            };
            let key = code_key(&link.code);
            let Some(&code_index) = code_wire_indices.get(key.as_str()) else {
                continue;
            };
            let region_box = &region_boxes[region_index];
            let code_box = &code_boxes[code_index];
            wires.push(CanvasWire {
                link_id: link.id.clone(),
                region_id: region_box.id.clone(),
                code_key: key,
                from: region_box.output_port,
                to: code_box.input_port,
                color: region_box.color,
                has_note: !link.note.trim().is_empty(),
            });
        }

        let region_indices = region_boxes
            .iter()
            .enumerate()
            .map(|(index, region)| (region.id.clone(), index))
            .collect();
        let code_indices = code_boxes
            .iter()
            .enumerate()
            .map(|(index, code)| (code.key.clone(), index))
            .collect();
        Self {
            viewport,
            sheet,
            narrow,
            content_height,
            regions: region_boxes,
            code_cards: code_boxes,
            notes: note_boxes,
            wires,
            region_indices,
            code_indices,
        }
    }

    pub fn max_scroll(&self) -> f32 {
        (self.content_height - self.viewport.height as f32).max(0.0)
    }

    pub fn region(&self, id: &str) -> Option<&CanvasRegionBox> {
        self.region_indices
            .get(id)
            .and_then(|index| self.regions.get(*index))
    }

    pub fn note(&self, key: &str) -> Option<&CanvasNoteBox> {
        self.notes.iter().find(|note| note.key == key)
    }

    pub fn code(&self, key: &str) -> Option<&CanvasCodeBox> {
        self.code_indices
            .get(key)
            .and_then(|index| self.code_cards.get(*index))
    }

    pub fn rect_for_target(&self, target: &CanvasTarget) -> Option<CanvasRect> {
        match target {
            CanvasTarget::Region { id } => self.region(id).map(|region| region.rect),
            CanvasTarget::LinkNote { link_id } => self
                .note(&format!("link-note:{link_id}"))
                .map(|note| note.rect),
        }
    }

    pub fn auto_rect_for_target(&self, target: &CanvasTarget) -> Option<CanvasRect> {
        match target {
            CanvasTarget::Region { id } => self.region(id).map(|region| region.auto_rect),
            CanvasTarget::LinkNote { link_id } => self
                .note(&format!("link-note:{link_id}"))
                .map(|note| note.auto_rect),
        }
    }

    pub fn hit_test(&self, point: CanvasPoint, scroll_y: f32) -> CanvasHit {
        let content_point = point.shifted(0.0, scroll_y);
        for region in &self.regions {
            if edit_button_contains(region.edit_button, content_point) {
                return CanvasHit::EditButton {
                    target: CanvasTarget::Region {
                        id: region.id.clone(),
                    },
                };
            }
        }
        for note in &self.notes {
            if edit_button_contains(note.edit_button, content_point) {
                return CanvasHit::EditButton {
                    target: CanvasTarget::LinkNote {
                        link_id: note.link_id.clone(),
                    },
                };
            }
        }
        for region in &self.regions {
            if let Some(corner) = resize_corner_at(region.rect, content_point) {
                return CanvasHit::ResizeHandle {
                    target: CanvasTarget::Region {
                        id: region.id.clone(),
                    },
                    corner,
                };
            }
        }
        for note in &self.notes {
            if let Some(corner) = resize_corner_at(note.rect, content_point)
                .filter(|corner| *corner == CanvasCorner::BottomRight)
            {
                return CanvasHit::ResizeHandle {
                    target: CanvasTarget::LinkNote {
                        link_id: note.link_id.clone(),
                    },
                    corner,
                };
            }
        }
        for region in &self.regions {
            if region.output_port.distance(content_point) <= CANVAS_PORT_HIT_RADIUS {
                return CanvasHit::Port {
                    region_id: region.id.clone(),
                };
            }
        }
        for code in &self.code_cards {
            if code.input_port.distance(content_point) <= CANVAS_PORT_HIT_RADIUS {
                return CanvasHit::CodePort {
                    key: code.key.clone(),
                };
            }
        }
        let mut closest_wire: Option<(f32, &str)> = None;
        for wire in &self.wires {
            let bounds = wire_bounds(wire.from, wire.to, self.narrow);
            if !bounds.contains(content_point) {
                continue;
            }
            let distance = cubic_distance(content_point, wire.from, wire.to, self.narrow);
            if distance > CANVAS_WIRE_HIT_WIDTH / 2.0 {
                continue;
            }
            if closest_wire.is_none_or(|(best, _)| distance < best) {
                closest_wire = Some((distance, wire.link_id.as_str()));
            }
        }
        if let Some((_, link_id)) = closest_wire {
            return CanvasHit::Wire {
                link_id: (*link_id).to_string(),
            };
        }
        for code in &self.code_cards {
            if code.rect.contains(content_point) {
                return CanvasHit::CodeCard {
                    key: code.key.clone(),
                };
            }
        }
        for note in &self.notes {
            if note.rect.contains(content_point) {
                return CanvasHit::LinkNote {
                    link_id: note.link_id.clone(),
                };
            }
        }
        let mut smallest_region: Option<&CanvasRegionBox> = None;
        for region in self
            .regions
            .iter()
            .filter(|region| region.rect.contains(content_point))
        {
            if smallest_region.is_none_or(|best| region.rect.area() < best.rect.area()) {
                smallest_region = Some(region);
            }
        }
        if let Some(region) = smallest_region {
            return CanvasHit::Region {
                id: region.id.clone(),
            };
        }
        CanvasHit::Empty
    }

    pub fn hit_code_card(&self, point: CanvasPoint, scroll_y: f32) -> Option<String> {
        let content_point = point.shifted(0.0, scroll_y);
        self.code_cards
            .iter()
            .find(|code| code.rect.inset(-8.0).contains(content_point))
            .map(|code| code.key.clone())
    }

    pub fn hit_region_endpoint(&self, point: CanvasPoint, scroll_y: f32) -> Option<String> {
        let content_point = point.shifted(0.0, scroll_y);
        if let Some(region) = self
            .regions
            .iter()
            .find(|region| region.output_port.distance(content_point) <= CANVAS_PORT_HIT_RADIUS)
        {
            return Some(region.id.clone());
        }
        self.regions
            .iter()
            .filter(|region| region.rect.contains(content_point))
            .min_by(|left, right| left.rect.area().total_cmp(&right.rect.area()))
            .map(|region| region.id.clone())
    }

    pub fn drop_parent_for(
        &self,
        dragged_region: &str,
        preview: CanvasRect,
        scroll_y: f32,
        pointer: CanvasPoint,
    ) -> Option<String> {
        let content_pointer = pointer.shifted(0.0, scroll_y);
        self.regions
            .iter()
            .filter(|region| region.id != dragged_region)
            .filter(|region| region.rect.contains(content_pointer))
            .filter(|region| rect_contains_rect(region.rect, preview))
            .filter(|region| !would_create_parent_cycle(self, dragged_region, &region.id))
            .min_by(|left, right| left.rect.area().total_cmp(&right.rect.area()))
            .map(|region| region.id.clone())
    }

    pub fn descendant_regions(&self, root_id: &str) -> Vec<(String, CanvasRect)> {
        let mut ancestors = vec![root_id.to_string()];
        let mut descendants = Vec::new();
        loop {
            let mut added = false;
            for region in &self.regions {
                let Some(parent_id) = region.parent_id.as_deref() else {
                    continue;
                };
                if ancestors.iter().any(|id| id == parent_id)
                    && !ancestors.iter().any(|id| id == &region.id)
                {
                    ancestors.push(region.id.clone());
                    descendants.push((region.id.clone(), region.rect));
                    added = true;
                }
            }
            if !added {
                return descendants;
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CanvasSavedPosition {
    pub document_path: String,
    pub note_key: String,
    pub page: u32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: Option<i32>,
    pub inline: bool,
}

#[derive(Clone, Debug)]
pub(super) struct CanvasMovedRegion {
    pub id: String,
    pub original_rect: CanvasRect,
    pub preview_rect: CanvasRect,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CanvasWireEnd {
    Region(String),
    Code(String),
}

#[derive(Clone, Debug)]
pub(super) enum CanvasDrag {
    Move {
        target: CanvasTarget,
        start_pointer: CanvasPoint,
        original_rect: CanvasRect,
        preview_rect: CanvasRect,
        moved: bool,
        nest_mode: bool,
        drop_parent: Option<String>,
        followers: Vec<CanvasMovedRegion>,
    },
    Resize {
        target: CanvasTarget,
        corner: CanvasCorner,
        start_pointer: CanvasPoint,
        original_rect: CanvasRect,
        preview_rect: CanvasRect,
        moved: bool,
    },
    Wire {
        origin: CanvasWireEnd,
        start: CanvasPoint,
        current: CanvasPoint,
        target: Option<CanvasWireEnd>,
        existing_link: Option<String>,
        rejected: Option<String>,
    },
    Rewire {
        link_id: String,
        endpoint: CanvasWireEnd,
        original_from: CanvasPoint,
        original_to: CanvasPoint,
        start_pointer: CanvasPoint,
        current: CanvasPoint,
        moved: bool,
        target: Option<CanvasWireEnd>,
        rejected: Option<String>,
    },
}

impl CanvasDrag {}

pub(super) struct CanvasState {
    pub active: bool,
    pub return_pair: Option<Box<super::reading_pair::CanvasPair>>,
    pub scroll_y: f32,
    pub drag: Option<CanvasDrag>,
    pub hover: Option<CanvasHit>,
    pub menu: Option<CanvasActionMenu>,
    pub pending_rewire: Option<String>,
    pub bounds: Rc<Cell<CanvasBounds>>,
    pub scene: RefCell<Option<CanvasSceneCache>>,
    pub note_edit: Option<CanvasNoteEdit>,
    pub note_cursor: usize,
    pub note_anchor: Option<usize>,
    pub note_marked_range: Option<Range<usize>>,
    pub note_selecting: bool,
    pub note_last_bounds: Option<Bounds<gpui::Pixels>>,
    pub note_layout: Vec<CanvasNoteGlyphPosition>,
    pub note_scroll_y: f32,
    pub note_max_scroll: f32,
    pub note_follow_cursor: bool,
    pub note_history: Vec<String>,
    pub note_history_index: usize,
    pub note_typing_group: bool,
    pub note_feedback: Option<String>,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            active: false,
            return_pair: None,
            scroll_y: 0.0,
            drag: None,
            hover: None,
            menu: None,
            pending_rewire: None,
            bounds: Rc::new(Cell::new(CanvasBounds::default())),
            scene: RefCell::new(None),
            note_edit: None,
            note_cursor: 0,
            note_anchor: None,
            note_marked_range: None,
            note_selecting: false,
            note_last_bounds: None,
            note_layout: Vec::new(),
            note_scroll_y: 0.0,
            note_max_scroll: 0.0,
            note_follow_cursor: false,
            note_history: Vec::new(),
            note_history_index: 0,
            note_typing_group: false,
            note_feedback: None,
        }
    }
}

impl CanvasState {
    pub fn reset_for_project(&mut self) {
        self.active = false;
        self.return_pair = None;
        self.scroll_y = 0.0;
        self.drag = None;
        self.hover = None;
        self.menu = None;
        self.pending_rewire = None;
        self.note_edit = None;
        self.note_cursor = 0;
        self.note_anchor = None;
        self.note_marked_range = None;
        self.note_selecting = false;
        self.note_last_bounds = None;
        self.note_layout.clear();
        self.note_scroll_y = 0.0;
        self.note_max_scroll = 0.0;
        self.note_follow_cursor = false;
        self.note_history.clear();
        self.note_history_index = 0;
        self.note_typing_group = false;
        self.note_feedback = None;
        self.scene.borrow_mut().take();
    }

    pub fn scene_for(
        &self,
        key: SceneCacheKey,
        build: impl FnOnce() -> CanvasBaseScene,
    ) -> Arc<CanvasBaseScene> {
        if let Some(scene) = self.cached_scene(&key) {
            return scene;
        }
        let scene = Arc::new(build());
        *self.scene.borrow_mut() = Some(CanvasSceneCache {
            key,
            scene: scene.clone(),
        });
        scene
    }

    pub fn cached_scene(&self, key: &SceneCacheKey) -> Option<Arc<CanvasBaseScene>> {
        let cache = self.scene.borrow();
        cache
            .as_ref()
            .filter(|cache| cache.key == *key)
            .map(|cache| cache.scene.clone())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct CanvasActionMenu {
    pub subject: CanvasMenuSubject,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SceneCacheKey {
    pub generation: u64,
    pub revision: u64,
    pub document: String,
    pub pdf_page: Option<usize>,
    pub pdf_digest: Option<String>,
    pub viewport: CanvasViewport,
}

pub(super) struct CanvasSceneCache {
    key: SceneCacheKey,
    scene: Arc<CanvasBaseScene>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CanvasNoteTarget {
    Sticky { id: Option<String>, serial: u64 },
    RegionSummary { region_id: String },
    LinkNote { link_id: String },
}

#[derive(Clone, Debug)]
pub(super) struct CanvasNoteEdit {
    pub target: CanvasNoteTarget,
    pub text: String,
    pub original: String,
    pub error: Option<String>,
}

impl CanvasNoteEdit {
    pub fn target(&self) -> &CanvasNoteTarget {
        &self.target
    }

    pub fn is_dirty(&self) -> bool {
        self.text != self.original
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct CanvasNoteGlyphPosition {
    pub byte: usize,
    pub x: f32,
    pub y: f32,
    pub line_height: f32,
}

pub(super) fn code_key(anchor: &CodeAnchor) -> String {
    format!(
        "{}:{}:{}:{}:{}:{}",
        anchor.path,
        anchor.start,
        anchor.end,
        anchor
            .start_column
            .map_or_else(|| "none".to_string(), |value| value.to_string()),
        anchor
            .end_column
            .map_or_else(|| "none".to_string(), |value| value.to_string()),
        anchor.hash
    )
}

fn region_anchor_order(region: &Region) -> f32 {
    if let Some(area) = &region.theory.area {
        return area.top as f32 / 1_000_000.0;
    }
    let start = &region.theory.start;
    if start.ordinal > 0 {
        start.ordinal as f32
    } else {
        start.text.chars().take(32).map(|ch| ch as u32).sum::<u32>() as f32 / 1_000_000.0
    }
}

fn apply_saved_position(
    rect: &mut CanvasRect,
    auto_rect: CanvasRect,
    position: &CanvasSavedPosition,
    canvas_width: f32,
    canvas_height: f32,
) {
    let x_fraction = position.x.clamp(0, 1_000_000) as f32 / 1_000_000.0;
    let y_fraction = position.y.clamp(-1_000_000, 1_000_000) as f32 / 1_000_000.0;
    let width_fraction = position.width.clamp(1, 1_000_000) as f32 / 1_000_000.0;
    let minimum_width = CANVAS_MIN_CARD_WIDTH.min(canvas_width - 16.0);
    let minimum_height = CANVAS_MIN_CARD_HEIGHT.min((canvas_height - 16.0).max(48.0));
    if position.page > 0 {
        rect.x = x_fraction * canvas_width;
        rect.y = y_fraction * canvas_height;
    } else {
        rect.x = x_fraction * canvas_width;
        rect.y = auto_rect.y + y_fraction * canvas_height;
    }
    rect.width = (width_fraction * canvas_width).max(minimum_width);
    if let Some(saved_height) = position.height {
        let height_fraction = saved_height.clamp(1, 1_000_000) as f32 / 1_000_000.0;
        rect.height = (height_fraction * canvas_height).max(minimum_height);
    }
    clamp_card_rect(rect, canvas_width, canvas_height);
}

pub(super) fn clamp_card_rect(rect: &mut CanvasRect, canvas_width: f32, canvas_height: f32) {
    let minimum_width = CANVAS_MIN_CARD_WIDTH.min((canvas_width - 8.0).max(80.0));
    rect.width = rect
        .width
        .clamp(minimum_width, (canvas_width - 8.0).max(minimum_width));
    rect.x = rect
        .x
        .clamp(4.0, (canvas_width - rect.width - 4.0).max(4.0));
    let minimum_height = CANVAS_MIN_CARD_HEIGHT.min((canvas_height - 8.0).max(48.0));
    rect.height = rect
        .height
        .clamp(minimum_height, (canvas_height - 8.0).max(minimum_height));
    rect.y = rect.y.max(4.0);
}

pub(super) fn saved_position_from_rect(
    document_path: &str,
    target: &CanvasTarget,
    preview: CanvasRect,
    auto_rect: CanvasRect,
    viewport: CanvasViewport,
    page: u32,
    inline: bool,
) -> Option<CanvasSavedPosition> {
    let note_key = target.note_key()?;
    let width = viewport.width.max(1) as f32;
    let height = viewport.height.max(1) as f32;
    let y = if page > 0 {
        ((preview.y / height) * 1_000_000.0)
            .round()
            .clamp(0.0, 1_000_000.0) as i32
    } else {
        (((preview.y - auto_rect.y) / height) * 1_000_000.0)
            .round()
            .clamp(-1_000_000.0, 1_000_000.0) as i32
    };
    Some(CanvasSavedPosition {
        document_path: document_path.to_string(),
        note_key,
        page,
        x: ((preview.x / width) * 1_000_000.0)
            .round()
            .clamp(0.0, 1_000_000.0) as i32,
        y,
        width: ((preview.width / width) * 1_000_000.0)
            .round()
            .clamp(1.0, 1_000_000.0) as i32,
        height: Some(
            ((preview.height / height) * 1_000_000.0)
                .round()
                .clamp(1.0, 1_000_000.0) as i32,
        ),
        inline,
    })
}

pub(super) fn updated_move_rect(drag: &mut CanvasDrag, pointer: CanvasPoint) {
    if let CanvasDrag::Move {
        start_pointer,
        original_rect,
        preview_rect,
        moved,
        followers,
        ..
    } = drag
    {
        let dx = pointer.x - start_pointer.x;
        let dy = pointer.y - start_pointer.y;
        if (dx * dx + dy * dy).sqrt() >= CANVAS_MOVE_THRESHOLD {
            *moved = true;
        }
        *preview_rect = original_rect.shifted(dx, dy);
        for follower in followers {
            follower.preview_rect = follower.original_rect.shifted(dx, dy);
        }
    }
}

pub(super) fn align_move_followers(drag: &mut CanvasDrag) {
    if let CanvasDrag::Move {
        original_rect,
        preview_rect,
        followers,
        ..
    } = drag
    {
        let dx = preview_rect.x - original_rect.x;
        let dy = preview_rect.y - original_rect.y;
        for follower in followers {
            follower.preview_rect = follower.original_rect.shifted(dx, dy);
        }
    }
}

pub(super) fn updated_rewire_drag(drag: &mut CanvasDrag, pointer: CanvasPoint) {
    if let CanvasDrag::Rewire {
        start_pointer,
        current,
        moved,
        ..
    } = drag
    {
        let dx = pointer.x - start_pointer.x;
        let dy = pointer.y - start_pointer.y;
        if (dx * dx + dy * dy).sqrt() >= CANVAS_MOVE_THRESHOLD {
            *moved = true;
        }
        *current = pointer;
    }
}

pub(super) fn rect_contains_rect(outer: CanvasRect, inner: CanvasRect) -> bool {
    outer.x <= inner.x + 1.0
        && outer.y <= inner.y + 1.0
        && outer.right() >= inner.right() - 1.0
        && outer.bottom() >= inner.bottom() - 1.0
}

pub(super) fn updated_resize_rect(
    drag: &mut CanvasDrag,
    pointer: CanvasPoint,
    canvas_width: f32,
    canvas_height: f32,
) {
    if let CanvasDrag::Resize {
        corner,
        start_pointer,
        original_rect,
        preview_rect,
        moved,
        ..
    } = drag
    {
        let dx = pointer.x - start_pointer.x;
        let dy = pointer.y - start_pointer.y;
        if (dx * dx + dy * dy).sqrt() >= CANVAS_RESIZE_THRESHOLD {
            *moved = true;
        }
        let minimum_width = CANVAS_MIN_CARD_WIDTH.min((canvas_width - 8.0).max(80.0));
        let maximum_width = (canvas_width - 8.0).max(minimum_width);
        let minimum_height = CANVAS_MIN_CARD_HEIGHT.min((canvas_height - 8.0).max(48.0));
        let maximum_height = (canvas_height - 8.0).max(minimum_height);
        let mut left = original_rect.x;
        let mut right = original_rect.right();
        let mut top = original_rect.y;
        let mut bottom = original_rect.bottom();
        if corner.is_left() {
            let minimum_x = (right - maximum_width).max(4.0);
            let maximum_x = (right - minimum_width).max(minimum_x);
            left = (original_rect.x + dx).clamp(minimum_x, maximum_x);
        } else {
            let minimum_right = left + minimum_width;
            let maximum_right = (left + maximum_width).min(canvas_width - 4.0);
            right =
                (original_rect.right() + dx).clamp(minimum_right, maximum_right.max(minimum_right));
        }
        if corner.is_top() {
            let minimum_y = (bottom - maximum_height).max(4.0);
            let maximum_y = (bottom - minimum_height).max(minimum_y);
            top = (original_rect.y + dy).clamp(minimum_y, maximum_y);
        } else {
            let minimum_bottom = top + minimum_height;
            let maximum_bottom = top + maximum_height;
            bottom = (original_rect.bottom() + dy).clamp(minimum_bottom, maximum_bottom);
        }
        preview_rect.x = left;
        preview_rect.y = top;
        preview_rect.width = right - left;
        preview_rect.height = bottom - top;
        clamp_card_rect(preview_rect, canvas_width, canvas_height);
    }
}

pub(super) fn wire_curve_control_points(
    from: CanvasPoint,
    to: CanvasPoint,
    narrow: bool,
) -> (CanvasPoint, CanvasPoint) {
    if narrow {
        let bend = (to.y - from.y) * 0.42;
        (
            CanvasPoint::new(from.x, from.y + bend),
            CanvasPoint::new(to.x, to.y - bend),
        )
    } else {
        // Signed, proportional handles keep even short or reversed curves monotone.
        let bend = (to.x - from.x) * 0.38;
        (
            CanvasPoint::new(from.x + bend, from.y),
            CanvasPoint::new(to.x - bend, to.y),
        )
    }
}

pub(super) fn cubic_point(
    from: CanvasPoint,
    control_a: CanvasPoint,
    control_b: CanvasPoint,
    to: CanvasPoint,
    t: f32,
) -> CanvasPoint {
    let one_minus = 1.0 - t;
    let a = one_minus * one_minus * one_minus;
    let b = 3.0 * one_minus * one_minus * t;
    let c = 3.0 * one_minus * t * t;
    let d = t * t * t;
    CanvasPoint::new(
        a * from.x + b * control_a.x + c * control_b.x + d * to.x,
        a * from.y + b * control_a.y + c * control_b.y + d * to.y,
    )
}

pub(super) fn wire_bounds(from: CanvasPoint, to: CanvasPoint, narrow: bool) -> CanvasRect {
    let (control_a, control_b) = wire_curve_control_points(from, to, narrow);
    let min_x = from.x.min(to.x).min(control_a.x).min(control_b.x) - CANVAS_WIRE_HIT_WIDTH;
    let max_x = from.x.max(to.x).max(control_a.x).max(control_b.x) + CANVAS_WIRE_HIT_WIDTH;
    let min_y = from.y.min(to.y).min(control_a.y).min(control_b.y) - CANVAS_WIRE_HIT_WIDTH;
    let max_y = from.y.max(to.y).max(control_a.y).max(control_b.y) + CANVAS_WIRE_HIT_WIDTH;
    CanvasRect::new(min_x, min_y, max_x - min_x, max_y - min_y)
}

pub(super) fn cubic_distance(
    point: CanvasPoint,
    from: CanvasPoint,
    to: CanvasPoint,
    narrow: bool,
) -> f32 {
    let (control_a, control_b) = wire_curve_control_points(from, to, narrow);
    let mut minimum = f32::INFINITY;
    let mut previous = from;
    for step in 1..=28 {
        let t = step as f32 / 28.0;
        let current = cubic_point(from, control_a, control_b, to, t);
        minimum = minimum.min(point_segment_distance(point, previous, current));
        previous = current;
    }
    minimum
}

pub(super) fn point_segment_distance(
    point: CanvasPoint,
    start: CanvasPoint,
    end: CanvasPoint,
) -> f32 {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let length_squared = dx * dx + dy * dy;
    if length_squared <= f32::EPSILON {
        return point.distance(start);
    }
    let t =
        (((point.x - start.x) * dx + (point.y - start.y) * dy) / length_squared).clamp(0.0, 1.0);
    let projection = CanvasPoint::new(start.x + dx * t, start.y + dy * t);
    point.distance(projection)
}

pub(super) fn resize_corner_at(rect: CanvasRect, point: CanvasPoint) -> Option<CanvasCorner> {
    CANVAS_CORNERS
        .into_iter()
        .find(|corner| corner.point(rect).distance(point) <= CANVAS_HANDLE_HIT_SIZE / 2.0)
}

fn edit_button_contains(rect: CanvasRect, point: CanvasPoint) -> bool {
    rect.inset(-4.0).contains(point)
}

fn would_create_parent_cycle(scene: &CanvasBaseScene, child_id: &str, parent_id: &str) -> bool {
    let mut cursor = Some(parent_id.to_string());
    let mut visited = HashSet::new();
    while let Some(current) = cursor {
        if current == child_id {
            return true;
        }
        if !visited.insert(current.clone()) {
            return true;
        }
        cursor = scene
            .region(&current)
            .and_then(|region| region.parent_id.clone());
    }
    false
}

pub(super) fn estimate_text_lines(
    text: &str,
    width: f32,
    max_lines: usize,
    minimum_lines: usize,
) -> usize {
    let capacity = ((width.max(40.0)) / 10.2).floor().max(6.0);
    let mut lines = 0usize;
    let mut paragraphs = text.split('\n').peekable();
    if paragraphs.peek().is_none() {
        return minimum_lines;
    }
    for paragraph in paragraphs {
        let mut units = 0.0f32;
        for character in paragraph.chars() {
            units += if character.is_ascii() { 0.56 } else { 1.0 };
        }
        lines += ((units / capacity).ceil() as usize).max(1);
    }
    lines.clamp(minimum_lines.max(1), max_lines.max(minimum_lines).max(1))
}

pub(super) fn region_kind_label(kind: heron_domain::links::RegionKind) -> String {
    use heron_domain::links::RegionKind;
    match kind {
        RegionKind::Assumption => "假设",
        RegionKind::Definition => "定义",
        RegionKind::Derivation => "推导",
        RegionKind::Objective => "目标",
        RegionKind::Algorithm => "算法",
        RegionKind::Experiment => "历史标注",
        RegionKind::Caveat => "限制",
        RegionKind::Other => "其他",
    }
    .to_string()
}

fn role_label(role: heron_domain::links::Role) -> String {
    use heron_domain::links::Role;
    match role {
        Role::Implements => "实现",
        Role::Assumes => "假设",
        Role::Validates => "验证",
        Role::Caveat => "限制",
        Role::Reference => "参考",
    }
    .to_string()
}

#[cfg(test)]
pub(super) fn byte_offset_from_utf16(text: &str, utf16: usize) -> usize {
    let mut units = 0usize;
    for (index, character) in text.char_indices() {
        if units >= utf16 {
            return index;
        }
        let next = units + character.len_utf16();
        if utf16 < next {
            return index;
        }
        units = next;
    }
    text.len()
}

pub(super) fn nearest_glyph_position(
    positions: &[CanvasNoteGlyphPosition],
    point: CanvasPoint,
) -> usize {
    let Some(line_y) = positions
        .iter()
        .min_by(|left, right| {
            let left_delta = (left.y + left.line_height * 0.5 - point.y).abs();
            let right_delta = (right.y + right.line_height * 0.5 - point.y).abs();
            left_delta.total_cmp(&right_delta)
        })
        .map(|position| position.y)
    else {
        return 0;
    };
    positions
        .iter()
        .filter(|position| (position.y - line_y).abs() < 0.5)
        .min_by(|left, right| {
            (left.x - point.x)
                .abs()
                .total_cmp(&(right.x - point.x).abs())
        })
        .map_or(0, |position| position.byte)
}

#[cfg(test)]
mod tests {
    use super::*;
    use heron_domain::links::{
        CodeAnchor, LinksFile, PageArea, QuoteAnchor, RegionKind, Review, Role, Source,
        TheoryAnchor, TheoryRange,
    };

    fn quote(text: &str) -> QuoteAnchor {
        QuoteAnchor {
            text: text.to_string(),
            prefix: String::new(),
            suffix: String::new(),
            ordinal: 1,
            hash: format!("sha256:{}", "a".repeat(64)),
        }
    }

    fn region(id: &str, summary: &str, top: u32) -> Region {
        Region {
            id: id.to_string(),
            parent_id: None,
            theory: TheoryRange {
                path: "theory/ddpm.md".to_string(),
                heading: Vec::new(),
                start: quote("alpha"),
                end: quote("beta"),
                area: Some(PageArea {
                    page: 1,
                    left: 100_000,
                    top,
                    right: 500_000,
                    bottom: top + 100_000,
                    digest: "b".repeat(64),
                }),
            },
            kind: RegionKind::Objective,
            label: id.to_string(),
            summary: summary.to_string(),
            source: Source::User,
            review: Review::Confirmed,
            muted: false,
            color: Some(0),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    fn link(id: &str, region_id: &str, note: &str) -> Link {
        Link {
            id: id.to_string(),
            region_id: Some(region_id.to_string()),
            role: Role::Implements,
            theory: TheoryAnchor {
                path: "theory/ddpm.md".to_string(),
                heading: Vec::new(),
                quote: quote("alpha"),
            },
            code: CodeAnchor {
                path: "src/train.py".to_string(),
                symbol: None,
                language: Some("python".to_string()),
                start: 10,
                end: 10,
                start_column: Some(5),
                end_column: Some(15),
                snippet: "return model(x, t)".to_string(),
                hash: format!("sha256:{}", "c".repeat(64)),
            },
            note: note.to_string(),
            source: Source::User,
            review: Review::Confirmed,
            muted: false,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    fn sample_scene(width: u32, height: u32) -> CanvasBaseScene {
        let regions = vec![
            region("region_b", "second summary", 300_000),
            region("region_a", "first summary", 100_000),
        ];
        let links = vec![link("link_a", "region_a", "实现备注")];
        let mut standalone = link("standalone", "none", "").code;
        standalone.start = 24;
        standalone.end = 28;
        standalone.snippet = "optimizer.zero_grad()".to_string();
        standalone.hash = format!("sha256:{}", "e".repeat(64));
        let code_blocks = vec![CodeBlock {
            id: "code_1".to_string(),
            color: 1,
            code: standalone,
        }];
        CanvasBaseScene::build(
            "theory/ddpm.md",
            &regions,
            &links,
            &code_blocks,
            &[],
            None,
            Some(&"b".repeat(64)),
            CanvasViewport { width, height },
        )
    }

    #[test]
    fn scene_orders_regions_and_builds_wires_and_notes() {
        let scene = sample_scene(804, 700);
        assert_eq!(scene.regions.len(), 2);
        assert_eq!(scene.regions[0].id, "region_a");
        assert_eq!(scene.code_cards.len(), 2);
        assert_eq!(scene.notes.len(), 1);
        assert_eq!(scene.wires.len(), 1);
        assert!(scene.regions[1].rect.y > scene.regions[0].rect.y);
        assert!(!scene.regions[0].rect.intersects(scene.regions[1].rect));
    }

    #[test]
    fn hit_testing_prioritizes_edit_handles_ports_and_wire() {
        let scene = sample_scene(804, 700);
        let region = &scene.regions[0];
        assert!(matches!(
            scene.hit_test(region.edit_button.center(), 0.0),
            CanvasHit::EditButton { .. }
        ));
        assert!(matches!(
            scene.hit_test(CanvasCorner::BottomRight.point(region.rect), 0.0),
            CanvasHit::ResizeHandle { .. }
        ));
        assert!(matches!(
            scene.hit_test(region.output_port, 0.0),
            CanvasHit::Port { .. }
        ));
        let wire = &scene.wires[0];
        let (control_a, control_b) = wire_curve_control_points(wire.from, wire.to, false);
        let midpoint = cubic_point(wire.from, control_a, control_b, wire.to, 0.5);
        assert!(matches!(
            scene.hit_test(midpoint, 0.0),
            CanvasHit::Wire { .. }
        ));
    }

    #[test]
    fn manual_positions_survive_layout_with_relative_y() {
        let saved = CanvasSavedPosition {
            document_path: "theory/ddpm.md".to_string(),
            note_key: "region_a".to_string(),
            page: 0,
            x: 250_000,
            y: 100_000,
            width: 400_000,
            height: None,
            inline: false,
        };
        let regions = vec![region("region_a", "first", 100_000)];
        let scene = CanvasBaseScene::build(
            "theory/ddpm.md",
            &regions,
            &[],
            &[],
            &[saved],
            None,
            Some(&"b".repeat(64)),
            CanvasViewport {
                width: 800,
                height: 600,
            },
        );
        let rect = scene.regions[0].rect;
        assert_eq!(rect.x, 200.0);
        assert_eq!(rect.width, 320.0);
        assert!(rect.y > scene.regions[0].auto_rect.y);
    }

    #[test]
    fn narrow_layout_stacks_code_cards_below_regions() {
        let scene = sample_scene(324, 480);
        assert!(scene.narrow);
        assert!(scene.code_cards[0].rect.y >= scene.regions.last().unwrap().rect.bottom());
        assert_eq!(
            scene.regions[0].output_port.x,
            scene.regions[0].rect.center().x
        );
    }

    #[test]
    fn manual_region_move_does_not_shift_later_auto_layout() {
        let saved = CanvasSavedPosition {
            document_path: "theory/ddpm.md".to_string(),
            note_key: "region_a".to_string(),
            page: 0,
            x: 250_000,
            y: 100_000,
            width: 400_000,
            height: None,
            inline: false,
        };
        let regions = vec![
            region("region_b", "second", 300_000),
            region("region_a", "first", 100_000),
        ];
        let scene = CanvasBaseScene::build(
            "theory/ddpm.md",
            &regions,
            &[],
            &[],
            &[saved],
            None,
            None,
            CanvasViewport {
                width: 800,
                height: 600,
            },
        );
        let first = &scene.regions[0];
        let second = &scene.regions[1];
        assert_eq!(first.rect.x, 200.0);
        assert_eq!(first.rect.y, 88.0);
        assert_eq!(first.auto_rect.y, 28.0);
        assert_eq!(second.auto_rect.y, 126.0);
        assert_eq!(second.rect.y, 126.0);
        assert!(scene.content_height >= first.rect.bottom() + 18.0);
    }

    #[test]
    fn normalized_document_paths_restore_positions() {
        let saved = CanvasSavedPosition {
            document_path: "theory/ddpm.md".to_string(),
            note_key: "region_a".to_string(),
            page: 0,
            x: 250_000,
            y: 100_000,
            width: 400_000,
            height: None,
            inline: false,
        };
        let mut region = region("region_a", "first", 100_000);
        region.theory.path = "THEORY\\DDPM.MD".to_string();
        let scene = CanvasBaseScene::build(
            "theory/ddpm.md",
            &[region],
            &[],
            &[],
            &[saved],
            None,
            None,
            CanvasViewport {
                width: 800,
                height: 600,
            },
        );
        assert_eq!(scene.regions.len(), 1);
        assert_eq!(scene.regions[0].rect.x, 200.0);
        assert_eq!(scene.regions[0].rect.width, 320.0);
    }

    #[test]
    fn pdf_positions_round_trip_only_on_their_saved_page() {
        let mut pdf_region = region("region_a", "first", 100_000);
        pdf_region.theory.path = "papers/paper.pdf".to_string();
        pdf_region.theory.area = None;
        let saved = CanvasSavedPosition {
            document_path: "papers/paper.pdf".to_string(),
            note_key: "region_a".to_string(),
            page: 2,
            x: 400_000,
            y: 300_000,
            width: 300_000,
            height: Some(300_000),
            inline: false,
        };
        let viewport = CanvasViewport {
            width: 800,
            height: 600,
        };
        let first_page = CanvasBaseScene::build(
            "papers/paper.pdf",
            std::slice::from_ref(&pdf_region),
            &[],
            &[],
            std::slice::from_ref(&saved),
            Some(0),
            None,
            viewport,
        );
        assert_eq!(first_page.regions[0].rect.x, 28.0);
        assert_eq!(first_page.regions[0].rect.y, 28.0);

        let second_page = CanvasBaseScene::build(
            "papers/paper.pdf",
            &[pdf_region],
            &[],
            &[],
            std::slice::from_ref(&saved),
            Some(1),
            None,
            viewport,
        );
        let rect = second_page.regions[0].rect;
        assert_eq!(rect.x, 320.0);
        assert!((rect.y - 180.0).abs() < 0.01);
        assert!((rect.width - 240.0).abs() < 0.01);
        assert!((rect.height - 180.0).abs() < 0.01);
        let target = CanvasTarget::Region {
            id: "region_a".to_string(),
        };
        let pdf_saved = saved_position_from_rect(
            "papers/paper.pdf",
            &target,
            rect,
            second_page.regions[0].auto_rect,
            viewport,
            2,
            true,
        )
        .unwrap();
        assert_eq!(pdf_saved.page, 2);
        assert_eq!(pdf_saved.x, 400_000);
        assert_eq!(pdf_saved.y, 300_000);
        assert_eq!(pdf_saved.width, 300_000);
        assert_eq!(pdf_saved.height, Some(300_000));
        assert!(pdf_saved.inline);

        let markdown_saved = saved_position_from_rect(
            "theory/ddpm.md",
            &target,
            CanvasRect::new(200.0, 88.0, 320.0, 88.0),
            CanvasRect::new(28.0, 28.0, 476.0, 88.0),
            viewport,
            0,
            false,
        )
        .unwrap();
        assert_eq!(markdown_saved.page, 0);
        assert_eq!(markdown_saved.y, 100_000);
        assert_eq!(markdown_saved.height, Some(146_667));
    }

    #[test]
    fn code_key_distinguishes_hash_and_missing_columns() {
        let base = link("link_a", "region_a", "").code;
        let mut hash_changed = base.clone();
        hash_changed.hash = format!("sha256:{}", "f".repeat(64));
        assert_ne!(code_key(&base), code_key(&hash_changed));

        let mut zero_column = base.clone();
        zero_column.start_column = Some(0);
        let mut missing_column = base.clone();
        missing_column.start_column = None;
        assert_ne!(code_key(&zero_column), code_key(&missing_column));
        assert_ne!(code_key(&base), code_key(&zero_column));

        let regions = vec![region("region_a", "first", 100_000)];
        let links = vec![link("link_a", "region_a", "shared note")];
        let duplicate = CodeBlock {
            id: "code_duplicate".to_string(),
            color: 1,
            code: links[0].code.clone(),
        };
        let scene = CanvasBaseScene::build(
            "theory/ddpm.md",
            &regions,
            &links,
            &[duplicate],
            &[],
            None,
            None,
            CanvasViewport {
                width: 804,
                height: 700,
            },
        );
        assert_eq!(scene.code_cards.len(), 1);
        assert_eq!(scene.wires.len(), 1);
    }

    #[test]
    fn muted_records_are_hidden_and_stale_pdf_notes_are_flagged() {
        let mut active = region("region_a", "first", 100_000);
        active.theory.area.as_mut().unwrap().digest = "d".repeat(64);
        let mut muted = region("region_muted", "hidden", 200_000);
        muted.muted = true;
        let visible_link = link("link_visible", "region_a", "visible note");
        let mut muted_link = link("link_muted", "region_a", "hidden note");
        muted_link.muted = true;
        let scene = CanvasBaseScene::build(
            "theory/ddpm.md",
            &[active, muted],
            &[visible_link, muted_link],
            &[],
            &[],
            Some(0),
            Some(&"b".repeat(64)),
            CanvasViewport {
                width: 804,
                height: 700,
            },
        );
        assert_eq!(scene.regions.len(), 1);
        assert_eq!(scene.regions[0].id, "region_a");
        assert!(scene.regions[0].stale);
        assert_eq!(scene.notes.len(), 1);
        assert_eq!(scene.notes[0].link_id, "link_visible");
        assert!(scene.notes[0].stale);
        assert_eq!(scene.wires.len(), 1);
        assert_eq!(scene.wires[0].link_id, "link_visible");
    }

    #[test]
    fn scrolled_wire_hit_testing_uses_content_coordinates() {
        let scene = sample_scene(804, 700);
        let wire = &scene.wires[0];
        let (control_a, control_b) = wire_curve_control_points(wire.from, wire.to, scene.narrow);
        let midpoint = cubic_point(wire.from, control_a, control_b, wire.to, 0.5);
        let scroll_y = 40.0;
        let hit = scene.hit_test(midpoint.shifted(0.0, -scroll_y), scroll_y);
        assert!(matches!(
            hit,
            CanvasHit::Wire { link_id } if link_id == wire.link_id
        ));
    }

    #[test]
    fn note_only_shows_and_accepts_bottom_right_resize_handle() {
        let scene = sample_scene(804, 700);
        let note = &scene.notes[0];
        assert!(matches!(
            scene.hit_test(CanvasCorner::BottomRight.point(note.rect), 0.0),
            CanvasHit::ResizeHandle {
                target: CanvasTarget::LinkNote { .. },
                corner: CanvasCorner::BottomRight,
            }
        ));
        assert!(!matches!(
            scene.hit_test(CanvasCorner::TopLeft.point(note.rect), 0.0),
            CanvasHit::ResizeHandle { .. }
        ));
        let region = &scene.regions[0];
        assert!(matches!(
            scene.hit_test(CanvasCorner::TopLeft.point(region.rect), 0.0),
            CanvasHit::ResizeHandle {
                target: CanvasTarget::Region { .. },
                corner: CanvasCorner::TopLeft,
            }
        ));
    }

    #[test]
    fn nearest_glyph_position_prefers_the_clicked_visual_line() {
        let positions = vec![
            CanvasNoteGlyphPosition {
                byte: 0,
                x: 10.0,
                y: 10.0,
                line_height: 18.0,
            },
            CanvasNoteGlyphPosition {
                byte: 1,
                x: 30.0,
                y: 10.0,
                line_height: 18.0,
            },
            CanvasNoteGlyphPosition {
                byte: 2,
                x: 10.0,
                y: 28.0,
                line_height: 18.0,
            },
            CanvasNoteGlyphPosition {
                byte: 3,
                x: 25.0,
                y: 28.0,
                line_height: 18.0,
            },
        ];
        assert_eq!(
            nearest_glyph_position(&positions, CanvasPoint::new(400.0, 38.0)),
            3
        );
        assert_eq!(
            nearest_glyph_position(&positions, CanvasPoint::new(0.0, 12.0)),
            0
        );
        assert_eq!(
            nearest_glyph_position(&positions, CanvasPoint::new(22.0, 36.0)),
            3
        );
    }

    #[test]
    fn resize_clamps_width_and_height_without_flipping() {
        let target = CanvasTarget::Region {
            id: "region_a".to_string(),
        };
        let mut drag = CanvasDrag::Resize {
            target,
            corner: CanvasCorner::TopLeft,
            start_pointer: CanvasPoint::new(40.0, 40.0),
            original_rect: CanvasRect::new(40.0, 40.0, 300.0, 100.0),
            preview_rect: CanvasRect::new(40.0, 40.0, 300.0, 100.0),
            moved: false,
        };
        updated_resize_rect(&mut drag, CanvasPoint::new(900.0, 40.0), 804.0, 700.0);
        let CanvasDrag::Resize {
            preview_rect,
            moved,
            ..
        } = drag
        else {
            unreachable!()
        };
        assert!(moved);
        assert!(preview_rect.width >= CANVAS_MIN_CARD_WIDTH);
        assert!(preview_rect.height >= CANVAS_MIN_CARD_HEIGHT);
        assert!(preview_rect.x >= 4.0);
        assert!(preview_rect.y >= 4.0);
        assert!((preview_rect.right() - 340.0).abs() < 0.01);
        assert!((preview_rect.bottom() - 140.0).abs() < 0.01);
    }

    #[test]
    fn resize_updates_both_dimensions_around_opposite_anchor() {
        let target = CanvasTarget::LinkNote {
            link_id: "link_a".to_string(),
        };
        let mut drag = CanvasDrag::Resize {
            target,
            corner: CanvasCorner::BottomRight,
            start_pointer: CanvasPoint::new(300.0, 160.0),
            original_rect: CanvasRect::new(100.0, 80.0, 200.0, 80.0),
            preview_rect: CanvasRect::new(100.0, 80.0, 200.0, 80.0),
            moved: false,
        };
        updated_resize_rect(&mut drag, CanvasPoint::new(360.0, 190.0), 804.0, 700.0);
        let CanvasDrag::Resize {
            preview_rect,
            moved,
            ..
        } = drag
        else {
            unreachable!()
        };
        assert!(moved);
        assert_eq!(preview_rect.x, 100.0);
        assert_eq!(preview_rect.y, 80.0);
        assert!((preview_rect.width - 260.0).abs() < 0.01);
        assert!((preview_rect.height - 110.0).abs() < 0.01);
    }

    #[test]
    fn stale_pdf_digest_is_flagged() {
        let scene = sample_scene(804, 700);
        assert!(scene.regions.iter().all(|region| !region.stale));
        let stale = CanvasBaseScene::build(
            "theory/ddpm.md",
            &[region("region_a", "", 100_000)],
            &[],
            &[],
            &[],
            Some(0),
            Some(&"d".repeat(64)),
            CanvasViewport {
                width: 804,
                height: 700,
            },
        );
        assert!(stale.regions[0].stale);
    }

    #[test]
    fn utf16_mapping_clamps_inside_emoji() {
        let text = "a😀b";
        assert_eq!(byte_offset_from_utf16(text, 0), 0);
        assert_eq!(byte_offset_from_utf16(text, 1), 1);
        assert_eq!(byte_offset_from_utf16(text, 2), 1);
        assert_eq!(byte_offset_from_utf16(text, 3), 5);
        assert_eq!(byte_offset_from_utf16(text, 99), text.len());
    }

    #[test]
    fn empty_links_file_has_positive_content_height() {
        let file = LinksFile::default();
        assert!(file.regions.is_empty());
        let scene = CanvasBaseScene::build(
            "theory/ddpm.md",
            &file.regions,
            &file.links,
            &file.code_blocks,
            &[],
            None,
            None,
            CanvasViewport {
                width: 324,
                height: 480,
            },
        );
        assert!(scene.content_height >= 480.0);
    }
}
