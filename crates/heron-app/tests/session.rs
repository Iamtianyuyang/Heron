use std::fs;
use std::path::{Path, PathBuf};

use heron_app::{list_directory, open_project, read_text_file, AppError};
use heron_domain::links::{CodeBlock, Link, LinksFile, LINKS_PATH};
use heron_domain::links_yaml;
use tempfile::tempdir;

fn legacy_contract_file() -> LinksFile {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../frontend/src/lib/__tests__/fixtures/theory-links.contract.json");
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    serde_json::from_value(value["file"].clone()).unwrap()
}

fn setup_project() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let temp = tempdir().unwrap();
    let project = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(project.join("theory")).unwrap();
    fs::create_dir_all(project.join("src")).unwrap();
    fs::create_dir_all(project.join("papers")).unwrap();
    fs::write(project.join("theory/ddpm.md"), "# DDPM\n\npredict noise\n").unwrap();
    fs::write(
        project.join("src/train.py"),
        "def train():\n    return model(x, t)\n",
    )
    .unwrap();
    fs::write(project.join("papers/ddpm.pdf"), b"%PDF-1.4\n% fixture\n").unwrap();
    let file = legacy_contract_file();
    fs::write(project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    (temp, project, data)
}

#[test]
fn opens_legacy_project_imports_registry_and_releases_lock() {
    let (_temp, project, data) = setup_project();
    let mut session = open_project(&project, &data).unwrap();
    assert!(session.state().loaded);
    assert_eq!(session.registry().file.regions.len(), 1);
    assert_eq!(session.registry().file.links.len(), 1);
    assert!(session.root().join(".heron.lock").exists());
    assert!(matches!(
        open_project(&project, &data),
        Err(AppError::Locked(_))
    ));
    let generation = session.generation();
    session.close().unwrap();
    assert!(!project.join(".heron.lock").exists());

    let mut reopened = open_project(&project, &data).unwrap();
    assert!(reopened.generation() > generation);
    assert!(matches!(
        reopened.accept_generation(generation),
        Err(AppError::StaleGeneration { .. })
    ));
    assert_eq!(reopened.registry().file, legacy_contract_file());
    reopened.close().unwrap();
}

#[test]
fn open_failure_on_corrupt_registry_releases_lock() {
    let (_temp, project, data) = setup_project();
    fs::write(project.join(LINKS_PATH), "schema: 99\nregions: []\n").unwrap();
    let error = open_project(&project, &data).err().unwrap();
    assert!(matches!(error, AppError::Workspace(_)));
    assert!(!project.join(".heron.lock").exists());
    fs::write(
        project.join(LINKS_PATH),
        links_yaml(&legacy_contract_file()).unwrap(),
    )
    .unwrap();
    open_project(&project, &data).unwrap().close().unwrap();
}

#[test]
fn session_owns_agent_recovery_and_close_protection() {
    let (_temp, project, data) = setup_project();
    let mut session = open_project(&project, &data).unwrap();
    let project_key = session.project_key().to_string();
    assert_eq!(session.agent_context().generation(), session.generation());

    let database = heron_store::Database::open(data.join("heron.db")).unwrap();
    database
        .create_agent_run(
            &project_key,
            &heron_store::NewAgentRun {
                id: "session-active".to_string(),
                runtime: "acp".to_string(),
                permission_policy: heron_store::AgentPermissionPolicy::Ask,
                prompt: "still active in database".to_string(),
            },
        )
        .unwrap();
    database
        .mark_agent_run_running(&project_key, "session-active")
        .unwrap();
    assert!(session.close().is_err());
    assert!(session.agent_context().ensure_can_close().is_err());
    assert_eq!(
        session.agent_context().recover_interrupted_runs().unwrap(),
        vec!["session-active".to_string()]
    );
    let detail = session
        .agent_context()
        .run_detail("session-active")
        .unwrap()
        .unwrap();
    assert_eq!(detail.run.status, heron_store::AgentRunStatus::Interrupted);
    assert_eq!(
        session.recovered_agent_runs(),
        vec!["session-active".to_string()]
    );
    let error = session.close().unwrap_err().to_string();
    assert!(error.contains("清理尚未确认"), "{error}");
    session
        .agent_context()
        .acknowledge_cleanup("session-active")
        .unwrap();
    drop(database);
    session.close().unwrap();

    let database = heron_store::Database::open(data.join("heron.db")).unwrap();
    database
        .create_agent_run(
            &project_key,
            &heron_store::NewAgentRun {
                id: "startup-crash".to_string(),
                runtime: "acp".to_string(),
                permission_policy: heron_store::AgentPermissionPolicy::Ask,
                prompt: "left active before restart".to_string(),
            },
        )
        .unwrap();
    database
        .mark_agent_run_running(&project_key, "startup-crash")
        .unwrap();
    drop(database);

    let mut reopened = open_project(&project, &data).unwrap();
    assert_eq!(
        reopened.recovered_agent_runs(),
        vec!["startup-crash".to_string()]
    );
    let detail = reopened
        .agent_context()
        .run_detail("startup-crash")
        .unwrap()
        .unwrap();
    assert_eq!(detail.run.status, heron_store::AgentRunStatus::Interrupted);
    assert!(reopened.close().is_err());
    reopened
        .agent_context()
        .acknowledge_cleanup("startup-crash")
        .unwrap();
    reopened.close().unwrap();
}

