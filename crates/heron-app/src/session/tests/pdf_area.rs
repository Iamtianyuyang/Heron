use super::*;
use heron_domain::links::PageArea;
use heron_domain::Failure;
use heron_store::sha256_hex;

mod blocks;
mod write;

const PAPER: &str = "papers/flash-attention.pdf";
const BYTES: &[u8] = b"%PDF-1.4\n";

fn setup() -> (tempfile::TempDir, ProjectSession) {
    let (temp, root, data) = setup_project();
    fs::create_dir(root.join("papers")).unwrap();
    fs::write(root.join(PAPER), BYTES).unwrap();
    (temp, open_project(&root, &data).unwrap())
}

fn area(start: u32, end: u32) -> PageArea {
    PageArea {
        page: 4,
        left: start,
        top: start,
        right: end,
        bottom: end,
        digest: sha256_hex(BYTES),
    }
}

fn drawing(name: &str, rect: PageArea) -> (Region, Link) {
    let (mut region, mut link) = region_link::pair(name, &format!("link_{name}"));
    region.theory.start.text.clear();
    region.theory.start.hash =
        format!("sha256:{}", sha256_hex(&serde_json::to_vec(&rect).unwrap()));
    region.theory.end = region.theory.start.clone();
    region.theory.area = Some(rect);
    link.theory.quote = region.theory.start.clone();
    (region, link)
}

fn add(session: &mut ProjectSession, name: &str, start: u32, end: u32) {
    let (region, link) = drawing(name, area(start, end));
    session.create_region_link(region, link).unwrap();
}

fn get<'a>(session: &'a ProjectSession, name: &str) -> &'a Region {
    session
        .registry()
        .file
        .regions
        .iter()
        .find(|region| region.id == name)
        .unwrap()
}

#[test]
fn pdf_area_uses_smallest_parent_and_adopts_only_siblings_in_one_group() {
    let (_temp, mut session) = setup();
    add(&mut session, "outer", 10, 900);
    add(&mut session, "small", 100, 400);
    add(&mut session, "detail", 150, 180);
    add(&mut session, "cross", 300, 850);
    assert_eq!(get(&session, "detail").parent_id.as_deref(), Some("small"));
    let previous = session.registry().clone();
    add(&mut session, "middle", 50, 600);
    assert_eq!(get(&session, "middle").parent_id.as_deref(), Some("outer"));
    assert_eq!(get(&session, "small").parent_id.as_deref(), Some("middle"));
    assert_eq!(get(&session, "detail").parent_id.as_deref(), Some("small"));
    assert_eq!(get(&session, "cross").parent_id.as_deref(), Some("outer"));
    assert_ne!(get(&session, "middle").color, get(&session, "small").color);
    assert_ne!(get(&session, "middle").color, get(&session, "outer").color);
    let saved = session.registry().clone();
    saved.file.validate().unwrap();
    assert_eq!(
        saved.state.registry_revision,
        previous.state.registry_revision + 1
    );
    assert_eq!(session.undo_with_history().unwrap().entities.len(), 3);
    assert_eq!(session.registry().file, previous.file);
    session.redo().unwrap();
    assert_eq!(session.registry().file, saved.file);
    let (mut explicit, link) = drawing("explicit", area(160, 170));
    explicit.parent_id = Some("outer".into());
    session.create_region_link(explicit, link).unwrap();
    assert_eq!(
        get(&session, "explicit").parent_id.as_deref(),
        Some("outer")
    );
}

#[test]
fn pdf_area_rejects_equal_partial_cross_document_and_cross_revision_nesting() {
    let (_temp, mut session) = setup();
    for id in ["page", "paper", "digest", "imported"] {
        let (mut region, mut link) = drawing(id, area(120, 180));
        match id {
            "page" => region.theory.area.as_mut().unwrap().page = 2,
            "paper" => {
                region.theory.path = "papers/other.pdf".into();
                link.theory.path = region.theory.path.clone();
            }
            "digest" => region.theory.area.as_mut().unwrap().digest = "b".repeat(64),
            _ => region.source = Source::Import,
        }
        session.create_region_link(region, link).unwrap();
    }
    add(&mut session, "outer", 100, 200);
    add(&mut session, "same", 100, 200);
    add(&mut session, "cross", 180, 300);
    assert!(session
        .registry()
        .file
        .regions
        .iter()
        .all(|region| region.parent_id.is_none()));
    let (mut bad, link) = drawing("bad", area(190, 290));
    bad.parent_id = Some("outer".into());
    assert!(session.create_region_link(bad, link).is_err());
}

