use super::*;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

const HISTORY: usize = 32;
const LAYOUT_VERSION: u8 = 1;
const LANE_STEP: f32 = 6.0;
const EDGE_INSET: f32 = 18.0;
const MIN_SHARED_X: f32 = 40.0;
const MAX_Y_GAP: f32 = 100.0;
const AUTO_GAP_Y: f32 = 28.0;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub(super) enum Style {
    #[default]
    Auto,
    Plain,
    Parallel,
    Merged,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Manual,
    Auto,
    Chunk,
}

#[derive(Clone)]
pub(super) struct Span {
    pub id: String,
    pub a: Point<Pixels>,
    pub b: Point<Pixels>,
}

#[derive(Clone)]
pub(super) struct Group {
    pub ids: Vec<String>,
    pub center: Point<Pixels>,
    pub pinned: bool,
    pub merged: bool,
}

#[derive(Clone, Default)]
pub(super) struct Plan {
    pub groups: Vec<Group>,
    pub lanes: HashMap<String, Pixels>,
}

#[derive(Clone)]
struct Tie {
    ids: Vec<String>,
    center: Point<Pixels>,
    pinned: bool,
}

#[derive(Clone)]
struct Snapshot {
    style: Style,
    manual: Vec<Tie>,
    pins: Vec<Tie>,
    excluded: Vec<String>,
}

/// Compact persisted bundle layout. The current layout keeps the v1 field
/// names through [`SnapshotDto`], which also describes each undo and redo
/// entry. Selection, tying and in-flight gestures are deliberately absent;
/// only retained choices and their history travel between sessions.
#[derive(Serialize, Deserialize)]
struct LayoutDto {
    v: u8,
    #[serde(flatten)]
    current: SnapshotDto,
    #[serde(default)]
    undo: Vec<SnapshotDto>,
    #[serde(default)]
    redo: Vec<SnapshotDto>,
}

/// One flat layout state: a current snapshot or a single history entry. It is
/// never recursive, so a history entry cannot carry its own stacks.
#[derive(Serialize, Deserialize)]
struct SnapshotDto {
    style: u8,
    manual: Vec<TieDto>,
    pins: Vec<TieDto>,
    excluded: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct TieDto {
    ids: Vec<String>,
    x: f32,
    y: f32,
    pinned: bool,
}

#[derive(Default)]
pub(super) struct State {
    pub style: Style,
    pub tying: bool,
    pub selected: Vec<String>,
    manual: Vec<Tie>,
    pins: Vec<Tie>,
    excluded: Vec<String>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

impl State {
    /// Whether a wire was explicitly picked into a manual bundle, so its own
    /// indirect route is drawn instead of being skipped.
    pub(super) fn manually_tied(&self, id: &str) -> bool {
        self.manual
            .iter()
            .any(|tie| tie.ids.iter().any(|k| k == id))
    }

