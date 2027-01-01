use super::*;

#[test]
fn frame_links_round_trip_yaml_undo_restart_and_region_delete() {
    let (temp, root) = setup_project();
    let path = temp.path().join("data/heron.db");
    let database = Database::open(&path).unwrap();
    let key = database.ensure_project(&root).unwrap().project_key;
    let state = database.initialize_registry(&key, &sample_file()).unwrap();
    let (state, _) = database
        .add_frame_port(
            &key,
            state.registry_revision,
            &FrameEndpoint::Region("reg_child".into()),
            &port("child_port", FrameSide::Top, 350),
        )
        .unwrap();
    let link = FrameLink {
        id: "flk_1".into(),
        from_region_id: "reg_parent".into(),
        to_region_id: "reg_child".into(),
        from_port: None,
        to_port: Some("child_port".into()),
        color: Some(3),
        created_at: "t8".into(),
        updated_at: "t9".into(),
    };
    let state = database
        .upsert_frame_link(&key, state.registry_revision, &link)
        .unwrap();
    assert_eq!(state.registry_schema, 6);
    assert_eq!(
        database.load_registry(&key).unwrap().file.frame_links,
        vec![link.clone()]
    );
    let duplicate = FrameLink {
        id: "flk_2".into(),
        from_region_id: "reg_child".into(),
        to_region_id: "reg_parent".into(),
        from_port: Some("child_port".into()),
        to_port: None,
        color: None,
        created_at: String::new(),
        updated_at: String::new(),
    };
    let error = database
        .upsert_frame_link(&key, state.registry_revision, &duplicate)
        .unwrap_err()
        .to_string();
    assert!(error.contains("duplicate frame link"), "{error}");
    let wrong_owner = FrameLink {
        from_port: Some("child_port".into()),
        to_port: None,
        ..link.clone()
    };
    let error = database
        .upsert_frame_link(&key, state.registry_revision, &wrong_owner)
        .unwrap_err()
        .to_string();
    assert!(error.contains("does not belong"), "{error}");
    let error = database
        .remove_frame_port(
            &key,
            state.registry_revision,
            &FrameEndpoint::Region("reg_child".into()),
            "child_port",
        )
        .unwrap_err()
        .to_string();
    assert!(error.contains("仍被关联"), "{error}");

    let exported = database
        .export_links_yaml(&key, Some(state.registry_revision))
        .unwrap();
    let text = fs::read_to_string(&exported.path).unwrap();
    assert!(text.contains("schema: 6"));
    assert!(text.contains("frame_links:"));
    let parsed = parse_links(&text).unwrap();
    assert_eq!(parsed.frame_links, vec![link.clone()]);
    assert_eq!(links_yaml(&parsed).unwrap(), text);
    drop(database);

    let second = Database::open(temp.path().join("data/second.db")).unwrap();
    let second_key = second.ensure_project(&root).unwrap().project_key;
    let imported = second.import_links_yaml(&second_key, None).unwrap();
    assert_eq!(imported.state.registry_schema, 6);
    let loaded = second.load_registry(&second_key).unwrap();
    assert_eq!(loaded.file.frame_links, vec![link.clone()]);
    assert!(loaded.file.validate().is_ok());
    assert_sqlite_integrity(&second);
    drop(second);

    let database = Database::open(&path).unwrap();
    let reopened = database.load_registry(&key).unwrap();
    assert_eq!(reopened.file.frame_links, vec![link.clone()]);
    let (undo, changes) = database
        .undo_with_changes(&key, state.registry_revision)
        .unwrap();
    assert_eq!(undo.label, "upsert_frame_link");
    assert_eq!(changes.frame_links.get("flk_1"), Some(&None));
    assert!(database
        .load_registry(&key)
        .unwrap()
        .file
        .frame_links
        .is_empty());
    let (redo, changes) = database
        .redo_with_changes(&key, undo.state.registry_revision)
        .unwrap();
    assert_eq!(changes.frame_links.get("flk_1"), Some(&Some(link.clone())));
    assert_eq!(
        database.load_registry(&key).unwrap().file.frame_links,
        vec![link.clone()]
    );
    let removed = database
        .remove_region(&key, redo.state.registry_revision, "reg_child")
        .unwrap();
    let after = database.load_registry(&key).unwrap();
    assert!(after.file.frame_links.is_empty());
    let (undo, changes) = database
        .undo_with_changes(&key, removed.registry_revision)
        .unwrap();
    assert_eq!(undo.label, "remove_region");
    assert_eq!(changes.frame_links.get("flk_1"), Some(&Some(link.clone())));
    let restored = database.load_registry(&key).unwrap();
    assert_eq!(restored.file.frame_links, vec![link]);
    assert!(restored
        .file
        .regions
        .iter()
        .any(|region| region.id == "reg_child"));
    assert_sqlite_integrity(&database);
}

#[test]
fn out_of_range_frame_link_color_loads_as_default_with_warning() {
    let (temp, root) = setup_project();
    let path = temp.path().join("data/heron.db");
    let database = Database::open(&path).unwrap();
    let key = database.ensure_project(&root).unwrap().project_key;
    let state = database.initialize_registry(&key, &sample_file()).unwrap();
    let link = FrameLink {
        id: "flk_bad_color".into(),
        from_region_id: "reg_parent".into(),
        to_region_id: "reg_child".into(),
        from_port: None,
        to_port: None,
        color: Some(2),
        created_at: "t8".into(),
        updated_at: "t9".into(),
    };
    database
        .upsert_frame_link(&key, state.registry_revision, &link)
        .unwrap();

    let set_color = |value: i64| {
        database
            .connect()
            .unwrap()
            .execute(
                "UPDATE workspace_frame_links SET color = ?3
                 WHERE project_key = ?1 AND id = ?2",
                params![&key, &link.id, value],
            )
            .unwrap();
    };

    // 人工改库把合法色 2 改成越界的 9：读侧必须回退默认色并留下可见的 warning。
    set_color(9);
    let loaded = database.load_registry(&key).unwrap();
    assert_eq!(loaded.file.frame_links.len(), 1);
    assert_eq!(loaded.file.frame_links[0].color, None);
    assert_eq!(loaded.warnings.len(), 1);
    assert!(
        loaded.warnings[0].contains(&link.id),
        "warning 应能识别出具体连线：{:?}",
        loaded.warnings
    );
    assert!(loaded.file.validate().is_ok());

    // 256 不能因为 `as u8` 环绕成 0 而被当成合法色。
    set_color(256);
    let wrapped = database.load_registry(&key).unwrap();
    assert_eq!(wrapped.file.frame_links[0].color, None);
    assert_eq!(wrapped.warnings.len(), 1);

    // 合法档位 0..=7 一个都不动，也不产生 warning。
    set_color(2);
    let valid = database.load_registry(&key).unwrap();
    assert_eq!(valid.file.frame_links[0].color, Some(2));
    assert!(valid.warnings.is_empty());
    assert_sqlite_integrity(&database);
}
