use super::*;

pub(super) fn changed_lines(mut pair: SnapshotPair) -> Stage {
    let identical = pair.current == pair.snapshot;
    let mut prefix = 0;
    let mut offset = 0;
    for (current, baseline) in pair
        .current
        .split_inclusive('\n')
        .zip(pair.snapshot.split_inclusive('\n'))
    {
        if current != baseline {
            break;
        }
        prefix += 1;
        offset += current.len();
    }
    pair.current.drain(..offset);
    pair.snapshot.drain(..offset);
    let (mut rows, truncated) = snapshot_diff_rows(&pair);
    rows.retain(|row| row.changed);
    for row in &mut rows {
        for (line, _) in [&mut row.current, &mut row.snapshot].into_iter().flatten() {
            *line += prefix;
        }
    }
    Stage::Difference {
        path: pair.path,
        rows,
        truncated,
        identical,
    }
}