#[test]
fn sqlite_is_authoritative_and_export_matches_legacy_yaml_baseline() {
    let (_temp, project, data) = setup_project();
    let mut session = open_project(&project, &data).unwrap();
    let loaded = session.registry().file.clone();
    assert_eq!(loaded, legacy_contract_file());

    let original_label = loaded.regions[0].label.clone();
    let mut region = loaded.regions[0].clone();
    region.label = "SQLite 中的更新".to_string();
    let revision = session.state().registry_revision;
    session.upsert_region(region).unwrap();
    assert_eq!(session.state().registry_revision, revision + 1);
    assert!(matches!(
        session.undo(),
        Ok(state) if state.registry_revision == revision + 2
    ));
    assert_eq!(session.registry().file.regions[0].label, original_label);
    session.redo().unwrap();
    assert_eq!(session.registry().file.regions[0].label, "SQLite 中的更新");
    session.close().unwrap();

    // Reopening reads the edited registry from SQLite, and export reproduces
    // the legacy canonical YAML for the same snapshot.
    let mut reopened = open_project(&project, &data).unwrap();
    assert_eq!(reopened.registry().file.regions[0].label, "SQLite 中的更新");
    let baseline = links_yaml(&reopened.registry().file).unwrap();
    let exported = reopened.export_yaml().unwrap();
    assert_eq!(fs::read_to_string(&exported.path).unwrap(), baseline);
    assert_eq!(
        exported.hash,
        exported.state.last_export_hash.clone().unwrap()
    );
    reopened.close().unwrap();

    // SQLite remains the source of truth if the legacy file is later removed,
    // and export reports the external removal instead of recreating it.
    fs::remove_file(project.join(LINKS_PATH)).unwrap();
    let mut reopened = open_project(&project, &data).unwrap();
    assert_eq!(reopened.registry().file.regions[0].label, "SQLite 中的更新");
    let error = reopened.export_yaml().unwrap_err();
    match error {
        AppError::Workspace(heron_store::WorkspaceError::Conflict(conflict)) => {
            assert_eq!(conflict.code, "file-removed");
        }
        other => panic!("expected file-removed conflict, got {other:?}"),
    }
    reopened.close().unwrap();
}

#[test]
fn external_edit_blocks_export_until_explicit_reimport() {
    let (_temp, project, data) = setup_project();
    let mut session = open_project(&project, &data).unwrap();
    let mut external = legacy_contract_file();
    external.regions[0].label = "外部程序修改".to_string();
    let external_yaml = links_yaml(&external).unwrap();
    fs::write(project.join(LINKS_PATH), &external_yaml).unwrap();
    let error = session.export_yaml().unwrap_err();
    match error {
        AppError::Workspace(heron_store::WorkspaceError::Conflict(conflict)) => {
            assert_eq!(conflict.code, "file-changed");
        }
        other => panic!("expected file-changed conflict, got {other:?}"),
    }
    assert_eq!(
        fs::read_to_string(project.join(LINKS_PATH)).unwrap(),
        external_yaml
    );
    let revision = session.state().registry_revision;
    let imported = session.import_yaml().unwrap();
    assert_eq!(imported.state.registry_revision, revision + 1);
    assert_eq!(session.registry().file.regions[0].label, "外部程序修改");
    session.close().unwrap();
}

