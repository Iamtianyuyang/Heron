use super::dto::*;
use super::emit::*;
use super::geometry::*;
use super::*;

impl State {
    /// Whether a wire was explicitly picked into a manual bundle, so its own
    /// indirect route is drawn instead of being skipped.
    pub(in crate::app::reading_pair::anchors::blocks) fn manually_tied(&self, id: &str) -> bool {
        self.manual
            .iter()
            .any(|tie| tie.ids.iter().any(|k| k == id))
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn plan(&self, spans: &[Span]) -> Plan {
        let mut plan = Plan::default();
        if self.style == Style::Plain {
            return plan;
        }
        let by_id: HashMap<String, &Span> = spans.iter().map(|s| (s.id.clone(), s)).collect();
        let mut used: Vec<String> = Vec::new();
        let mut auto_y: Option<Pixels> = None;

        for tie in &self.manual {
            let (ids, items) = tie_items(tie, &by_id, &used);
            if ids.len() < 2 {
                continue;
            }
            used.extend(ids.iter().cloned());
            let explicit = tie.pinned.then_some(tie.center);
            emit(
                Kind::Manual,
                self.style,
                ids,
                &items,
                explicit,
                &mut plan,
                &mut auto_y,
            );
        }
        let mut rest: Vec<&Span> = spans
            .iter()
            .filter(|s| !used.contains(&s.id) && !self.excluded.contains(&s.id))
            .collect();
        rest.sort_by(|a, b| compare(a, b));

        for cluster in clusters(&rest, self.style == Style::Auto) {
            let ids: Vec<String> = cluster.iter().map(|s| s.id.clone()).collect();
            emit(
                Kind::Auto,
                self.style,
                ids,
                &cluster,
                None,
                &mut plan,
                &mut auto_y,
            );
        }

        for tie in &self.pins {
            let (ids, items) = tie_items(tie, &by_id, &used);
            if ids.len() < 2 {
                continue;
            }
            let (low, high) = shared_x(&items);
            if high - low < px(MIN_SHARED_X) {
                continue;
            }
            if let Some(group) = plan
                .groups
                .iter_mut()
                .find(|group| same_set(&group.ids, &ids))
            {
                group.center = point(clamp_x(tie.center.x, low, high), tie.center.y);
                group.pinned = true;
                continue;
            }
            for group in plan.groups.iter_mut() {
                group.ids.retain(|id| !ids.contains(id));
            }
            plan.groups.retain(|group| group.ids.len() >= 2);
            for id in &ids {
                plan.lanes.remove(id);
            }
            emit(
                Kind::Manual,
                self.style,
                ids,
                &items,
                Some(tie.center),
                &mut plan,
                &mut auto_y,
            );
        }
        plan
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn bind(
        &mut self,
        ids: Vec<String>,
        center: Point<Pixels>,
    ) {
        let ids = unique(ids);
        if ids.len() < 2 {
            return;
        }
        self.remember();
        if self.style == Style::Plain {
            self.style = Style::Auto;
        }
        self.excluded.retain(|id| !ids.contains(id));
        for tie in self.manual.iter_mut() {
            tie.ids.retain(|id| !ids.contains(id));
        }
        self.manual.retain(|tie| tie.ids.len() >= 2);
        for tie in self.pins.iter_mut() {
            tie.ids.retain(|id| !ids.contains(id));
        }
        self.pins.retain(|tie| tie.ids.len() >= 2);
        self.selected = ids.clone();
        self.manual.push(Tie {
            ids,
            center,
            pinned: true,
        });
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn pin(
        &mut self,
        ids: Vec<String>,
        center: Point<Pixels>,
    ) {
        let ids = unique(ids);
        if ids.len() < 2 {
            return;
        }
        if self.manual.iter().any(|tie| overlaps(&tie.ids, &ids)) {
            self.remember();
            if let Some(tie) = self.manual.iter_mut().find(|tie| overlaps(&tie.ids, &ids)) {
                tie.center = center;
                tie.pinned = true;
            }
            return;
        }
        self.remember();
        self.excluded.retain(|id| !ids.contains(id));
        self.pins.retain(|tie| !overlaps(&tie.ids, &ids));
        self.pins.push(Tie {
            ids,
            center,
            pinned: true,
        });
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn restore(&mut self, ids: &[String]) {
        if ids.is_empty() {
            return;
        }
        let affected = self.pins.iter().any(|tie| overlaps(&tie.ids, ids))
            || self
                .manual
                .iter()
                .any(|tie| tie.pinned && overlaps(&tie.ids, ids));
        if !affected {
            return;
        }
        self.remember();
        for tie in self.manual.iter_mut() {
            if tie.pinned && overlaps(&tie.ids, ids) {
                tie.pinned = false;
            }
        }
        self.pins.retain(|tie| !overlaps(&tie.ids, ids));
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn release(&mut self, ids: &[String]) {
        if ids.is_empty() {
            return;
        }
        let adding = ids.iter().any(|id| !self.excluded.contains(id));
        let tied = self.manual.iter().any(|tie| overlaps(&tie.ids, ids))
            || self.pins.iter().any(|tie| overlaps(&tie.ids, ids));
        if !adding && !tied {
            return;
        }
        self.remember();
        self.selected.clear();
        for id in ids {
            if !self.excluded.contains(id) {
                self.excluded.push(id.clone());
            }
        }
        for tie in self.manual.iter_mut() {
            tie.ids.retain(|id| !ids.contains(id));
        }
        self.manual.retain(|tie| tie.ids.len() >= 2);
        for tie in self.pins.iter_mut() {
            tie.ids.retain(|id| !ids.contains(id));
        }
        self.pins.retain(|tie| tie.ids.len() >= 2);
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn reset(&mut self) {
        let clean = self.style == Style::Auto
            && self.pins.is_empty()
            && self.excluded.is_empty()
            && self.manual.iter().all(|tie| !tie.pinned);
        if clean {
            return;
        }
        self.remember();
        self.style = Style::Auto;
        self.pins.clear();
        self.excluded.clear();
        for tie in self.manual.iter_mut() {
            tie.pinned = false;
        }
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn set_style(&mut self, style: Style) {
        self.tying = false;
        self.selected.clear();
        if self.style != style {
            self.remember();
            self.style = style;
        }
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn has_overrides(&self) -> bool {
        self.style != Style::Auto
            || self.manual.iter().any(|tie| tie.pinned)
            || !self.pins.is_empty()
            || !self.excluded.is_empty()
    }

    /// Persistent layout: the current state plus both history stacks. A
    /// default state with no retained choices and no history yields `None`;
    /// history alone still encodes, so undoing back to a default or resetting
    /// the layout keeps its undo and redo steps across a reload.
    pub(in crate::app::reading_pair::anchors::blocks) fn encode_layout(&self) -> Option<String> {
        let retained = self.style != Style::Auto
            || !self.manual.is_empty()
            || !self.pins.is_empty()
            || !self.excluded.is_empty()
            || !self.undo.is_empty()
            || !self.redo.is_empty();
        if !retained {
            return None;
        }
        let dto = LayoutDto {
            v: LAYOUT_VERSION,
            current: snapshot_dto(&self.snapshot()),
            undo: self.undo.iter().map(snapshot_dto).collect(),
            redo: self.redo.iter().map(snapshot_dto).collect(),
        };
        serde_json::to_string(&dto).ok()
    }

    /// Replace the persistent layout from `raw`. A malformed current layout, an
    /// unknown version, or a violation of the state invariants is ignored
    /// without touching the current state. History entries are validated on
    /// their own; an invalid entry is discarded and the valid ones load in
    /// their stored order, each stack bounded to `HISTORY`.
    pub(in crate::app::reading_pair::anchors::blocks) fn load_layout(&mut self, raw: &str) {
        let Ok(dto) = serde_json::from_str::<LayoutDto>(raw) else {
            return;
        };
        if dto.v != LAYOUT_VERSION {
            return;
        }
        let Some(current) = snapshot_from_dto(&dto.current) else {
            return;
        };
        let undo = bound_history(dto.undo.iter().filter_map(snapshot_from_dto).collect());
        let redo = bound_history(dto.redo.iter().filter_map(snapshot_from_dto).collect());
        self.undo = undo;
        self.redo = redo;
        self.apply(current);
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn undo(&mut self) {
        if let Some(previous) = self.undo.pop() {
            self.push_redo(self.snapshot());
            self.apply(previous);
        }
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(self.snapshot());
            truncate(&mut self.undo);
            self.apply(next);
        }
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn remember(&mut self) {
        self.undo.push(self.snapshot());
        truncate(&mut self.undo);
        self.redo.clear();
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn push_redo(&mut self, snapshot: Snapshot) {
        self.redo.push(snapshot);
        truncate(&mut self.redo);
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn snapshot(&self) -> Snapshot {
        Snapshot {
            style: self.style,
            manual: self.manual.clone(),
            pins: self.pins.clone(),
            excluded: self.excluded.clone(),
        }
    }

    pub(in crate::app::reading_pair::anchors::blocks) fn apply(&mut self, snapshot: Snapshot) {
        self.selected.clear();
        self.tying = false;
        self.style = snapshot.style;
        self.manual = snapshot.manual;
        self.pins = snapshot.pins;
        self.excluded = snapshot.excluded;
    }
}