    pub(super) fn plan(&self, spans: &[Span]) -> Plan {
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

    pub(super) fn bind(&mut self, ids: Vec<String>, center: Point<Pixels>) {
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

    pub(super) fn pin(&mut self, ids: Vec<String>, center: Point<Pixels>) {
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

    pub(super) fn restore(&mut self, ids: &[String]) {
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

    pub(super) fn release(&mut self, ids: &[String]) {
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

    pub(super) fn reset(&mut self) {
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

    pub(super) fn set_style(&mut self, style: Style) {
        self.tying = false;
        self.selected.clear();
        if self.style != style {
            self.remember();
            self.style = style;
        }
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub(super) fn has_overrides(&self) -> bool {
        self.style != Style::Auto
            || self.manual.iter().any(|tie| tie.pinned)
            || !self.pins.is_empty()
            || !self.excluded.is_empty()
    }

    /// Persistent layout: the current state plus both history stacks. A
    /// default state with no retained choices and no history yields `None`;
    /// history alone still encodes, so undoing back to a default or resetting
    /// the layout keeps its undo and redo steps across a reload.
    pub(super) fn encode_layout(&self) -> Option<String> {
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
    pub(super) fn load_layout(&mut self, raw: &str) {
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

    pub(super) fn undo(&mut self) {
        if let Some(previous) = self.undo.pop() {
            self.push_redo(self.snapshot());
            self.apply(previous);
        }
    }

    pub(super) fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(self.snapshot());
            truncate(&mut self.undo);
            self.apply(next);
        }
    }

    fn remember(&mut self) {
        self.undo.push(self.snapshot());
        truncate(&mut self.undo);
        self.redo.clear();
    }

    fn push_redo(&mut self, snapshot: Snapshot) {
        self.redo.push(snapshot);
        truncate(&mut self.redo);
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            style: self.style,
            manual: self.manual.clone(),
            pins: self.pins.clone(),
            excluded: self.excluded.clone(),
        }
    }

    fn apply(&mut self, snapshot: Snapshot) {
        self.selected.clear();
        self.tying = false;
        self.style = snapshot.style;
        self.manual = snapshot.manual;
        self.pins = snapshot.pins;
        self.excluded = snapshot.excluded;
    }
}

fn style_byte(style: Style) -> u8 {
    match style {
        Style::Auto => 0,
        Style::Plain => 1,
        Style::Parallel => 2,
        Style::Merged => 3,
    }
}

fn style_from_byte(value: u8) -> Option<Style> {
    match value {
        0 => Some(Style::Auto),
        1 => Some(Style::Plain),
        2 => Some(Style::Parallel),
        3 => Some(Style::Merged),
        _ => None,
    }
}

fn tie_dto(tie: &Tie) -> TieDto {
    TieDto {
        ids: tie.ids.clone(),
        x: f32::from(tie.center.x),
        y: f32::from(tie.center.y),
        pinned: tie.pinned,
    }
}

fn snapshot_dto(snapshot: &Snapshot) -> SnapshotDto {
    SnapshotDto {
        style: style_byte(snapshot.style),
        manual: snapshot.manual.iter().map(tie_dto).collect(),
        pins: snapshot.pins.iter().map(tie_dto).collect(),
        excluded: snapshot.excluded.clone(),
    }
}

/// Validate one flat snapshot on its own. Every id may appear once within the
/// snapshot; a history entry and the current layout are checked separately.
fn snapshot_from_dto(dto: &SnapshotDto) -> Option<Snapshot> {
    let style = style_from_byte(dto.style)?;
    let mut seen: Vec<&str> = Vec::new();
    let mut manual = Vec::with_capacity(dto.manual.len());
    for tie in &dto.manual {
        manual.push(tie_from_dto(tie, &mut seen)?);
    }
    let mut pins = Vec::with_capacity(dto.pins.len());
    for tie in &dto.pins {
        pins.push(tie_from_dto(tie, &mut seen)?);
    }
    let mut excluded = Vec::with_capacity(dto.excluded.len());
    for id in &dto.excluded {
        if id.is_empty() || seen.contains(&id.as_str()) {
            return None;
        }
        seen.push(id.as_str());
        excluded.push(id.clone());
    }
    Some(Snapshot {
        style,
        manual,
        pins,
        excluded,
    })
}

/// A tie is valid only with at least two unique, non-empty ids and finite
/// coordinates; every id may appear once across the whole layout.
fn tie_from_dto<'a>(dto: &'a TieDto, seen: &mut Vec<&'a str>) -> Option<Tie> {
    if dto.ids.len() < 2 || !dto.x.is_finite() || !dto.y.is_finite() {
        return None;
    }
    for id in &dto.ids {
        if id.is_empty() || seen.contains(&id.as_str()) {
            return None;
        }
        seen.push(id.as_str());
    }
    Some(Tie {
        ids: dto.ids.clone(),
        center: point(px(dto.x), px(dto.y)),
        pinned: dto.pinned,
    })
}

fn unique(ids: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

fn overlaps(ids: &[String], other: &[String]) -> bool {
    ids.iter().any(|id| other.contains(id))
}

fn same_set(ids: &[String], other: &[String]) -> bool {
    ids.len() == other.len() && ids.iter().all(|id| other.contains(id))
}

fn truncate(history: &mut Vec<Snapshot>) {
    if history.len() > HISTORY {
        history.remove(0);
    }
}

/// Trim a loaded stack to its newest `HISTORY` entries, matching the runtime
/// bound that drops the oldest step when a new one is pushed.
fn bound_history(mut history: Vec<Snapshot>) -> Vec<Snapshot> {
    if history.len() > HISTORY {
        history.drain(..history.len() - HISTORY);
    }
    history
}

fn tie_items<'a>(
    tie: &Tie,
    by_id: &HashMap<String, &'a Span>,
    used: &[String],
) -> (Vec<String>, Vec<&'a Span>) {
    let mut ids = Vec::new();
    let mut items = Vec::new();
    for id in &tie.ids {
        if used.contains(id) {
            continue;
        }
        if let Some(&span) = by_id.get(id) {
            ids.push(id.clone());
            items.push(span);
        }
    }
    (ids, items)
}

fn min_px(a: Pixels, b: Pixels) -> Pixels {
    if a < b {
        a
    } else {
        b
    }
}

fn max_px(a: Pixels, b: Pixels) -> Pixels {
    if a > b {
        a
    } else {
        b
    }
}

fn span_low_y(span: &Span) -> Pixels {
    min_px(span.a.y, span.b.y)
}

fn span_high_y(span: &Span) -> Pixels {
    max_px(span.a.y, span.b.y)
}

fn span_low_x(span: &Span) -> Pixels {
    min_px(span.a.x, span.b.x)
}

fn span_high_x(span: &Span) -> Pixels {
    max_px(span.a.x, span.b.x)
}

fn cmp_px(a: Pixels, b: Pixels) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

fn compare(a: &Span, b: &Span) -> Ordering {
    cmp_px(a.a.y, b.a.y)
        .then_with(|| cmp_px(a.b.y, b.b.y))
        .then_with(|| a.id.cmp(&b.id))
}

fn clusters<'a>(spans: &[&'a Span], strict: bool) -> Vec<Vec<&'a Span>> {
    let mut out: Vec<Vec<&'a Span>> = Vec::new();
    let mut cur: Vec<&'a Span> = Vec::new();
    let mut last_high = px(0.0);
    let mut shared_low = px(0.0);
    let mut shared_high = px(0.0);
    for &span in spans {
        let fits = !cur.is_empty() && {
            let gap = span_low_y(span) - last_high;
            let low = max_px(shared_low, span_low_x(span));
            let high = min_px(shared_high, span_high_x(span));
            gap <= px(MAX_Y_GAP) && (!strict || high - low >= px(MIN_SHARED_X))
        };
        if fits {
            cur.push(span);
            last_high = max_px(last_high, span_high_y(span));
            shared_low = max_px(shared_low, span_low_x(span));
            shared_high = min_px(shared_high, span_high_x(span));
        } else {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            cur.push(span);
            last_high = span_high_y(span);
            shared_low = span_low_x(span);
            shared_high = span_high_x(span);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn shared_x(items: &[&Span]) -> (Pixels, Pixels) {
    let first = items[0];
    let mut low = span_low_x(first);
    let mut high = span_high_x(first);
    for span in &items[1..] {
        low = max_px(low, span_low_x(span));
        high = min_px(high, span_high_x(span));
    }
    (low, high)
}

fn clamp_x(x: Pixels, low: Pixels, high: Pixels) -> Pixels {
    if high - low >= px(EDGE_INSET * 2.0) {
        let left = low + px(EDGE_INSET);
        let right = high - px(EDGE_INSET);
        if x < left {
            left
        } else if x > right {
            right
        } else {
            x
        }
    } else {
        (low + high) * 0.5
    }
}

fn center_of(items: &[&Span], low: Pixels, high: Pixels) -> Point<Pixels> {
    let mut sum_x = px(0.0);
    let mut sum_y = px(0.0);
    for span in items {
        sum_x += (span.a.x + span.b.x) * 0.5;
        sum_y += (span.a.y + span.b.y) * 0.5;
    }
    let n = items.len() as f32;
    point(clamp_x(sum_x / n, low, high), sum_y / n)
}

fn emit(
    kind: Kind,
    style: Style,
    ids: Vec<String>,
    items: &[&Span],
    explicit: Option<Point<Pixels>>,
    plan: &mut Plan,
    auto_y: &mut Option<Pixels>,
) {
    let pinned = explicit.is_some();
    let n = ids.len();
    if n < 2 || style == Style::Plain {
        return;
    }
    let auto = kind != Kind::Manual;
    if auto && style == Style::Auto && kind == Kind::Auto {
        if n <= 3 {
            return;
        }
        if n > 15 {
            let count = n.div_ceil(10);
            let size = n.div_ceil(count).min(10);
            for (id_chunk, item_chunk) in ids.chunks(size).zip(items.chunks(size)) {
                emit(
                    Kind::Chunk,
                    style,
                    id_chunk.to_vec(),
                    item_chunk,
                    None,
                    plan,
                    auto_y,
                );
            }
            return;
        }
    }

    let (low, high) = shared_x(items);
    if high - low < px(MIN_SHARED_X) {
        return;
    }
    let mut center = match explicit {
        Some(center) => point(clamp_x(center.x, low, high), center.y),
        None => center_of(items, low, high),
    };

    if auto && n >= 7 {
        if let Some(previous) = *auto_y {
            let minimum = previous + px(AUTO_GAP_Y);
            if center.y < minimum {
                center.y = minimum;
            }
        }
        *auto_y = Some(center.y);
    }

    if auto && style == Style::Auto && (4..=6).contains(&n) {
        let middle = (n as f32 - 1.0) * 0.5;
        let room = max_px(px(0.0), (high - low) * 0.5 - px(EDGE_INSET));
        let spread = px(LANE_STEP) * middle;
        let step = if spread > room {
            room / middle
        } else {
            px(LANE_STEP)
        };
        for (index, id) in ids.iter().enumerate() {
            let lane = center.x + step * (index as f32 - middle);
            plan.lanes.insert(id.clone(), lane);
        }
        return;
    }

    let merged = style != Style::Parallel;
    plan.groups.push(Group {
        ids,
        center,
        pinned,
        merged,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(id: &str, x: f32, y: f32) -> Span {
        Span {
            id: id.to_string(),
            a: point(px(x), px(y)),
            b: point(px(x + 120.0), px(y + 10.0)),
        }
    }

    fn stack(prefix: &str, count: usize) -> Vec<Span> {
        (0..count)
            .map(|index| span(&format!("{prefix}{index}"), 0.0, index as f32 * 10.0))
            .collect()
    }

    #[test]
    fn automatic_one_and_three_do_not_form_a_group() {
        for count in [1usize, 3] {
            let plan = State::default().plan(&stack("a", count));
            assert!(plan.groups.is_empty(), "count={count}");
            assert!(plan.lanes.is_empty(), "count={count}");
        }
    }

    #[test]
    fn automatic_four_and_six_use_lanes_without_a_group() {
        for count in [4usize, 6] {
            let plan = State::default().plan(&stack("a", count));
            assert!(plan.groups.is_empty(), "count={count}");
            assert_eq!(plan.lanes.len(), count);
        }
    }

    #[test]
    fn automatic_seven_and_fifteen_merge_into_one_group() {
        for count in [7usize, 15] {
            let plan = State::default().plan(&stack("a", count));
            assert_eq!(plan.groups.len(), 1, "count={count}");
            assert!(plan.groups[0].merged, "count={count}");
            assert_eq!(plan.groups[0].ids.len(), count);
        }
    }

    #[test]
    fn automatic_sixteen_and_twenty_split_into_balanced_groups() {
        for (count, sizes) in [(16usize, vec![8usize, 8]), (20, vec![10, 10])] {
            let plan = State::default().plan(&stack("a", count));
            assert_eq!(plan.groups.len(), 2, "count={count}");
            let actual: Vec<usize> = plan.groups.iter().map(|group| group.ids.len()).collect();
            assert_eq!(actual, sizes, "count={count}");
            assert!(plan
                .groups
                .iter()
                .all(|group| group.merged && group.ids.len() >= 2));
        }
    }

    #[test]
    fn pinning_one_chunk_keeps_the_other_chunks_apart() {
        let spans = stack("a", 21);
        let mut state = State::default();
        let initial = state.plan(&spans);
        assert_eq!(initial.groups.len(), 3);
        let first = initial.groups[0].ids.clone();
        let second = initial.groups[1].ids.clone();
        let third = initial.groups[2].ids.clone();

        state.pin(first.clone(), point(px(40.0), px(-30.0)));
        let plan = state.plan(&spans);
        assert_eq!(plan.groups.len(), 3);
        assert!(plan.groups[0].pinned);
        assert_eq!(plan.groups[0].ids, first);
        assert_eq!(plan.groups[1].ids, second);
        assert_eq!(plan.groups[2].ids, third);
        assert!(!plan.groups[1].pinned && !plan.groups[2].pinned);

        state.pin(second.clone(), point(px(45.0), px(90.0)));
        state.restore(&first);
        let plan = state.plan(&spans);
        assert_eq!(plan.groups.len(), 3);
        assert_eq!(plan.groups[0].ids, first);
        assert!(!plan.groups[0].pinned);
        assert_eq!(plan.groups[1].ids, second);
        assert!(plan.groups[1].pinned);
        assert_eq!(plan.groups[2].ids, third);
        assert!(!plan.groups[2].pinned);
    }

    #[test]
    fn plain_style_returns_an_empty_plan() {
        let mut state = State {
            style: Style::Plain,
            ..State::default()
        };
        state.bind(
            vec!["a".to_string(), "b".to_string()],
            point(px(50.0), px(50.0)),
        );
        let spans = [span("a", 0.0, 0.0), span("b", 0.0, 10.0)];
        assert_eq!(state.plan(&spans).groups.len(), 1);
        state.set_style(Style::Plain);
        let plan = state.plan(&spans);
        assert!(plan.groups.is_empty());
        assert!(plan.lanes.is_empty());
        state.undo();
        assert_eq!(state.plan(&spans).groups.len(), 1);
        state.redo();
        assert!(state.plan(&spans).groups.is_empty());
    }

    #[test]
    fn unpinned_manual_group_stays_grouped_without_an_override() {
        let mut state = State::default();
        let ids = vec!["a".to_string(), "b".to_string()];
        state.bind(ids.clone(), point(px(50.0), px(50.0)));
        state.restore(&ids);
        let plan = state.plan(&[span("a", 0.0, 0.0), span("b", 0.0, 10.0)]);
        assert_eq!(plan.groups.len(), 1);
        assert_eq!(plan.groups[0].ids, ids);
        assert!(!plan.groups[0].pinned);
        assert!(plan.groups[0].merged);
        assert!(!state.has_overrides());
    }

    #[test]
    fn manual_group_without_shared_width_is_skipped() {
        let mut state = State::default();
        let ids = vec!["a".to_string(), "b".to_string()];
        state.bind(ids.clone(), point(px(50.0), px(50.0)));
        state.restore(&ids);
        let plan = state.plan(&[span("a", 0.0, 0.0), span("b", 400.0, 10.0)]);
        assert!(plan.groups.is_empty());
    }

    #[test]
    fn release_excludes_automatic_ids_even_without_other_overrides() {
        let spans = stack("a", 7);
        let mut state = State::default();
        assert_eq!(state.plan(&spans).groups.len(), 1);
        state.release(&["a0".to_string()]);
        assert!(state.excluded.contains(&"a0".to_string()));
        let plan = state.plan(&spans);
        assert!(plan.groups.is_empty());
        assert_eq!(plan.lanes.len(), 6);
    }

    #[test]
    fn reset_unpins_manual_groups_and_undo_redo_restore_the_pin() {
        let mut state = State::default();
        state.bind(
            vec!["a".to_string(), "b".to_string()],
            point(px(50.0), px(50.0)),
        );
        assert!(state.has_overrides());
        state.reset();
        assert!(state.style == Style::Auto);
        assert!(state.pins.is_empty() && state.excluded.is_empty());
        assert!(state.manual.iter().all(|tie| !tie.pinned));
        assert!(!state.has_overrides());
        state.undo();
        assert!(state.manual.iter().any(|tie| tie.pinned));
        state.redo();
        assert!(state.manual.iter().all(|tie| !tie.pinned));
    }

    #[test]
    fn release_removes_manual_members_and_undo_restores_them() {
        let mut state = State::default();
        let ids = vec!["a".to_string(), "b".to_string()];
        state.bind(ids.clone(), point(px(50.0), px(50.0)));
        state.release(&ids);
        assert!(state.manual.is_empty());
        assert!(state.excluded.contains(&"a".to_string()));
        state.undo();
        assert_eq!(state.manual.len(), 1);
        assert!(state.excluded.is_empty());
    }

    #[test]
    fn restore_removes_only_the_overlapping_pin() {
        let mut state = State::default();
        state.pin(
            vec!["a".to_string(), "b".to_string()],
            point(px(50.0), px(20.0)),
        );
        state.pin(
            vec!["c".to_string(), "d".to_string()],
            point(px(50.0), px(200.0)),
        );
        state.restore(&["a".to_string(), "b".to_string()]);
        let plan = state.plan(&[
            span("a", 0.0, 0.0),
            span("b", 0.0, 10.0),
            span("c", 0.0, 200.0),
            span("d", 0.0, 210.0),
        ]);
        assert_eq!(plan.groups.len(), 1);
        assert_eq!(plan.groups[0].ids, vec!["c".to_string(), "d".to_string()]);
        assert!(plan.groups[0].pinned);
    }

    #[test]
    fn explicit_center_clamps_inside_the_shared_width() {
        let mut state = State::default();
        state.pin(
            vec!["a".to_string(), "b".to_string()],
            point(px(-50.0), px(40.0)),
        );
        let plan = state.plan(&[span("a", 0.0, 0.0), span("b", 0.0, 10.0)]);
        assert!((f32::from(plan.groups[0].center.x) - 18.0).abs() < 0.01);
    }

    #[test]
    fn parallel_style_keeps_groups_unmerged() {
        let mut state = State {
            style: Style::Parallel,
            ..State::default()
        };
        state.bind(
            vec!["a".to_string(), "b".to_string()],
            point(px(50.0), px(50.0)),
        );
        let plan = state.plan(&[span("a", 0.0, 0.0), span("b", 0.0, 10.0)]);
        assert_eq!(plan.groups.len(), 1);
        assert!(!plan.groups[0].merged);
    }

    fn same_tie(a: &Tie, b: &Tie) -> bool {
        a.ids == b.ids
            && a.pinned == b.pinned
            && f32::from(a.center.x) == f32::from(b.center.x)
            && f32::from(a.center.y) == f32::from(b.center.y)
    }

    #[test]
    fn default_layout_has_nothing_to_encode() {
        assert!(State::default().encode_layout().is_none());
        let mut state = State::default();
        state.bind(
            vec!["a".to_string(), "b".to_string()],
            point(px(50.0), px(50.0)),
        );
        state.undo();
        assert!(!state.has_overrides() && !state.can_undo());
        assert!(state.can_redo());
        assert!(state.encode_layout().is_some());
        let mut pinned = State::default();
        pinned.pin(
            vec!["a".to_string(), "b".to_string()],
            point(px(50.0), px(50.0)),
        );
        pinned.reset();
        assert!(!pinned.has_overrides());
        assert!(pinned.encode_layout().is_some());
    }

    #[test]
    fn layout_roundtrip_keeps_pins_and_unpinned_manual_ties() {
        let mut state = State::default();
        state.pin(
            vec!["a".to_string(), "b".to_string()],
            point(px(55.0), px(20.0)),
        );
        state.bind(
            vec!["c".to_string(), "d".to_string()],
            point(px(60.0), px(90.0)),
        );
        state.restore(&["c".to_string(), "d".to_string()]);
        state.selected = vec!["a".to_string()];
        assert!(state.can_undo());

        let raw = state.encode_layout().expect("retained layout encodes");
        for marker in ["selected", "tying"] {
            assert!(!raw.contains(marker), "layout must not persist {marker}");
        }

        let mut loaded = State::default();
        loaded.load_layout(&raw);
        assert!(loaded.style == state.style);
        assert_eq!(loaded.manual.len(), 1);
        assert!(same_tie(&loaded.manual[0], &state.manual[0]));
        assert!(!loaded.manual[0].pinned);
        assert_eq!(loaded.pins.len(), 1);
        assert!(same_tie(&loaded.pins[0], &state.pins[0]));
        assert!(loaded.excluded.is_empty());
        assert!(loaded.selected.is_empty() && !loaded.tying);
        assert!(loaded.can_undo() && !loaded.can_redo());
        assert_eq!(loaded.undo.len(), 3);

        let spans = [
            span("a", 0.0, 0.0),
            span("b", 0.0, 10.0),
            span("c", 0.0, 200.0),
            span("d", 0.0, 210.0),
        ];
        let plan = loaded.plan(&spans);
        assert_eq!(plan.groups.len(), 2);
        assert_eq!(plan.groups[0].ids, vec!["c".to_string(), "d".to_string()]);
        assert!(!plan.groups[0].pinned);
        assert_eq!(plan.groups[1].ids, vec!["a".to_string(), "b".to_string()]);
        assert!(plan.groups[1].pinned);
    }

    #[test]
    fn manual_ties_survive_reset_in_the_encoded_layout() {
        let mut state = State::default();
        let ids = vec!["a".to_string(), "b".to_string()];
        state.bind(ids.clone(), point(px(50.0), px(50.0)));
        state.reset();
        assert!(!state.has_overrides());
        let raw = state.encode_layout().expect("manual ties are retained");
        let mut loaded = State::default();
        loaded.load_layout(&raw);
        assert_eq!(loaded.manual.len(), 1);
        assert!(!loaded.manual[0].pinned);
        assert!(loaded.excluded.is_empty() && loaded.pins.is_empty());
        let plan = loaded.plan(&[span("a", 0.0, 0.0), span("b", 0.0, 10.0)]);
        assert_eq!(plan.groups.len(), 1);
        assert_eq!(plan.groups[0].ids, ids);
    }

    #[test]
    fn layout_roundtrip_keeps_exclusions_and_undo_history() {
        let mut state = State::default();
        state.bind(
            vec!["a".to_string(), "b".to_string()],
            point(px(50.0), px(50.0)),
        );
        state.release(&["a".to_string()]);
        state.undo();
        assert!(state.can_undo() && state.can_redo());
        state.release(&["a".to_string()]);
        assert!(state.can_undo());
        assert!(!state.can_redo());

        let raw = state.encode_layout().expect("exclusions encode");
        let mut loaded = State::default();
        loaded.load_layout(&raw);
        assert_eq!(loaded.excluded, vec!["a".to_string()]);
        assert!(loaded.manual.is_empty());
        assert!(loaded.can_undo() && !loaded.can_redo());
        loaded.undo();
        loaded.redo();
        assert_eq!(loaded.excluded, vec!["a".to_string()]);
    }

    #[test]
    fn malformed_layouts_are_ignored_without_changing_state() {
        let mut state = State::default();
        state.pin(
            vec!["a".to_string(), "b".to_string()],
            point(px(50.0), px(20.0)),
        );
        state.bind(
            vec!["c".to_string(), "d".to_string()],
            point(px(60.0), px(90.0)),
        );
        state.restore(&["c".to_string(), "d".to_string()]);
        state.release(&["e".to_string()]);
        let before = state.encode_layout().expect("retained layout encodes");
        let before_undo = state.can_undo();

        let payloads = [
            "",
            "{",
            "null",
            "[]",
            r#"{"v":2,"style":0,"manual":[],"pins":[],"excluded":[]}"#,
            r#"{"v":1,"style":9,"manual":[],"pins":[],"excluded":[]}"#,
            r#"{"v":1,"style":0,"manual":[],"pins":[]}"#,
            r#"{"v":1,"style":0,"manual":[{"ids":["a"],"x":1.0,"y":2.0,"pinned":true}],"pins":[],"excluded":[]}"#,
            r#"{"v":1,"style":0,"manual":[{"ids":["a","a"],"x":1.0,"y":2.0,"pinned":true}],"pins":[],"excluded":[]}"#,
            r#"{"v":1,"style":0,"manual":[{"ids":["a",""],"x":1.0,"y":2.0,"pinned":true}],"pins":[],"excluded":[]}"#,
            r#"{"v":1,"style":0,"manual":[{"ids":["a","b"],"x":1e40,"y":2.0,"pinned":true}],"pins":[],"excluded":[]}"#,
            r#"{"v":1,"style":0,"manual":[{"ids":["a","b"],"x":1.0,"y":2.0}],"pins":[],"excluded":[]}"#,
            r#"{"v":1,"style":0,"manual":[],"pins":[{"ids":["a","b"],"x":1.0,"y":2.0,"pinned":true}],"excluded":["a"]}"#,
            r#"{"v":1,"style":0,"manual":[],"pins":[],"excluded":[""]}"#,
        ];
        for payload in payloads {
            state.load_layout(payload);
            assert!(
                state.encode_layout().as_deref() == Some(before.as_str()),
                "payload changed state: {payload}"
            );
            assert_eq!(state.can_undo(), before_undo, "payload: {payload}");
        }
    }

    #[test]
    fn undo_to_default_survives_encode_and_reload() {
        let mut state = State::default();
        let ids = vec!["a".to_string(), "b".to_string()];
        state.bind(ids.clone(), point(px(50.0), px(20.0)));
        state.undo();
        assert!(!state.has_overrides() && state.can_redo() && !state.can_undo());

        let raw = state.encode_layout().expect("redo history encodes");
        let mut loaded = State::default();
        loaded.load_layout(&raw);
        assert!(!loaded.has_overrides());
        assert!(loaded.can_redo() && !loaded.can_undo());
        assert_eq!(loaded.redo.len(), 1);

        loaded.redo();
        assert_eq!(loaded.manual.len(), 1);
        assert_eq!(loaded.manual[0].ids, ids);
        assert!(loaded.can_undo() && !loaded.can_redo());
    }

    #[test]
    fn reloaded_redo_restores_the_undone_state() {
        let mut state = State::default();
        state.bind(
            vec!["a".to_string(), "b".to_string()],
            point(px(50.0), px(20.0)),
        );
        state.set_style(Style::Parallel);
        state.undo();
        assert!(state.style == Style::Auto && state.can_redo());

        let raw = state.encode_layout().expect("redo history encodes");
        let mut loaded = State::default();
        loaded.load_layout(&raw);
        loaded.redo();
        assert!(loaded.style == Style::Parallel);
        assert!(loaded.can_undo());
    }

    #[test]
    fn reload_keeps_mixed_undo_and_redo_stacks_in_order() {
        let mut state = State::default();
        let ids = vec!["a".to_string(), "b".to_string()];
        state.bind(ids.clone(), point(px(50.0), px(20.0)));
        state.set_style(Style::Parallel);
        state.undo();

        let raw = state.encode_layout().expect("mixed stacks encode");
        let mut loaded = State::default();
        loaded.load_layout(&raw);
        assert!(loaded.can_undo() && loaded.can_redo());

        loaded.undo();
        assert!(!loaded.has_overrides() && loaded.manual.is_empty());
        loaded.redo();
        assert_eq!(loaded.manual.len(), 1);
        assert!(loaded.style == Style::Auto);
        loaded.redo();
        assert!(loaded.style == Style::Parallel);
    }

    #[test]
    fn edit_after_reload_clears_the_loaded_redo_stack() {
        let mut state = State::default();
        state.bind(
            vec!["a".to_string(), "b".to_string()],
            point(px(50.0), px(20.0)),
        );
        state.undo();
        let raw = state.encode_layout().expect("redo history encodes");

        let mut loaded = State::default();
        loaded.load_layout(&raw);
        assert!(loaded.can_redo());
        loaded.bind(
            vec!["c".to_string(), "d".to_string()],
            point(px(60.0), px(90.0)),
        );
        assert!(!loaded.can_redo() && loaded.can_undo());

        let raw = loaded.encode_layout().expect("new edit encodes");
        let mut again = State::default();
        again.load_layout(&raw);
        assert!(!again.can_redo());
        assert!(again.can_undo());
        again.undo();
        assert!(again.manual.is_empty());
    }

    #[test]
    fn reset_stays_undoable_across_encode_and_reload() {
        let mut state = State::default();
        state.pin(
            vec!["a".to_string(), "b".to_string()],
            point(px(50.0), px(20.0)),
        );
        state.reset();
        assert!(!state.has_overrides() && state.can_undo());

        let raw = state
            .encode_layout()
            .expect("reset is retained through its undo step");
        let mut loaded = State::default();
        loaded.load_layout(&raw);
        assert!(!loaded.has_overrides());
        assert!(loaded.can_undo() && !loaded.can_redo());
        loaded.undo();
        assert_eq!(loaded.pins.len(), 1);
        assert!(loaded.pins[0].pinned);
        assert_eq!(loaded.pins[0].ids, vec!["a".to_string(), "b".to_string()]);
    }

    #[test]
    fn legacy_layout_without_history_loads_empty_stacks() {
        let mut state = State::default();
        state.load_layout(
            r#"{"v":1,"style":2,"manual":[{"ids":["a","b"],"x":50.0,"y":20.0,"pinned":false}],"pins":[],"excluded":[]}"#,
        );
        assert!(state.style == Style::Parallel);
        assert_eq!(state.manual.len(), 1);
        assert!(!state.can_undo() && !state.can_redo());
    }

    #[test]
    fn loaded_history_is_bounded_and_invalid_entries_are_discarded() {
        let entry = |x: f32| {
            format!(
                r#"{{"style":0,"manual":[{{"ids":["a","b"],"x":{x},"y":0.0,"pinned":false}}],"pins":[],"excluded":[]}}"#
            )
        };
        let mut undo = vec![
            r#"{"style":0,"manual":[{"ids":["a"],"x":0.0,"y":0.0,"pinned":false}],"pins":[],"excluded":[]}"#
                .to_string(),
        ];
        undo.extend((0..40).map(|i| entry(i as f32)));
        let redo: Vec<String> = (100..135).map(|i| entry(i as f32)).collect();
        let payload = format!(
            r#"{{"v":1,"style":2,"manual":[],"pins":[],"excluded":[],"undo":[{}],"redo":[{}]}}"#,
            undo.join(","),
            redo.join(",")
        );

        let mut state = State::default();
        state.load_layout(&payload);
        assert!(state.style == Style::Parallel);
        assert_eq!(state.undo.len(), HISTORY);
        assert_eq!(state.redo.len(), HISTORY);
        assert!((f32::from(state.undo[0].manual[0].center.x) - 8.0).abs() < 0.01);
        assert!((f32::from(state.undo[HISTORY - 1].manual[0].center.x) - 39.0).abs() < 0.01);
        assert!((f32::from(state.redo[0].manual[0].center.x) - 103.0).abs() < 0.01);
    }
}