#[test]
fn pdf_area_moves_subtree_with_all_quotes_notes_and_one_undo_after_reopen() {
    let (_temp, mut session) = setup();
    let yaml = fs::read(session.root().join(LINKS_PATH)).unwrap();
    add(&mut session, "root", 10, 900);
    add(&mut session, "child", 100, 500);
    add(&mut session, "leaf", 200, 220);
    let mut other = session
        .registry()
        .file
        .links
        .iter()
        .find(|link| link.id == "link_child")
        .unwrap()
        .clone();
    other.id = "second_child".into();
    other.code.start = 310;
    other.code.end = 310;
    session.upsert_link(other).unwrap();
    session
        .upsert_margin_position(margin_position(
            PAPER,
            "link:link_child",
            4,
            300,
            200,
            90_000,
            false,
        ))
        .unwrap();
    let positions = session.margin_positions().to_owned();
    let previous = session.registry().clone();
    let mut plan = session.begin_pdf_area_edit("root", &area(10, 900)).unwrap();
    let moved = area(0, 890);
    let preview = plan.preview(&moved).unwrap();
    assert_eq!(preview["leaf"], area(190, 210));
    assert_eq!(preview["child"], area(90, 490));
    assert_eq!(session.registry(), &previous);
    plan.verify_pdf().unwrap();
    session.commit_pdf_area_edit(&plan, &moved).unwrap();
    let saved = session.registry().clone();
    assert_eq!(
        saved.state.registry_revision,
        previous.state.registry_revision + 1
    );
    for (link, old) in saved.file.links.iter().zip(&previous.file.links) {
        let id = link.region_id.as_ref().unwrap();
        let (expected, _) = drawing(id, preview[id].clone());
        let mut original = old.clone();
        original.theory.quote = expected.theory.start;
        assert_eq!(*link, original);
        assert_eq!(get(&session, id).theory.start, link.theory.quote);
        assert_eq!(get(&session, id).theory.end, link.theory.quote);
    }
    assert!(session.commit_pdf_area_edit(&plan, &moved).is_err());
    session.close().unwrap();
    let mut reopened = open_project(session.root(), session.data_dir()).unwrap();
    assert_eq!(reopened.registry(), &saved);
    assert!(reopened.commit_pdf_area_edit(&plan, &moved).is_err());
    let undo = reopened.undo_with_history().unwrap();
    assert_eq!(undo.label, "edit_pdf_area");
    assert_eq!(undo.entities.len(), 7);
    assert_eq!(reopened.registry().file, previous.file);
    reopened.redo().unwrap();
    assert_eq!(reopened.registry().file, saved.file);
    assert_eq!(reopened.margin_positions(), positions);
    assert_eq!(fs::read(reopened.root().join(LINKS_PATH)).unwrap(), yaml);
}

