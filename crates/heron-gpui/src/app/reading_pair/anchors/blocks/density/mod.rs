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

/// Auto/Focus 的渐进可见度：不改变几何与命中，只改变墨色深浅。
pub(super) const SELECTED_OPACITY: f32 = 0.90;
pub(super) const HOVERED_OPACITY: f32 = 0.76;
pub(super) const RELATED_OPACITY: f32 = 0.55;
pub(super) const FAINT_OPACITY: f32 = 0.16;
/// 静息线仍需可辨认：低密度视图不再把线压到接近纸色。
pub(super) const SPARSE_OPACITY: f32 = 0.72;
pub(super) const FAINT_WIDTH: f32 = 1.;
pub(super) const CROWDED_WIRES: usize = 4;
pub(super) const OMITTED_WIRES: usize = 9;

pub(super) fn wire_opacity(stroke: Stroke, selected: bool, hovered: bool, related: bool) -> f32 {
    if hovered {
        HOVERED_OPACITY
    } else if selected {
        SELECTED_OPACITY
    } else if related {
        RELATED_OPACITY
    } else {
        match stroke {
            Stroke::Full => SPARSE_OPACITY,
            Stroke::Faint => FAINT_OPACITY,
            Stroke::Omitted => 0.,
        }
    }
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
        self.progressive = matches!(mode, StrokeMode::Auto | StrokeMode::Focus);
        let crowded = selected.is_some() || self.wires.len() >= CROWDED_WIRES;
        let omit_unrelated = match mode {
            StrokeMode::Auto => self.wires.len() >= OMITTED_WIRES,
            StrokeMode::Focus => selected.is_some(),
            _ => false,
        };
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
            } else if mode == StrokeMode::All || related {
                Stroke::Full
            } else if omit_unrelated {
                Stroke::Omitted
            } else if crowded {
                Stroke::Faint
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
