use super::layout::*;
use super::state::*;
use super::*;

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
pub(in crate::app) struct CanvasSavedPosition {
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
pub(in crate::app) struct CanvasMovedRegion {
    pub id: String,
    pub original_rect: CanvasRect,
    pub preview_rect: CanvasRect,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) enum CanvasWireEnd {
    Region(String),
    Code(String),
}

#[derive(Clone, Debug)]
pub(in crate::app) enum CanvasDrag {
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
