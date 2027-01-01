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
