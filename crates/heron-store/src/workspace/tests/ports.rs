use super::*;
use heron_domain::links::{
    links_yaml, CodeAnchor, FrameEndpoint, FrameLink, FrameOwner, FramePort, FrameSide,
};

fn port(id: &str, side: FrameSide, offset_milli: u16) -> FramePort {
    FramePort {
        id: id.into(),
        side,
        offset_milli,
    }
}

fn binding(link_id: &str, paper_port: Option<&str>, code_port: Option<&str>) -> PortBindingUpdate {
    PortBindingUpdate {
        link_id: link_id.into(),
        paper_port: paper_port.map(str::to_owned),
        code_port: code_port.map(str::to_owned),
    }
}

#[test]
fn custom_ports_round_trip_undo_redo_branch_and_restart() {
    let (temp, root) = setup_project();
    let path = temp.path().join("data/heron.db");
    let database = Database::open(&path).unwrap();
    let key = database.ensure_project(&root).unwrap().project_key;
    let initial = database.initialize_registry(&key, &sample_file()).unwrap();
    let endpoint = FrameEndpoint::Region("reg_child".into());
    let (added, custom) = database
        .add_frame_port(
            &key,
            initial.registry_revision,
            &endpoint,
            &port("paper_port", FrameSide::Top, 250),
        )
        .unwrap();
    assert_eq!(added.registry_revision, initial.registry_revision + 1);
    assert_eq!(database.load_custom_ports_state(&key).unwrap(), custom);

    let (added, custom) = database
        .add_frame_port(
            &key,
            added.registry_revision,
            &endpoint,
            &port("unused_port", FrameSide::Right, 750),
        )
        .unwrap();
    assert_eq!(custom.frame_ports[0].ports.len(), 2);
    let (bound, custom) = database
        .set_port_binding(
            &key,
            added.registry_revision,
            &binding("lnk_noise", Some("paper_port"), None),
        )
        .unwrap();
    assert_eq!(custom.port_bindings.len(), 1);

    let before_remove = database.load_custom_ports_state(&key).unwrap();
    let error = database
        .remove_frame_port(&key, bound.registry_revision, &endpoint, "paper_port")
        .unwrap_err();
    assert!(
        matches!(error, WorkspaceError::Validation(ref message) if message.contains("lnk_noise"))
    );
    assert_eq!(
        database.load_custom_ports_state(&key).unwrap(),
        before_remove
    );
    assert_eq!(database.project_state(&key).unwrap().unwrap(), bound);

    let (removed, custom) = database
        .remove_frame_port(&key, bound.registry_revision, &endpoint, "unused_port")
        .unwrap();
    assert_eq!(custom.frame_ports[0].ports.len(), 1);
    let (moved, custom) = database
        .move_frame_port(
            &key,
            removed.registry_revision,
            &endpoint,
            "paper_port",
            FrameSide::Bottom,
            600,
        )
        .unwrap();
    assert_eq!(custom.frame_ports[0].ports[0].offset_milli, 600);
    assert_eq!(
        custom.port_bindings[0].paper_port.as_deref(),
        Some("paper_port")
    );
    assert_eq!(database.load_registry(&key).unwrap().state, moved);

    let (undo, changes) = database
        .undo_with_changes(&key, moved.registry_revision)
        .unwrap();
    assert_eq!(undo.label, "move_frame_port");
    assert!(undo.entities.is_empty());
    let restored = changes.custom_ports.unwrap();
    assert_eq!(restored.frame_ports[0].ports[0].side, FrameSide::Top);
    assert_eq!(restored.frame_ports[0].ports[0].offset_milli, 250);
    let (redo, changes) = database
        .redo_with_changes(&key, undo.state.registry_revision)
        .unwrap();
    assert_eq!(
        redo.state.registry_revision,
        undo.state.registry_revision + 1
    );
    assert_eq!(changes.custom_ports, Some(custom.clone()));

    let (undone, _) = database
        .undo_with_changes(&key, redo.state.registry_revision)
        .unwrap();
    let (_, branched) = database
        .add_frame_port(
            &key,
            undone.state.registry_revision,
            &endpoint,
            &port("branch_port", FrameSide::Left, 500),
        )
        .unwrap();
    assert!(branched.frame_ports[0]
        .ports
        .iter()
        .any(|item| item.id == "branch_port"));
    let saved_state = database.project_state(&key).unwrap().unwrap();
    assert!(matches!(
        database.redo_with_changes(&key, saved_state.registry_revision),
        Err(WorkspaceError::NotFound(_))
    ));
    let saved = database.load_registry(&key).unwrap();
    assert_eq!(saved.file.frame_ports[0].ports.len(), 2);
    assert_eq!(saved.file.port_bindings.len(), 1);
    assert!(saved.file.validate().is_ok());
    drop(database);

    let reopened = Database::open(&path).unwrap();
    assert_eq!(reopened.load_registry(&key).unwrap(), saved);
    assert_eq!(
        reopened.load_custom_ports_state(&key).unwrap().frame_ports,
        saved.file.frame_ports
    );
    assert_sqlite_integrity(&reopened);
}

