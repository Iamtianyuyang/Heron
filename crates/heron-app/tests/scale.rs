use std::cmp::Ordering;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use heron_app::{open_project, ProjectSession};
use heron_domain::links::{
    compare_links, CodeAnchor, Link, LinksFile, QuoteAnchor, Review, Role, Source, TheoryAnchor,
};
use heron_store::Database;
use serde_json::json;
use tempfile::tempdir;

fn scale_link(index: usize) -> Link {
    Link {
        id: format!("link_{index:06}"),
        region_id: None,
        role: Role::Implements,
        theory: TheoryAnchor {
            path: "theory/scale.md".to_string(),
            heading: vec!["Scale".to_string()],
            quote: QuoteAnchor {
                text: format!("quote {index:06}"),
                prefix: String::new(),
                suffix: String::new(),
                ordinal: 1,
                hash: format!("sha256:quote-{index:06}"),
            },
        },
        code: CodeAnchor {
            path: "src/scale.rs".to_string(),
            symbol: Some("scale".to_string()),
            language: Some("rust".to_string()),
            start: index as u32 + 1,
            end: index as u32 + 1,
            start_column: None,
            end_column: None,
            snippet: format!("let value_{index:06} = {index};"),
            hash: format!("sha256:code-{index:06}"),
        },
        note: String::new(),
        source: Source::User,
        review: Review::Confirmed,
        muted: false,
        created_at: String::new(),
        updated_at: String::new(),
    }
}

fn scale_file(count: usize) -> LinksFile {
    let mut file = LinksFile {
        links: (0..count).map(scale_link).collect(),
        ..LinksFile::default()
    };
    file.sort();
    file
}

fn seed_project(root: &Path, data: &Path, count: usize) {
    fs::create_dir_all(root.join("theory")).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(data).unwrap();
    let database = Database::open(data.join("heron.db")).unwrap();
    let state = database.ensure_project(root).unwrap();
    database
        .initialize_registry(&state.project_key, &scale_file(count))
        .unwrap();
}

fn assert_canonical_order(session: &ProjectSession) {
    assert!(session
        .registry()
        .file
        .links
        .windows(2)
        .all(|pair| compare_links(&pair[0], &pair[1]) != Ordering::Greater));
}

#[test]
fn incremental_link_updates_preserve_canonical_order() {
    let temp = tempdir().unwrap();
    let root = temp.path().join("project");
    let data = temp.path().join("data");
    seed_project(&root, &data, 128);
    let mut session = open_project(&root, &data).unwrap();
    let id = "link_000064".to_string();
    let mut link = session
        .registry()
        .file
        .links
        .iter()
        .find(|link| link.id == id)
        .unwrap()
        .clone();
    link.theory.path = "theory/zz-last.md".to_string();
    link.code.path = "src/zz-last.rs".to_string();
    session.upsert_link(link).unwrap();
    assert_canonical_order(&session);
    assert_eq!(session.registry().file.links.last().unwrap().id, id);

    let mut link = session
        .registry()
        .file
        .links
        .iter()
        .find(|link| link.id == id)
        .unwrap()
        .clone();
    link.theory.path = "theory/aa-first.md".to_string();
    link.code.path = "src/aa-first.rs".to_string();
    session.upsert_link(link).unwrap();
    assert_canonical_order(&session);
    assert_eq!(session.registry().file.links.first().unwrap().id, id);
    session.close().unwrap();

    let database = Database::open(data.join("heron.db")).unwrap();
    let state = database.project_state_by_root(&root).unwrap().unwrap();
    let persisted = database.load_registry(&state.project_key).unwrap();
    let stored = persisted
        .file
        .links
        .iter()
        .find(|link| link.id == id)
        .unwrap();
    assert_eq!(stored.theory.path, "theory/aa-first.md");
    assert_eq!(stored.code.path, "src/aa-first.rs");
}

#[test]
#[ignore = "release-mode scale probe; set HERON_SCALE_REPORT to write JSON"]
fn incremental_edit_scale_probe() {
    let temp = tempdir().unwrap();
    let mut reports = Vec::new();
    for count in [1_000usize, 5_000, 20_000, 50_000] {
        let root = temp.path().join(format!("project-{count}"));
        let data = temp.path().join(format!("data-{count}"));
        seed_project(&root, &data, count);
        let open_started = Instant::now();
        let mut session = open_project(&root, &data).unwrap();
        let open_elapsed = open_started.elapsed();
        let mut samples = Vec::new();
        for iteration in 0..32usize {
            let index = (iteration * 7919) % count;
            let id = format!("link_{index:06}");
            let mut link = session
                .registry()
                .file
                .links
                .iter()
                .find(|link| link.id == id)
                .unwrap()
                .clone();
            link.note = format!("edit {iteration}");
            link.theory.path = if iteration % 2 == 0 {
                "theory/zz-scale.md".to_string()
            } else {
                "theory/aa-scale.md".to_string()
            };
            let started = Instant::now();
            session.upsert_link(link).unwrap();
            samples.push(started.elapsed());
            assert_canonical_order(&session);
        }
        assert!(!root.join("theory/links.yaml").exists());
        session.close().unwrap();
        reports.push(scale_report(count, open_elapsed, samples));
    }
    let report = serde_json::to_vec_pretty(&json!({ "runs": reports })).unwrap();
    println!("{}", String::from_utf8_lossy(&report));
    if let Some(path) = std::env::var_os("HERON_SCALE_REPORT") {
        let path = Path::new(&path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, report).unwrap();
    }
}

fn scale_report(count: usize, open: Duration, mut samples: Vec<Duration>) -> serde_json::Value {
    samples.sort_unstable();
    let total = samples.iter().map(Duration::as_secs_f64).sum::<f64>();
    let p95_index = (samples.len() * 95).div_ceil(100) - 1;
    let p95 = samples[p95_index].as_secs_f64() * 1_000.0;
    if std::env::var_os("HERON_PERF_GATE").is_some() {
        assert!(p95 < 16.7, "{count} links: mutation p95 was {p95:.3} ms");
    }
    json!({
        "links": count,
        "samples": samples.len(),
        "open_ms": open.as_secs_f64() * 1_000.0,
        "mean_ms": total * 1_000.0 / samples.len() as f64,
        "p95_ms": p95,
        "max_ms": samples.last().unwrap().as_secs_f64() * 1_000.0,
    })
}