#[test]
fn pdf_area_resize_checks_page_parent_children_and_stale_pdf() {
    let (_temp, mut session) = setup();
    add(&mut session, "outer", 10, 900);
    add(&mut session, "inner", 100, 500);
    add(&mut session, "leaf", 200, 220);
    assert!(session
        .begin_pdf_area_edit("inner", &area(100, 499))
        .is_err());
    let mut plan = session
        .begin_pdf_area_edit("inner", &area(100, 500))
        .unwrap();
    assert_eq!(plan.parent_area(), Some(&area(10, 900)));
    assert_eq!(plan.children().collect::<Vec<_>>(), [&area(200, 220)]);
    for bad in [
        area(0, 400),
        area(201, 500),
        area(100, 100),
        area(0, 1_000_001),
        area(10, 900),
        PageArea {
            page: 2,
            ..area(100, 550)
        },
        PageArea {
            digest: "a".repeat(64),
            ..area(100, 550)
        },
    ] {
        assert!(plan.preview(&bad).is_err());
        assert!(session.commit_pdf_area_edit(&plan, &bad).is_err());
    }
    let original = session.registry().clone();
    session
        .commit_pdf_area_edit(&plan, &area(100, 500))
        .unwrap();
    assert_eq!(session.registry(), &original);
    assert_eq!(plan.preview(&area(100, 550)).unwrap().len(), 1);
    session
        .commit_pdf_area_edit(&plan, &area(100, 550))
        .unwrap();
    assert_eq!(get(&session, "leaf").theory.area, Some(area(200, 220)));
    plan = session
        .begin_pdf_area_edit("inner", &area(100, 550))
        .unwrap();
    plan.verify_pdf().unwrap();
    fs::write(session.root().join(PAPER), b"different PDF").unwrap();
    assert!(session
        .commit_pdf_area_edit(&plan, &area(100, 500))
        .is_err());
    assert!(plan.verify_pdf().is_err());
    assert!(session
        .commit_pdf_area_edit(&plan, &area(100, 500))
        .is_err());
}

#[test]
fn pdf_area_protects_text_and_rolls_back_when_last_link_has_an_independent_quote() {
    let (_temp, mut session) = setup();
    let (mut child, link) = region_link::pair("text", "link_text");
    child.theory.area = Some(area(200, 220));
    session.create_region_link(child, link).unwrap();
    add(&mut session, "root", 100, 500);
    let original = session.registry().clone();
    let plan = session
        .begin_pdf_area_edit("root", &area(100, 500))
        .unwrap();
    let next = area(110, 510);
    assert!(session.commit_pdf_area_edit(&plan, &next).is_err());
    assert!(session
        .commit_pdf_area_edit_with_text(&plan, &next, |_| Some(" ".into()))
        .is_err());
    assert_eq!(session.registry(), &original);
    session
        .commit_pdf_area_edit_with_text(&plan, &next, |rect| {
            assert_eq!(rect, &area(210, 230));
            Some(format!("采样{}结束", "x".repeat(60)))
        })
        .unwrap();
    let text = &get(&session, "text").theory;
    assert!(text.start.text.starts_with("采样"));
    assert!(text.end.text.ends_with("结束"));
    assert_ne!(text.start.hash, text.end.hash);
    let mut link = session
        .registry()
        .file
        .links
        .iter()
        .find(|link| link.id == "link_text")
        .unwrap()
        .clone();
    assert_eq!(link.theory.quote, text.start);
    link.theory.quote.text = "independent".into();
    session.upsert_link(link).unwrap();
    let saved = session.registry().clone();
    let plan = session.begin_pdf_area_edit("root", &next).unwrap();
    assert!(session
        .commit_pdf_area_edit_with_text(&plan, &area(100, 500), |_| Some("采样".into()))
        .is_err());
    session.reload().unwrap();
    assert_eq!(session.registry(), &saved);
}

#[test]
fn pdf_area_stale_revision_rejects_entire_tree() {
    let (_temp, mut session) = setup();
    add(&mut session, "outer", 10, 900);
    add(&mut session, "inner", 100, 500);
    let plan = session
        .begin_pdf_area_edit("outer", &area(10, 900))
        .unwrap();
    let previous = session.registry().clone();
    let mut updated = get(&session, "inner").clone();
    updated.summary = "并发更新".into();
    Database::open(session.data_dir().join("heron.db"))
        .unwrap()
        .upsert_region(
            session.project_key(),
            previous.state.registry_revision,
            &updated,
        )
        .unwrap();
    assert!(matches!(
        session.commit_pdf_area_edit(&plan, &area(0, 890)),
        Err(AppError::Workspace(Failure::StaleRevision { .. }))
    ));
    assert_eq!(session.registry(), &previous);
    session.reload().unwrap();
    assert_eq!(get(&session, "inner"), &updated);
    assert_eq!(get(&session, "outer").theory.area, Some(area(10, 900)));
}
