use super::*;

fn pair(current: &str, snapshot: &str) -> SnapshotPair {
    SnapshotPair {
        path: "src/main.rs".to_string(),
        current: current.to_string(),
        snapshot: snapshot.to_string(),
    }
}

#[test]
fn unchanged_lines_are_not_marked_changed() {
    let (rows, truncated) = diff_rows(&pair(
        "a
b
c
", "a
b
c
",
    ));
    assert!(!truncated);
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| !row.changed));
    assert_eq!(rows[1].current.as_ref().unwrap().1, "b");
    assert_eq!(rows[1].snapshot.as_ref().unwrap().0, 2);
}

#[test]
fn changed_line_pairs_current_with_snapshot() {
    let (rows, _) = diff_rows(&pair(
        "a
b
c", "a
x
c",
    ));
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows.iter().map(|row| row.changed).collect::<Vec<_>>(),
        vec![false, true, false]
    );
    assert_eq!(rows[1].current.as_ref().unwrap().1, "b");
    assert_eq!(rows[1].snapshot.as_ref().unwrap().1, "x");
}

#[test]
fn extra_lines_take_one_side_only() {
    let (rows, _) = diff_rows(&pair(
        "a
b
c", "a",
    ));
    assert_eq!(rows.len(), 3);
    assert!(!rows[0].changed);
    assert_eq!(rows[1].snapshot, None);
    assert_eq!(rows[2].current.as_ref().unwrap().1, "c");
}

#[test]
fn oversized_diff_falls_back_to_linewise_compare() {
    let current = (0..DIFF_LINE_LIMIT + 10)
        .map(|index| format!("line {index}"))
        .collect::<Vec<_>>()
        .join(
            "
",
        );
    let snapshot = current.replace("line 3", "changed");
    let (rows, truncated) = diff_rows(&pair(&current, &snapshot));
    assert!(truncated);
    assert_eq!(rows.len(), DIFF_LINE_LIMIT);
    assert!(rows[3].changed);
    assert!(!rows[4].changed);
}
