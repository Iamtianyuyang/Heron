use super::*;
use crate::workspace::tests::setup_project;

fn fixture() -> SourceDraft {
    SourceDraft {
        base_hash: format!("sha256:{}", "a".repeat(64)),
        encoding: "utf-16le".into(),
        text: "草稿\r\n".into(),
    }
}

#[test]
fn quotas_never_evict_other_drafts_and_allow_replacing_a_full_slot() {
    let (temp, root) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let key = database.ensure_project(&root).unwrap().project_key;
    let save = |number: usize, value: Option<&SourceDraft>| {
        let path = SourceDraftPath::parse(&format!("code/{number}.py")).unwrap();
        database.set_source_draft(&key, &path, value, || Ok(()))
    };
    let draft = fixture();
    for index in 0..MAX_DRAFTS {
        save(index, Some(&draft)).unwrap();
    }
    assert!(save(MAX_DRAFTS, Some(&draft)).is_err());
    assert_eq!(database.source_draft_paths(&key).unwrap().len(), MAX_DRAFTS);
    let replacement = SourceDraft {
        text: String::new(),
        ..fixture()
    };
    save(0, Some(&replacement)).unwrap();
    let first = SourceDraftPath::parse("code/0.py").unwrap();
    assert_eq!(
        database.source_draft(&key, &first).unwrap(),
        Some(replacement)
    );
    save(1, None).unwrap();
    save(MAX_DRAFTS, Some(&draft)).unwrap();
    assert!(check_quota(1, MAX_PROJECT_BYTES - MAX_DRAFT_BYTES, MAX_DRAFT_BYTES).is_ok());
    assert!(check_quota(1, MAX_PROJECT_BYTES - MAX_DRAFT_BYTES + 1, MAX_DRAFT_BYTES).is_err());
    assert!(check_quota(0, 0, MAX_DRAFT_BYTES + 1).is_err());
}

#[test]
fn corrupt_snapshot_and_stale_delete_are_refused_without_loading_unrelated_text() {
    let (temp, root) = setup_project();
    let database = Database::open(temp.path().join("data/heron.db")).unwrap();
    let key = database.ensure_project(&root).unwrap().project_key;
    let path = SourceDraftPath::parse("code/main.py").unwrap();
    let draft = fixture();
    database
        .set_source_draft(&key, &path, Some(&draft), || Ok(()))
        .unwrap();
    let stale = || Err(WorkspaceError::Validation("stale".into()));
    assert!(database.set_source_draft(&key, &path, None, stale).is_err());
    let mut invalid = fixture();
    invalid.encoding = "invalid".into();
    assert!(database
        .set_source_draft(&key, &path, Some(&invalid), || Ok(()))
        .is_err());
    assert_eq!(database.source_draft(&key, &path).unwrap(), Some(draft));
    let connection = database.connect().unwrap();
    connection
        .execute(
            "UPDATE workspace_source_drafts SET base_hash = 'invalid'",
            [],
        )
        .unwrap();
    assert_eq!(database.source_draft_paths(&key).unwrap(), ["code/main.py"]);
    assert!(database.source_draft(&key, &path).is_err());
    connection
        .execute(
            "UPDATE workspace_source_drafts SET document_path = '../outside'",
            [],
        )
        .unwrap();
    assert!(database.source_draft_paths(&key).is_err());
}
