use super::*;

#[test]
fn connecting_only_accepts_current_endpoints_and_never_overwrites_records() {
    let (temp, project) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let key = database.ensure_project(&project).unwrap().project_key;
    let file = sample_file();
    let revision = database
        .initialize_registry(&key, &file)
        .unwrap()
        .registry_revision;
    let region = &file.regions[0];
    let area = region.theory.area.as_ref().unwrap();
    let block = &file.code_blocks[0];
    let mut duplicate = block.clone();
    duplicate.id = "new".into();
    duplicate.code.symbol = None;
    assert!(database
        .create_code_block(&key, revision, &duplicate)
        .is_err());
    let mut link = file.links[0].clone();
    link.id = "connect".into();
    link.region_id = Some(region.id.clone());
    link.theory = TheoryAnchor {
        path: region.theory.path.clone(),
        heading: region.theory.heading.clone(),
        quote: region.theory.start.clone(),
    };
    let connect = |revision, area, code_id, link: &Link| {
        database.connect_blocks(&key, revision, area, code_id, link)
    };
    assert!(connect(revision, area, &block.id, &link).is_err());
    let mut changed = area.clone();
    changed.left += 1;
    assert!(connect(revision, &changed, &file.links[0].id, &link).is_err());
    assert!(connect(revision, area, "missing", &link).is_err());
    let saved = connect(revision, area, &file.links[0].id, &link).unwrap();
    assert_eq!(saved.registry_revision, revision + 1);
    link.id = "another".into();
    assert!(connect(saved.registry_revision, area, &file.links[0].id, &link).is_err());
    link.id = "connect".into();
    link.code = block.code.clone();
    assert!(connect(saved.registry_revision, area, &block.id, &link).is_err());
    let undo = database
        .undo_with_history(&key, saved.registry_revision)
        .unwrap();
    assert_eq!(undo.label, "connect_blocks");
    assert_eq!(undo.entities.len(), 1);
    assert_eq!(
        canonical(database.load_registry(&key).unwrap().file),
        canonical(file)
    );
}
