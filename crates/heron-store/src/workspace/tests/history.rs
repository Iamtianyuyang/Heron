use super::*;

#[test]
fn repeated_keys_preserve_entity_order_but_expose_only_the_last_replayed_value() {
    let (temp, project) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let key = database.ensure_project(&project).unwrap().project_key;
    let file = sample_file();
    database.initialize_registry(&key, &file).unwrap();
    let original = &file.regions[0];
    let mut middle = original.clone();
    middle.label = "middle".into();
    let mut final_record = original.clone();
    final_record.label = "last".into();
    let saved = database
        .run_write(|connection| {
            let mut rows = Vec::new();
            for (before, after) in [(original, &middle), (&middle, &final_record)] {
                upsert_region_row(connection, &key, after)?;
                rows.push(ChangeRow {
                    kind: EntityKind::Region,
                    id: original.id.clone(),
                    before: Some(encode_record(before)?),
                    after: Some(encode_record(after)?),
                });
            }
            finish_change(connection, &key, "twice", rows)
        })
        .unwrap();
    let (undo, changes) = database
        .undo_with_changes(&key, saved.registry_revision)
        .unwrap();
    assert_eq!(undo.entities.len(), 2);
    assert_eq!(undo.entities[0], undo.entities[1]);
    assert_eq!(changes.regions.len(), 1);
    assert_eq!(changes.regions[&original.id].as_ref(), Some(original));
    let (redo, changes) = database
        .redo_with_changes(&key, undo.state.registry_revision)
        .unwrap();
    assert_eq!(redo.entities, undo.entities);
    assert_eq!(changes.regions[&original.id].as_ref(), Some(&final_record));
}

#[test]
fn replay_ignores_unrelated_malformed_rows_and_rolls_back_bad_journal_keys() {
    let (temp, project) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let key = database.ensure_project(&project).unwrap().project_key;
    let file = sample_file();
    let state = database.initialize_registry(&key, &file).unwrap();
    let position = margin_position("papers/ddpm.pdf", "reg_parent", 1, 10, 20, 200_000, false);
    let mut region = file.regions[0].clone();
    region.label = "changed".into();
    let saved = database
        .upsert_region_with_margin_position(&key, state.registry_revision, &region, &position)
        .unwrap();
    let positions = database.load_margin_positions(&key).unwrap();
    let connection = database.connect().unwrap();
    connection
        .execute("UPDATE workspace_links SET theory_heading = 'bad json'", [])
        .unwrap();
    assert!(database.load_registry(&key).is_err());
    for invalid in [
        "bad json".to_string(),
        encode_record(&file.regions[1]).unwrap(),
    ] {
        connection
            .execute(
                "UPDATE workspace_change_rows SET before_json = ?1 WHERE entity_kind = 'region'",
                params![invalid],
            )
            .unwrap();
        assert!(matches!(
            database.undo(&key, saved.registry_revision),
            Err(WorkspaceError::Database(_))
        ));
        assert_eq!(database.project_state(&key).unwrap().as_ref(), Some(&saved));
        assert_eq!(database.load_margin_positions(&key).unwrap(), positions);
    }
    connection
        .execute(
            "UPDATE workspace_change_rows SET before_json = ?1 WHERE entity_kind = 'region'",
            params![encode_record(&file.regions[0]).unwrap()],
        )
        .unwrap();
    let undone = database.undo(&key, saved.registry_revision).unwrap();
    assert!(database.load_margin_positions(&key).unwrap().is_empty());
    let wrong_key = encode_margin_position_entity_id("papers/other.pdf", "reg_parent").unwrap();
    connection
        .execute(
            "UPDATE workspace_change_rows SET entity_id = ?1 WHERE entity_kind = 'margin_position'",
            params![wrong_key],
        )
        .unwrap();
    assert!(matches!(
        database.redo(&key, undone.registry_revision),
        Err(WorkspaceError::Database(_))
    ));
    assert_eq!(
        database.project_state(&key).unwrap().as_ref(),
        Some(&undone)
    );
    assert_eq!(
        load_region_by_id(&connection, &key, &region.id)
            .unwrap()
            .as_ref(),
        Some(&file.regions[0])
    );
    assert!(database.load_margin_positions(&key).unwrap().is_empty());
}
