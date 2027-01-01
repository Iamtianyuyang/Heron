//! `workspace.rs` 的测试：按主题分文件，全部只经过 `ProjectSession` 这类公开入口验证。
mod blocks;
mod history;
mod pdf_area;
mod ports;
mod preferences;

use super::*;
use rusqlite::Connection;
use tempfile::tempdir;

const AREA_DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn quote(text: &str, hash: &str) -> QuoteAnchor {
    QuoteAnchor {
        text: text.to_string(),
        prefix: String::new(),
        suffix: String::new(),
        ordinal: 1,
        hash: format!("sha256:{hash}"),
    }
}

fn sample_file() -> LinksFile {
    LinksFile {
        schema: DRAWING_SCHEMA,
        regions: vec![
            Region {
                id: "reg_parent".to_string(),
                parent_id: None,
                theory: TheoryRange {
                    path: "papers/ddpm.pdf".to_string(),
                    heading: Vec::new(),
                    start: quote("predict", "aaaa"),
                    end: quote("noise", "bbbb"),
                    area: Some(PageArea {
                        page: 1,
                        left: 100_000,
                        top: 100_000,
                        right: 500_000,
                        bottom: 500_000,
                        digest: AREA_DIGEST.to_string(),
                    }),
                },
                kind: RegionKind::Objective,
                label: "预测噪声".to_string(),
                summary: "目标区域".to_string(),
                source: Source::Agent,
                review: Review::Confirmed,
                muted: false,
                color: Some(2),
                created_at: "t1".to_string(),
                updated_at: "t2".to_string(),
            },
            Region {
                id: "reg_child".to_string(),
                parent_id: Some("reg_parent".to_string()),
                theory: TheoryRange {
                    path: "theory/ddpm.md".to_string(),
                    heading: vec!["Training".to_string()],
                    start: quote("loss", "cccc"),
                    end: quote("gradient", "dddd"),
                    area: None,
                },
                kind: RegionKind::Derivation,
                label: "损失推导".to_string(),
                summary: String::new(),
                source: Source::User,
                review: Review::Draft,
                muted: true,
                color: None,
                created_at: "t3".to_string(),
                updated_at: "t4".to_string(),
            },
        ],
        code_blocks: vec![CodeBlock {
            id: "blk_forward".to_string(),
            color: 1,
            code: CodeAnchor {
                path: "src/train.py".to_string(),
                symbol: Some("forward".to_string()),
                language: Some("python".to_string()),
                start: 10,
                end: 12,
                start_column: Some(5),
                end_column: Some(15),
                snippet: "model(x, t)".to_string(),
                hash: "sha256:eeee".to_string(),
            },
        }],
        links: vec![Link {
            id: "lnk_noise".to_string(),
            region_id: Some("reg_child".to_string()),
            role: Role::Implements,
            theory: TheoryAnchor {
                path: "theory/ddpm.md".to_string(),
                heading: vec!["Training".to_string()],
                quote: quote("predict noise", "ffff"),
            },
            code: CodeAnchor {
                path: "src/train.py".to_string(),
                symbol: None,
                language: Some("python".to_string()),
                start: 10,
                end: 10,
                start_column: Some(5),
                end_column: Some(15),
                snippet: "model(x,t)".to_string(),
                hash: "sha256:1111".to_string(),
            },
            note: "训练目标".to_string(),
            source: Source::User,
            review: Review::Confirmed,
            muted: false,
            created_at: "t5".to_string(),
            updated_at: "t6".to_string(),
        }],
        evidence: vec![Evidence {
            id: "ev_loss".to_string(),
            link_id: Some("lnk_noise".to_string()),
            region_id: Some("reg_parent".to_string()),
            path: "experiments/loss.json".to_string(),
            note: "loss".to_string(),
            created_at: "t7".to_string(),
        }],
        frame_ports: Vec::new(),
        port_bindings: Vec::new(),
        frame_links: Vec::new(),
    }
}

fn canonical(mut file: LinksFile) -> LinksFile {
    file.sort();
    file
}

pub(super) fn setup_project() -> (tempfile::TempDir, PathBuf) {
    let temp = tempdir().unwrap();
    let project = temp.path().join("project");
    fs::create_dir_all(project.join("theory")).unwrap();
    (temp, project)
}

fn margin_position(
    document_path: &str,
    note_key: &str,
    page: u32,
    x: i32,
    y: i32,
    width: i32,
    inline: bool,
) -> MarginPosition {
    MarginPosition {
        document_path: document_path.to_string(),
        note_key: note_key.to_string(),
        page,
        x,
        y,
        width,
        height: Some(300_000),
        inline,
        updated_at: 0,
    }
}

fn assert_sqlite_integrity(database: &Database) {
    let connection = database.connect().unwrap();
    let integrity: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    let mut statement = connection.prepare("PRAGMA foreign_key_check").unwrap();
    let violations = statement
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(
        violations.is_empty(),
        "foreign key violations: {violations:?}"
    );
}

mod import;
mod margin;
mod positions;
mod region;