#[test]
fn owner_removal_and_rewire_keep_bindings_valid_and_reversible() {
    let (temp, root) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let key = database.ensure_project(&root).unwrap().project_key;
    let mut file = sample_file();
    let code = file.code_blocks[0].code.clone();
    file.links[0].code = code.clone();
    let state = database.initialize_registry(&key, &file).unwrap();
    let child = FrameEndpoint::Region("reg_child".into());
    let parent = FrameEndpoint::Region("reg_parent".into());
    let code_endpoint = FrameEndpoint::Code("blk_forward".into());
    let (state, _) = database
        .add_frame_port(
            &key,
            state.registry_revision,
            &child,
            &port("child_port", FrameSide::Top, 200),
        )
        .unwrap();
    let (state, _) = database
        .add_frame_port(
            &key,
            state.registry_revision,
            &parent,
            &port("parent_port", FrameSide::Top, 300),
        )
        .unwrap();
    let (state, _) = database
        .add_frame_port(
            &key,
            state.registry_revision,
            &code_endpoint,
            &port("code_port", FrameSide::Left, 400),
        )
        .unwrap();
    let (state, _) = database
        .set_port_binding(
            &key,
            state.registry_revision,
            &binding("lnk_noise", Some("child_port"), Some("code_port")),
        )
        .unwrap();
    let bound = database.load_registry(&key).unwrap().file;
    let removed = database
        .remove_region(&key, state.registry_revision, "reg_child")
        .unwrap();
    let custom = database.load_custom_ports_state(&key).unwrap();
    assert!(custom
        .frame_ports
        .iter()
        .all(|set| set.owner != FrameOwner::region("reg_child")));
    assert_eq!(custom.port_bindings.len(), 1);
    assert_eq!(custom.port_bindings[0].paper_port, None);
    assert_eq!(
        custom.port_bindings[0].code_port.as_deref(),
        Some("code_port")
    );
    let removed_file = database.load_registry(&key).unwrap().file;
    assert_eq!(removed_file.links[0].region_id, None);
    assert!(removed_file.validate().is_ok());
    let (undo, changes) = database
        .undo_with_changes(&key, removed.registry_revision)
        .unwrap();
    assert_eq!(undo.label, "remove_region");
    assert_eq!(
        changes.custom_ports.unwrap().port_bindings[0]
            .paper_port
            .as_deref(),
        Some("child_port")
    );
    assert_eq!(database.load_registry(&key).unwrap().file, bound);

    let mut rewired = bound.links[0].clone();
    let parent_region = bound
        .regions
        .iter()
        .find(|region| region.id == "reg_parent")
        .unwrap();
    rewired.region_id = Some("reg_parent".into());
    rewired.theory.path = "papers/ddpm.pdf".into();
    rewired.theory.heading = parent_region.theory.heading.clone();
    rewired.theory.quote = parent_region.theory.start.clone();
    let current = database.project_state(&key).unwrap().unwrap();
    let (rewritten, custom) = database
        .rewire_link_with_ports(
            &key,
            current.registry_revision,
            &rewired,
            None,
            Some("parent_port"),
            Some("code_port"),
            || Ok(()),
        )
        .unwrap();
    assert_eq!(
        custom.port_bindings[0].paper_port.as_deref(),
        Some("parent_port")
    );
    let after_rewire = database.load_registry(&key).unwrap().file;
    assert_eq!(
        after_rewire.links[0].region_id.as_deref(),
        Some("reg_parent")
    );
    assert_eq!(after_rewire.links[0].code, code);
    assert!(after_rewire.validate().is_ok());
    database.undo(&key, rewritten.registry_revision).unwrap();
    assert_eq!(database.load_registry(&key).unwrap().file, bound);

    let current = database.project_state(&key).unwrap().unwrap();
    let unlinked = database
        .remove_link(&key, current.registry_revision, "lnk_noise")
        .unwrap();
    let custom = database.load_custom_ports_state(&key).unwrap();
    assert!(custom.port_bindings.is_empty());
    assert_eq!(custom.frame_ports.len(), 3);
    database.undo(&key, unlinked.registry_revision).unwrap();
    assert_eq!(database.load_registry(&key).unwrap().file, bound);
    let current = database.project_state(&key).unwrap().unwrap();
    database
        .remove_link(&key, current.registry_revision, "lnk_noise")
        .unwrap();
    let current = database.project_state(&key).unwrap().unwrap();
    let no_block = database
        .remove_code_block(&key, current.registry_revision, "blk_forward")
        .unwrap();
    let custom = database.load_custom_ports_state(&key).unwrap();
    assert_eq!(custom.frame_ports.len(), 2);
    assert!(custom
        .frame_ports
        .iter()
        .all(|set| !matches!(set.owner, FrameOwner::Code { .. })));
    let (restored_block, _) = database
        .undo_with_changes(&key, no_block.registry_revision)
        .unwrap();
    let restored = database.load_registry(&key).unwrap().file;
    assert!(restored.links.is_empty());
    assert!(restored.port_bindings.is_empty());
    assert!(restored
        .code_blocks
        .iter()
        .any(|block| block.id == "blk_forward"));
    assert_eq!(restored.frame_ports.len(), 3);
    database
        .undo(&key, restored_block.state.registry_revision)
        .unwrap();
    assert_eq!(database.load_registry(&key).unwrap().file, bound);
    assert_sqlite_integrity(&database);
}

