use heron_app::ProjectSession;
use heron_domain::links::{
    CodeAnchor, Link, PageArea, QuoteAnchor, Region, RegionKind, Review, Role, Source,
    TheoryAnchor, TheoryRange,
};
use heron_editor::EditorDocument;
use heron_pdf::PdfDocument;
use heron_store::{sha256_hex, MarginPosition};

use crate::fixture::{DIGEST, PAPER, SOURCE};

pub const REGION: &str = "reg_gpui_ddpm";
pub const LINK: &str = "lnk_gpui_ddpm";
pub const NOTE: &str = "理由：从末步反向采样。\n下一步：检查后验方差。";

fn algorithm(session: &ProjectSession) -> PageArea {
    let pdf = PdfDocument::open(session.root().join(PAPER)).unwrap();
    assert_eq!(pdf.page_count(), 25);
    let area = PageArea {
        page: 4,
        left: 500_539,
        top: 100_833,
        right: 831_715,
        bottom: 225_833,
        digest: DIGEST.into(),
    };
    let page = pdf.page_text(3).unwrap();
    let heading = page.locate("Algorithm 2 Sampling").expect("page 4 heading");
    assert!(heading.rects.iter().any(|rect| {
        let center = |start: f32, span: f32| ((start + span / 2.) * 1_000_000.) as u32;
        (area.left..area.right).contains(&center(rect.x, rect.width))
            && (area.top..area.bottom).contains(&center(rect.y, rect.height))
    }));
    area
}

pub fn connect(session: &mut ProjectSession) {
    let area = algorithm(session);
    let quote = QuoteAnchor {
        text: String::new(),
        prefix: String::new(),
        suffix: String::new(),
        ordinal: 1,
        hash: format!("sha256:{}", sha256_hex(&serde_json::to_vec(&area).unwrap())),
    };
    let region = Region {
        id: REGION.into(),
        parent_id: None,
        theory: TheoryRange {
            path: PAPER.into(),
            heading: Vec::new(),
            start: quote.clone(),
            end: quote.clone(),
            area: Some(area),
        },
        kind: RegionKind::Other,
        label: "第 4 页 · 第 194 行".into(),
        summary: String::new(),
        source: Source::User,
        review: Review::Confirmed,
        muted: false,
        color: Some(0),
        created_at: String::new(),
        updated_at: String::new(),
    };
    let editor = EditorDocument::open_project(session, SOURCE).unwrap();
    let snippet = editor.line_text(193).unwrap();
    assert_eq!(editor.line_text(217).unwrap(), snippet);
    assert_eq!(
        snippet.trim(),
        "i_0 = tf.constant(self.num_timesteps - 1, dtype=tf.int32)"
    );
    let mut link = Link {
        id: LINK.into(),
        region_id: Some(REGION.into()),
        role: Role::Implements,
        theory: TheoryAnchor {
            path: PAPER.into(),
            heading: Vec::new(),
            quote,
        },
        code: CodeAnchor {
            path: SOURCE.into(),
            start: 194,
            end: 194,
            start_column: None,
            end_column: None,
            symbol: None,
            language: None,
            hash: format!("sha256:{}", sha256_hex(snippet.trim().as_bytes())),
            snippet,
        },
        note: String::new(),
        source: Source::User,
        review: Review::Confirmed,
        muted: false,
        created_at: String::new(),
        updated_at: String::new(),
    };
    let mut plan = session
        .plan_region_link(region, link.clone(), editor.file_hash())
        .unwrap();
    plan.verify().unwrap();
    session.commit_block_edit(plan).unwrap();
    link.note = NOTE.into();
    session.upsert_link(link).unwrap();
    session
        .upsert_margin_position(MarginPosition {
            document_path: PAPER.into(),
            note_key: format!("pdf-link-note:{LINK}"),
            page: 4,
            x: 300_000,
            y: 11_667,
            width: 450_000,
            height: None,
            inline: true,
            updated_at: 0,
        })
        .unwrap();
    assert_eq!(session.state().registry_revision, 4);
    session.save_reading_position(PAPER, 1, Some(4)).unwrap();
    session
        .save_reading_selection(Some(PAPER), Some(REGION), Some(LINK))
        .unwrap();
}
