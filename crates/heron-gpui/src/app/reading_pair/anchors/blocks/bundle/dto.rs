use super::*;

pub(in crate::app::reading_pair::anchors::blocks) fn style_byte(style: Style) -> u8 {
    match style {
        Style::Auto => 0,
        Style::Plain => 1,
        Style::Parallel => 2,
        Style::Merged => 3,
    }
}

pub(in crate::app::reading_pair::anchors::blocks) fn style_from_byte(value: u8) -> Option<Style> {
    match value {
        0 => Some(Style::Auto),
        1 => Some(Style::Plain),
        2 => Some(Style::Parallel),
        3 => Some(Style::Merged),
        _ => None,
    }
}

pub(in crate::app::reading_pair::anchors::blocks) fn tie_dto(tie: &Tie) -> TieDto {
    TieDto {
        ids: tie.ids.clone(),
        x: f32::from(tie.center.x),
        y: f32::from(tie.center.y),
        pinned: tie.pinned,
    }
}

pub(in crate::app::reading_pair::anchors::blocks) fn snapshot_dto(
    snapshot: &Snapshot,
) -> SnapshotDto {
    SnapshotDto {
        style: style_byte(snapshot.style),
        manual: snapshot.manual.iter().map(tie_dto).collect(),
        pins: snapshot.pins.iter().map(tie_dto).collect(),
        excluded: snapshot.excluded.clone(),
    }
}

/// Validate one flat snapshot on its own. Every id may appear once within the
/// snapshot; a history entry and the current layout are checked separately.
pub(in crate::app::reading_pair::anchors::blocks) fn snapshot_from_dto(
    dto: &SnapshotDto,
) -> Option<Snapshot> {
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
pub(in crate::app::reading_pair::anchors::blocks) fn tie_from_dto<'a>(
    dto: &'a TieDto,
    seen: &mut Vec<&'a str>,
) -> Option<Tie> {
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

pub(in crate::app::reading_pair::anchors::blocks) fn unique(ids: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

pub(in crate::app::reading_pair::anchors::blocks) fn overlaps(
    ids: &[String],
    other: &[String],
) -> bool {
    ids.iter().any(|id| other.contains(id))
}

pub(in crate::app::reading_pair::anchors::blocks) fn same_set(
    ids: &[String],
    other: &[String],
) -> bool {
    ids.len() == other.len() && ids.iter().all(|id| other.contains(id))
}

pub(in crate::app::reading_pair::anchors::blocks) fn truncate(history: &mut Vec<Snapshot>) {
    if history.len() > HISTORY {
        history.remove(0);
    }
}

/// Trim a loaded stack to its newest `HISTORY` entries, matching the runtime
/// bound that drops the oldest step when a new one is pushed.
pub(in crate::app::reading_pair::anchors::blocks) fn bound_history(
    mut history: Vec<Snapshot>,
) -> Vec<Snapshot> {
    if history.len() > HISTORY {
        history.drain(..history.len() - HISTORY);
    }
    history
}
