use super::super::pdf_area::ATTACHED_LINKS;
use super::*;
use rusqlite::StatementStatus;

#[test]
fn pdf_area_lookup_work_does_not_scale_with_unrelated_links() {
    let (temp, project) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let key = database.ensure_project(&project).unwrap().project_key;
    let mut file = sample_file();
    let state = database.initialize_registry(&key, &file).unwrap();
    let lookup_steps = || {
        let connection = database.connect().unwrap();
        let mut statement = connection.prepare(ATTACHED_LINKS).unwrap();
        let attached = statement
            .query_map(params![key, "reg_child"], link_from_row)
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(attached.len(), 1);
        assert_eq!(attached[0].id, "lnk_noise");
        statement.get_status(StatementStatus::VmStep)
    };
    let baseline = lookup_steps();
    for line in 20..148 {
        let mut other = file.links[0].clone();
        other.id = format!("other_{line}");
        other.region_id = None;
        other.code.start = line;
        other.code.end = line;
        file.links.push(other);
    }
    database
        .replace_registry(&key, state.registry_revision, &file)
        .unwrap();
    let expanded = lookup_steps();
    assert!(
        baseline > 0 && expanded <= baseline * 2,
        "unrelated links increased SQLite VM steps from {baseline} to {expanded}"
    );
}

#[test]
fn checked_pdf_move_validates_under_the_writer_lock_and_rolls_back() {
    let (temp, project) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let key = database.ensure_project(&project).unwrap().project_key;
    let file = sample_file();
    let state = database.initialize_registry(&key, &file).unwrap();
    let before = database.load_registry(&key).unwrap();
    let mut region = file.regions[0].clone();
    region.theory.area.as_mut().unwrap().left += 1;
    let observer = database.connect().unwrap();
    observer.busy_timeout(std::time::Duration::ZERO).unwrap();
    let error = database
        .edit_checked_pdf_areas(&key, state.registry_revision, &[region], || {
            let locked = observer.execute_batch("BEGIN IMMEDIATE").unwrap_err();
            assert_eq!(
                locked.sqlite_error_code(),
                Some(rusqlite::ErrorCode::DatabaseBusy)
            );
            Err(WorkspaceError::Validation("changed PDF".into()))
        })
        .unwrap_err();
    assert!(matches!(error, WorkspaceError::Validation(message) if message == "changed PDF"));
    observer.execute_batch("BEGIN IMMEDIATE; ROLLBACK").unwrap();
    assert_eq!(database.load_registry(&key).unwrap(), before);
}

#[test]
fn pdf_area_edit_journals_only_attached_links_in_binary_id_order() {
    let (temp, project) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let key = database.ensure_project(&project).unwrap().project_key;
    let mut file = sample_file();
    let mut region = file.regions[0].clone();
    for (id, line) in [("link_a", 20), ("link_Z", 21), ("link_10", 22)] {
        let mut link = file.links[0].clone();
        link.id = id.to_owned();
        link.region_id = Some(region.id.clone());
        link.theory.path = region.theory.path.clone();
        link.theory.quote = region.theory.start.clone();
        link.code.start = line;
        link.code.end = line;
        file.links.push(link);
    }
    let state = database.initialize_registry(&key, &file).unwrap();
    region.theory.area.as_mut().unwrap().left += 1;
    region.theory.start = quote("moved", "beef");
    let (saved, updated) = database
        .edit_pdf_areas(&key, state.registry_revision, &[region])
        .unwrap();
    assert_eq!(updated.len(), 3);
    let undo = database
        .undo_with_history(&key, saved.registry_revision)
        .unwrap();
    assert_eq!(
        undo.entities
            .iter()
            .rev()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>(),
        ["reg_parent", "link_10", "link_Z", "link_a"]
    );
    assert_eq!(
        canonical(database.load_registry(&key).unwrap().file),
        canonical(file)
    );
}