#[test]
fn shared_code_frame_resize_updates_all_records_and_keeps_ports_in_one_group() {
    let (temp, root) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let key = database.ensure_project(&root).unwrap().project_key;
    let mut file = sample_file();
    let old_code = file.code_blocks[0].code.clone();
    file.links[0].code = old_code.clone();
    let mut second = file.links[0].clone();
    second.id = "lnk_parent".into();
    second.region_id = Some("reg_parent".into());
    second.note = "parent note".into();
    file.links.push(second);
    file.code_blocks.push(CodeBlock {
        id: "unrelated".into(),
        color: 4,
        code: CodeAnchor {
            path: "src/train.py".into(),
            symbol: None,
            language: Some("python".into()),
            start: 15,
            end: 16,
            start_column: None,
            end_column: None,
            snippet: "unrelated()".into(),
            hash: "sha256:2222".into(),
        },
    });
    let state = database.initialize_registry(&key, &file).unwrap();
    let child = FrameEndpoint::Region("reg_child".into());
    let parent = FrameEndpoint::Region("reg_parent".into());
    let code_endpoint = FrameEndpoint::Code("blk_forward".into());
    let (state, _) = database
        .add_frame_port(
            &key,
            state.registry_revision,
            &child,
            &port("child_port", FrameSide::Top, 100),
        )
        .unwrap();
    let (state, _) = database
        .add_frame_port(
            &key,
            state.registry_revision,
            &parent,
            &port("parent_port", FrameSide::Bottom, 900),
        )
        .unwrap();
    let (state, _) = database
        .add_frame_port(
            &key,
            state.registry_revision,
            &code_endpoint,
            &port("shared_code_port", FrameSide::Right, 500),
        )
        .unwrap();
    let (state, _) = database
        .set_port_binding(
            &key,
            state.registry_revision,
            &binding("lnk_noise", Some("child_port"), Some("shared_code_port")),
        )
        .unwrap();
    let (state, _) = database
        .set_port_binding(
            &key,
            state.registry_revision,
            &binding("lnk_parent", Some("parent_port"), None),
        )
        .unwrap();
    let before_state = database.load_registry(&key).unwrap();
    let before = before_state.file.clone();

    let mut new_code = old_code.clone();
    new_code.end = 11;
    new_code.start_column = Some(5);
    new_code.end_column = Some(12);
    new_code.snippet = "model(x".into();
    new_code.hash = "sha256:newcode".into();
    let stale = database
        .edit_checked_code_frame(
            &key,
            state.registry_revision + 1,
            &old_code,
            &new_code,
            || Ok(()),
        )
        .unwrap_err();
    assert!(matches!(stale, WorkspaceError::StaleRevision { .. }));
    let failed = database
        .edit_checked_code_frame(&key, state.registry_revision, &old_code, &new_code, || {
            Err(WorkspaceError::Validation("source changed".into()))
        })
        .unwrap_err();
    assert!(matches!(failed, WorkspaceError::Validation(_)));
    assert_eq!(database.load_registry(&key).unwrap(), before_state);

    let result = database
        .edit_checked_code_frame(&key, state.registry_revision, &old_code, &new_code, || {
            Ok(())
        })
        .unwrap();
    assert_eq!(result.state.registry_revision, state.registry_revision + 1);
    assert_eq!(result.code_blocks, vec!["blk_forward".to_string()]);
    assert_eq!(
        result.links,
        vec!["lnk_noise".to_string(), "lnk_parent".to_string()]
    );
    let after_state = database.load_registry(&key).unwrap();
    let after = &after_state.file;
    assert_eq!(after.code_blocks[0].code, new_code);
    assert_eq!(after.code_blocks[0].color, before.code_blocks[0].color);
    for link in after
        .links
        .iter()
        .filter(|link| link.id == "lnk_noise" || link.id == "lnk_parent")
    {
        assert_eq!(link.code, new_code);
    }
    assert_eq!(
        after
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap()
            .note,
        before
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap()
            .note
    );
    assert_eq!(
        after
            .code_blocks
            .iter()
            .find(|block| block.id == "unrelated")
            .unwrap()
            .code,
        before
            .code_blocks
            .iter()
            .find(|block| block.id == "unrelated")
            .unwrap()
            .code
    );
    assert_eq!(
        after.frame_ports_for_owner(&FrameOwner::code(&new_code))[0].id,
        "shared_code_port"
    );
    assert_eq!(
        after
            .frame_ports_for_owner(&FrameOwner::code(&old_code))
            .len(),
        0
    );
    assert_eq!(after.port_bindings, before.port_bindings);
    assert_eq!(
        after
            .port_bindings
            .iter()
            .find(|item| item.link_id == "lnk_noise")
            .unwrap()
            .code_port
            .as_deref(),
        Some("shared_code_port")
    );
    assert!(after.validate().is_ok());

    let (undo, changes) = database
        .undo_with_changes(&key, result.state.registry_revision)
        .unwrap();
    assert_eq!(undo.label, "resize_code_frame");
    assert_eq!(undo.entities.len(), 3);
    assert_eq!(changes.links.len(), 2);
    assert_eq!(changes.code_blocks.len(), 1);
    assert!(changes.custom_ports.is_some());
    assert_eq!(database.load_registry(&key).unwrap().file, before);
    let (redo, _) = database
        .redo_with_changes(&key, undo.state.registry_revision)
        .unwrap();
    assert_eq!(redo.label, "resize_code_frame");
    assert_eq!(&database.load_registry(&key).unwrap().file, after);
    assert_sqlite_integrity(&database);
}

