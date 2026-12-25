use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use heron_store::workspace::HistoryChanges;

use super::*;

impl ProjectSession {
    pub(super) fn apply_history(
        &mut self,
        entry: HistoryEntry,
        changes: HistoryChanges,
    ) -> HistoryEntry {
        let file = &mut self.registry.file;
        apply_records(
            &mut file.regions,
            changes.regions,
            |item| &item.id,
            compare_regions,
        );
        apply_records(
            &mut file.code_blocks,
            changes.code_blocks,
            |item| &item.id,
            compare_code_blocks,
        );
        apply_records(
            &mut file.links,
            changes.links,
            |item| &item.id,
            compare_links,
        );
        apply_records(
            &mut file.evidence,
            changes.evidence,
            |item| &item.id,
            compare_evidence,
        );
        apply_records(
            &mut file.frame_links,
            changes.frame_links,
            |item| &item.id,
            compare_frame_links,
        );
        apply_positions(&mut self.margin_positions, changes.positions);
        apply_records(
            &mut self.stickies,
            changes.stickies,
            |note| &note.id,
            |left, right| left.id.cmp(&right.id),
        );
        apply_records(
            &mut self.annotations,
            changes.annotations,
            |note| &note.id,
            |left, right| left.id.cmp(&right.id),
        );
        if let Some(custom) = changes.custom_ports {
            file.frame_ports = custom.frame_ports;
            file.port_bindings = custom.port_bindings;
        }
        self.finish_mutation(entry.state.clone());
        entry
    }
}

fn apply_records<T>(
    items: &mut Vec<T>,
    changes: HashMap<String, Option<T>>,
    id: impl Fn(&T) -> &str,
    compare: impl Fn(&T, &T) -> Ordering,
) {
    if changes.is_empty() {
        return;
    }
    if changes.len() == 1 {
        let (key, value) = changes.into_iter().next().unwrap();
        if let Some(record) = value {
            upsert_sorted(items, record, id, compare);
        } else {
            items.retain(|item| id(item) != key);
        }
        return;
    }
    items.retain(|item| !changes.contains_key(id(item)));
    items.extend(changes.into_values().flatten());
    items.sort_unstable_by(compare);
}

fn position_key(position: &MarginPosition) -> (&str, &str) {
    (&position.document_path, &position.note_key)
}

pub(super) fn position_index(
    positions: &[MarginPosition],
    path: &str,
    note: &str,
) -> Result<usize, usize> {
    positions.binary_search_by(|item| position_key(item).cmp(&(path, note)))
}

pub(super) fn upsert_position(positions: &mut Vec<MarginPosition>, position: MarginPosition) {
    match position_index(positions, &position.document_path, &position.note_key) {
        Ok(index) => positions[index] = position,
        Err(index) => positions.insert(index, position),
    }
}

fn apply_positions(
    positions: &mut Vec<MarginPosition>,
    changes: HashMap<(String, String), Option<MarginPosition>>,
) {
    if changes.is_empty() {
        return;
    }
    if changes.len() == 1 {
        let ((path, note), value) = changes.into_iter().next().unwrap();
        if let Some(position) = value {
            upsert_position(positions, position);
        } else if let Ok(index) = position_index(positions, &path, &note) {
            positions.remove(index);
        }
        return;
    }
    let keys: HashSet<_> = changes
        .keys()
        .map(|(path, note)| (path.as_str(), note.as_str()))
        .collect();
    positions.retain(|item| !keys.contains(&position_key(item)));
    positions.extend(changes.into_values().flatten());
    positions.sort_unstable_by(|left, right| position_key(left).cmp(&position_key(right)));
}
