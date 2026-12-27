use super::*;
use drawing::Emphasis;
use heron_app::StrokeMode;
use overlay::Wire;

mod control;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Stroke {
    #[default]
    Full,
    Faint,
    Omitted,
}

fn family(id: &str, selected: Option<&str>, parents: &HashMap<String, String>) -> bool {
    let Some(current) = selected else {
        return false;
    };
    let mut ancestor = Some(current);
    while let Some(node) = ancestor {
        if node == id {
            return true;
        }
        ancestor = parents.get(node).map(String::as_str);
    }
    let mut descendant = Some(id);
    while let Some(node) = descendant {
        if node == current {
            return true;
        }
        descendant = parents.get(node).map(String::as_str);
    }
    false
}

impl Blocks {
    pub(in crate::app::reading_pair::anchors) fn paper_emphasis(
        &self,
        id: &str,
        selected: Option<&str>,
        crowded: bool,
    ) -> Emphasis {
        if selected == Some(id) {
            Emphasis::Paper
        } else if family(id, selected, &self.parents) {
            Emphasis::Related
        } else if crowded {
            Emphasis::Quiet
        } else {
            Emphasis::Rest
        }
    }
}

impl HeronApp {
    pub(in crate::app::reading_pair::anchors) fn crowded_page(&self, layout: PageLayout) -> bool {
        self.page_frames()
            .filter(|(area, id, _)| {
                !self.has_reading_label(id) && layout.area(area).intersects(&layout.visible)
            })
            .nth(3)
            .is_some()
    }
}

impl Overlay {
    pub(super) fn plan_strokes(
        &mut self,
        mode: StrokeMode,
        selected: Option<&str>,
        parents: &HashMap<String, String>,
    ) {
        self.related.clear();
        self.related.resize(self.ports.len(), false);
        for wire in &mut self.wires {
            let paper = &self.ports[wire.paper];
            let id = &paper.endpoint.id;
            let related = wire.active
                || paper.active
                || self.ports[wire.code].active
                || family(id, selected, parents);
            if related {
                self.related[wire.paper] = true;
                self.related[wire.code] = true;
            }
            wire.stroke = if mode == StrokeMode::Hidden {
                Stroke::Omitted
            } else {
                Stroke::Full
            };
        }
    }

    pub(super) fn hovered_port(&self, window: &Window) -> Option<usize> {
        if !self.preview_strokes {
            return None;
        }
        self.nearest_hovered_port(window)
    }

    pub(super) fn nearest_hovered_port(&self, window: &Window) -> Option<usize> {
        let position = window.mouse_position();
        self.handles
            .iter()
            .filter(|(_, hitbox)| hitbox.contains(&position) && hitbox.is_hovered(window))
            .min_by_key(|(index, _)| {
                let delta = self.ports[*index].center - position;
                delta.x.abs() + delta.y.abs()
            })
            .map(|(index, _)| *index)
    }
}

impl Wire {
    pub(super) fn displayed(&self, hovered: Option<usize>) -> Stroke {
        if hovered == Some(self.paper) || hovered == Some(self.code) {
            Stroke::Full
        } else {
            self.stroke
        }
    }
}