#[test]
fn v11_migration_adds_custom_port_columns_and_keeps_journal_replayable() {
    let (temp, root) = setup_project();
    let path = temp.path().join("data/heron.db");
    let database = Database::open(&path).unwrap();
    let key = database.ensure_project(&root).unwrap().project_key;
    let state = database.initialize_registry(&key, &sample_file()).unwrap();
    let (state, custom) = database
        .add_frame_port(
            &key,
            state.registry_revision,
            &FrameEndpoint::Region("reg_child".into()),
            &port("migrated_port", FrameSide::Left, 500),
        )
        .unwrap();
    drop(database);
    {
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "ALTER TABLE workspace_projects DROP COLUMN frame_ports;
                 ALTER TABLE workspace_projects DROP COLUMN port_bindings;
                 UPDATE workspace_projects SET registry_schema = 4;",
            )
            .unwrap();
        connection.pragma_update(None, "user_version", 11).unwrap();
    }
    let database = Database::open(&path).unwrap();
    let backups: Vec<_> = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("heron.db.pre-v11-")
        })
        .collect();
    assert_eq!(backups.len(), 1);
    let connection = database.connect().unwrap();
    for column in ["frame_ports", "port_bindings"] {
        let found: i64 = connection
            .query_row(
                "SELECT count(*) FROM pragma_table_info('workspace_projects')
                 WHERE name = ?1 AND dflt_value = '''[]''' AND \"notnull\" = 1",
                [column],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(found, 1);
    }
    drop(connection);
    assert_eq!(
        database.load_custom_ports_state(&key).unwrap(),
        CustomPortsState::default()
    );
    assert_eq!(
        database
            .project_state(&key)
            .unwrap()
            .unwrap()
            .registry_schema,
        4
    );
    let (undo, _) = database
        .undo_with_changes(&key, state.registry_revision)
        .unwrap();
    assert_eq!(undo.label, "add_frame_port");
    assert!(undo.entities.is_empty());
    assert_eq!(
        database.load_custom_ports_state(&key).unwrap(),
        CustomPortsState::default()
    );
    let (redo, changes) = database
        .redo_with_changes(&key, undo.state.registry_revision)
        .unwrap();
    assert_eq!(redo.state.registry_schema, 5);
    assert_eq!(changes.custom_ports, Some(custom));
    assert_eq!(
        database.load_registry(&key).unwrap().file.frame_ports,
        database.load_custom_ports_state(&key).unwrap().frame_ports
    );
    assert_sqlite_integrity(&database);
}

