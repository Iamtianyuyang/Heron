use super::*;
use heron_domain::links::{links_yaml, parse_links, FrameEndpoint, FrameLink, FrameSide, PageArea};
use heron_store::sha256_hex;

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

fn add(session: &mut ProjectSession, name: &str, start: u32, end: u32) {
    let (mut region, mut link) = region_link::pair(name, &format!("link_{name}"));
    region.theory.start.text.clear();
    region.theory.start.hash = format!(
        "sha256:{}",
        sha256_hex(&serde_json::to_vec(&area(start, end)).unwrap())
    );
    region.theory.end = region.theory.start.clone();
    region.theory.area = Some(area(start, end));
    link.theory.quote = region.theory.start.clone();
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
fn nested_frames_and_frame_links_round_trip_yaml_sqlite_and_undo() {
    let (_temp, mut session) = setup();
    add(&mut session, "outer", 10, 900);
    add(&mut session, "child", 100, 500);
    add(&mut session, "leaf", 200, 220);
    assert_eq!(get(&session, "outer").parent_id, None);
    assert_eq!(get(&session, "child").parent_id.as_deref(), Some("outer"));
    assert_eq!(get(&session, "leaf").parent_id.as_deref(), Some("child"));

    let child_endpoint = FrameEndpoint::Region("child".into());
    let port = session
        .add_frame_port(child_endpoint.clone(), FrameSide::Top, 250)
        .unwrap()
        .port;
    let link = FrameLink {
        id: "flk_gpui".into(),
        from_region_id: "outer".into(),
        to_region_id: "child".into(),
        from_port: None,
        to_port: Some(port.id.clone()),
        color: Some(2),
        created_at: "t1".into(),
        updated_at: "t2".into(),
    };
    let revision = session.state().registry_revision;
    session.upsert_frame_link(link.clone()).unwrap();
    assert_eq!(session.state().registry_revision, revision + 1);
    assert_eq!(session.registry().file.frame_links, vec![link.clone()]);
    session.registry().file.validate().unwrap();

    let duplicate = FrameLink {
        id: "flk_dup".into(),
        from_region_id: "child".into(),
        to_region_id: "outer".into(),
        from_port: Some(port.id.clone()),
        to_port: None,
        color: None,
        created_at: String::new(),
        updated_at: String::new(),
    };
    let error = session
        .upsert_frame_link(duplicate)
        .unwrap_err()
        .to_string();
    assert!(error.contains("duplicate frame link"), "{error}");
    let self_link = FrameLink {
        id: "flk_self".into(),
        from_region_id: "outer".into(),
        to_region_id: "outer".into(),
        from_port: None,
        to_port: None,
        color: None,
        created_at: String::new(),
        updated_at: String::new(),
    };
    assert!(session.upsert_frame_link(self_link).is_err());
    let wrong_owner = FrameLink {
        from_port: Some(port.id.clone()),
        to_port: None,
        ..link.clone()
    };
    let error = session
        .upsert_frame_link(wrong_owner)
        .unwrap_err()
        .to_string();
    assert!(error.contains("does not belong"), "{error}");
    let error = session
        .remove_frame_port(child_endpoint.clone(), &port.id)
        .unwrap_err()
        .to_string();
    assert!(error.contains("仍被关联"), "{error}");

    let saved = session.registry().file.clone();
    session.undo_with_history().unwrap();
    assert!(session.registry().file.frame_links.is_empty());
    session.redo().unwrap();
    assert_eq!(session.registry().file.frame_links, vec![link.clone()]);

    let exported = session.export_yaml().unwrap();
    let text = fs::read_to_string(&exported.path).unwrap();
    assert!(text.contains("schema: 6"));
    assert!(text.contains("frame_links:"));
    let parsed = parse_links(&text).unwrap();
    assert_eq!(parsed.frame_links, vec![link.clone()]);
    assert_eq!(links_yaml(&parsed).unwrap(), text);

    let root = session.root().to_owned();
    let data = session.data_dir().to_owned();
    session.close().unwrap();
    let mut reopened = open_project(&root, &data).unwrap();
    assert_eq!(reopened.registry().file.frame_links, vec![link.clone()]);
    assert_eq!(get(&reopened, "outer").parent_id, None);
    assert_eq!(get(&reopened, "child").parent_id.as_deref(), Some("outer"));
    assert_eq!(get(&reopened, "leaf").parent_id.as_deref(), Some("child"));
    assert_eq!(reopened.registry().file, saved);

    reopened.remove_region("outer").unwrap();
    assert!(reopened.registry().file.frame_links.is_empty());
    assert_eq!(get(&reopened, "child").parent_id, None);
    assert_eq!(get(&reopened, "leaf").parent_id.as_deref(), Some("child"));
    reopened.undo_with_history().unwrap();
    assert_eq!(reopened.registry().file.frame_links, vec![link]);
    assert_eq!(get(&reopened, "outer").parent_id, None);
    assert_eq!(get(&reopened, "child").parent_id.as_deref(), Some("outer"));
    assert_eq!(get(&reopened, "leaf").parent_id.as_deref(), Some("child"));
    reopened.registry().file.validate().unwrap();
    reopened.close().unwrap();
}