#[test]
fn mutations_of_code_blocks_links_and_evidence_round_trip() {
    let (_temp, project, data) = setup_project();
    let mut session = open_project(&project, &data).unwrap();
    let file = legacy_contract_file();
    let block = CodeBlock {
        id: "blk_new".to_string(),
        color: 2,
        code: file.links[0].code.clone(),
    };
    session.upsert_code_block(block.clone()).unwrap();
    let mut duplicate = file.links[0].clone();
    duplicate.id = "lnk_duplicate".to_string();
    let must_fail = session.upsert_link(duplicate).err().unwrap();
    assert!(matches!(
        must_fail,
        AppError::Workspace(heron_store::WorkspaceError::Validation(_))
    ));
    let link = Link {
        id: "lnk_added".to_string(),
        region_id: Some(file.regions[0].id.clone()),
        role: heron_domain::Role::Validates,
        theory: file.links[0].theory.clone(),
        code: file.links[0].code.clone(),
        note: "新批注".to_string(),
        source: heron_domain::Source::User,
        review: heron_domain::Review::Confirmed,
        muted: false,
        created_at: String::new(),
        updated_at: String::new(),
    };
    session.upsert_link(link.clone()).unwrap();
    let mut evidence = file.evidence[0].clone();
    evidence.id = "ev_new".to_string();
    evidence.link_id = Some(link.id.clone());
    session.upsert_evidence(evidence.clone()).unwrap();
    let before_close = session.registry().file.clone();
    session.export_yaml().unwrap();
    session.close().unwrap();

    let mut reopened = open_project(&project, &data).unwrap();
    assert_eq!(reopened.registry().file, before_close);
    assert!(reopened
        .registry()
        .file
        .code_blocks
        .iter()
        .any(|item| item.id == block.id));
    reopened.close().unwrap();
}

#[test]
fn file_tree_and_bounded_text_reads_encode_legacy_edge_cases() {
    let (_temp, project, data) = setup_project();
    fs::create_dir_all(project.join(".git")).unwrap();
    fs::write(project.join(".git/config"), "[core]\n").unwrap();
    fs::write(project.join(".hidden"), "hidden").unwrap();
    fs::write(project.join("Makefile"), "all:\n").unwrap();
    fs::write(
        project.join("gbk.txt"),
        encoding_rs::GBK.encode("中文测试").0,
    )
    .unwrap();
    let mut utf16 = vec![0xFF, 0xFE];
    for unit in "UTF16 文本".encode_utf16() {
        utf16.extend_from_slice(&unit.to_le_bytes());
    }
    fs::write(project.join("utf16.txt"), utf16).unwrap();
    fs::write(project.join("image.png"), [0x89, b'P', b'N', b'G', 0, 0, 0]).unwrap();
    fs::write(project.join("large.txt"), vec![b'a'; 16 * 1024 * 1024 + 1]).unwrap();

    let listing = list_directory(&project, "").unwrap();
    assert!(!listing.truncated);
    assert!(listing.entries.iter().any(|entry| entry.name == ".hidden"));
    assert!(listing.entries.iter().any(|entry| entry.name == "Makefile"));
    assert!(listing
        .entries
        .iter()
        .all(|entry| entry.name != ".git" && entry.name != ".heron.lock"));
    let theory = list_directory(&project, "theory").unwrap();
    assert!(theory
        .entries
        .iter()
        .any(|entry| entry.name == "links.yaml"));

    let gbk = read_text_file(&project, "gbk.txt").unwrap();
    assert_eq!(gbk.text, "中文测试");
    assert_eq!(gbk.encoding, "gbk");
    let utf16 = read_text_file(&project, "utf16.txt").unwrap();
    assert_eq!(utf16.text, "UTF16 文本");
    assert_eq!(utf16.encoding, "utf-16le");
    assert!(matches!(
        read_text_file(&project, "image.png"),
        Err(AppError::Validation(_))
    ));
    assert!(matches!(
        read_text_file(&project, "large.txt"),
        Err(AppError::Validation(_))
    ));
    assert!(matches!(
        read_text_file(&project, "../escape.txt"),
        Err(AppError::Validation(_))
    ));

    let mut session = open_project(&project, &data).unwrap();
    assert!(session.read_text_file("src/train.py").is_ok());
    session.close().unwrap();
}