#[test]
fn exported_yaml_round_trips_custom_ports_into_a_fresh_database() {
    let (temp, root) = setup_project();
    let first_path = temp.path().join("data/heron.db");
    let database = Database::open(&first_path).unwrap();
    let key = database.ensure_project(&root).unwrap().project_key;
    let state = database.initialize_registry(&key, &sample_file()).unwrap();
    let (state, _) = database
        .add_frame_port(
            &key,
            state.registry_revision,
            &FrameEndpoint::Region("reg_child".into()),
            &port("yaml_port", FrameSide::Top, 350),
        )
        .unwrap();
    let (state, _) = database
        .set_port_binding(
            &key,
            state.registry_revision,
            &binding("lnk_noise", Some("yaml_port"), None),
        )
        .unwrap();
    let exported = database
        .export_links_yaml(&key, Some(state.registry_revision))
        .unwrap();
    let text = fs::read_to_string(&exported.path).unwrap();
    assert!(text.contains("schema: 5"));
    assert!(text.contains("frame_ports:"));
    assert!(text.contains("port_bindings:"));
    let parsed = parse_links(&text).unwrap();
    assert_eq!(parsed.frame_ports.len(), 1);
    assert_eq!(parsed.port_bindings.len(), 1);
    assert_eq!(links_yaml(&parsed).unwrap(), text);
    drop(database);

    let second = Database::open(temp.path().join("data/second.db")).unwrap();
    let second_key = second.ensure_project(&root).unwrap().project_key;
    let imported = second.import_links_yaml(&second_key, None).unwrap();
    assert_eq!(imported.state.registry_schema, 5);
    assert!(imported.skipped_records == 0);
    let loaded = second.load_registry(&second_key).unwrap();
    assert_eq!(loaded.file.frame_ports, parsed.frame_ports);
    assert_eq!(loaded.file.port_bindings, parsed.port_bindings);
    assert!(loaded.file.validate().is_ok());
    assert_sqlite_integrity(&second);
}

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
