use super::*;
use crate::{CollapsedPane, SidebarLayout, SplitLayout};

mod pairs;

fn stored_mode(session: &ProjectSession) -> StrokeMode {
    session
        .database
        .reading_preferences(session.project_key())
        .unwrap()
        .stroke_mode
}

fn save(session: &mut ProjectSession, mode: StrokeMode) {
    let write = session.request_stroke_mode(mode).unwrap().unwrap();
    let completed = std::thread::spawn(move || write.run()).join().unwrap();
    assert!(session.finish_preferences(completed).unwrap().is_none());
    assert!(!session.preferences_pending());
}

fn stored_layout(session: &ProjectSession, paper: &str, source: &str) -> Option<String> {
    session
        .database
        .wire_layouts(session.project_key())
        .unwrap()
        .remove(&(paper.to_string(), source.to_string()))
}

fn save_layout(session: &mut ProjectSession, paper: &str, source: &str, layout: Option<&str>) {
    let write = session
        .request_wire_layout(paper, source, layout.map(str::to_string))
        .unwrap()
        .unwrap();
    let completed = std::thread::spawn(move || write.run()).join().unwrap();
    assert!(session.finish_preferences(completed).unwrap().is_none());
    assert!(!session.preferences_pending());
}

#[test]
fn wire_layouts_are_stored_per_pair_and_project_without_touching_project_files() {
    let (temp, root, data) = setup_project();
    let second = temp.path().join("second");
    fs::create_dir(&second).unwrap();
    let paper = "papers/ddpm.pdf";
    let source = "code/model.py";
    let other_source = "code/other.py";
    let pin = r#"{"pin":true}"#;
    let mut session = open_project(&root, &data).unwrap();
    let registry = session.registry().clone();
    let yaml = fs::read(root.join(LINKS_PATH)).unwrap();
    assert!(session.wire_layout(paper, source).is_none());
    save_layout(&mut session, paper, source, Some(pin));
    assert_eq!(stored_layout(&session, paper, source).as_deref(), Some(pin));
    assert!(session
        .request_wire_layout(paper, source, Some(pin.to_string()))
        .unwrap()
        .is_none());
    save_layout(&mut session, paper, other_source, Some(r#"{"pin":false}"#));
    save_layout(
        &mut session,
        "papers/other.pdf",
        source,
        Some(r#"{"pin":null}"#),
    );
    assert_eq!(session.wire_layout(paper, source), Some(pin));
    assert_eq!(
        session.wire_layout(paper, other_source),
        Some(r#"{"pin":false}"#)
    );
    assert_eq!(
        session.wire_layout("papers/other.pdf", source),
        Some(r#"{"pin":null}"#)
    );
    assert_eq!(session.registry(), &registry);
    assert_eq!(fs::read(root.join(LINKS_PATH)).unwrap(), yaml);
    session.close().unwrap();
    assert!(session
        .request_wire_layout(paper, source, Some(pin.to_string()))
        .is_err());
    let mut other = open_project(&second, &data).unwrap();
    assert!(other.wire_layout(paper, source).is_none());
    other.close().unwrap();
    let mut session = open_project(&root, &data).unwrap();
    assert_eq!(session.wire_layout(paper, source), Some(pin));
    assert_eq!(
        session.wire_layout(paper, other_source),
        Some(r#"{"pin":false}"#)
    );
    save_layout(&mut session, paper, source, None);
    assert!(session.wire_layout(paper, source).is_none());
    assert!(stored_layout(&session, paper, source).is_none());
    assert_eq!(
        session.wire_layout(paper, other_source),
        Some(r#"{"pin":false}"#)
    );
    session.close().unwrap();
    let session = open_project(&root, &data).unwrap();
    assert!(session.wire_layout(paper, source).is_none());
    assert_eq!(
        session.wire_layout(paper, other_source),
        Some(r#"{"pin":false}"#)
    );
    assert_eq!(session.registry(), &registry);
    assert_eq!(fs::read(root.join(LINKS_PATH)).unwrap(), yaml);
}

#[test]
fn pending_wire_layouts_coalesce_to_the_latest_value_including_a_delete() {
    let (_temp, root, data) = setup_project();
    let paper = "papers/ddpm.pdf";
    let source = "code/model.py";
    let pin = r#"{"pin":true}"#;
    let unpin = r#"{"pin":false}"#;
    let mut session = open_project(&root, &data).unwrap();
    let first = session
        .request_wire_layout(paper, source, Some(pin.to_string()))
        .unwrap()
        .unwrap();
    assert!(session
        .request_wire_layout(paper, source, Some(unpin.to_string()))
        .unwrap()
        .is_none());
    assert!(session
        .request_wire_layout(paper, source, None)
        .unwrap()
        .is_none());
    assert!(session.wire_layout(paper, source).is_none());
    assert!(session.close().is_err());
    let next = session.finish_preferences(first.run()).unwrap().unwrap();
    assert_eq!(stored_layout(&session, paper, source).as_deref(), Some(pin));
    assert!(session.wire_layout(paper, source).is_none());
    assert!(session.finish_preferences(next.run()).unwrap().is_none());
    assert!(stored_layout(&session, paper, source).is_none());
    assert!(!session.preferences_pending());
    session.close().unwrap();

    let mut session = open_project(&root, &data).unwrap();
    assert!(session.wire_layout(paper, source).is_none());
    let first = session
        .request_wire_layout(paper, source, Some(pin.to_string()))
        .unwrap()
        .unwrap();
    assert!(session
        .request_wire_layout(paper, source, Some(unpin.to_string()))
        .unwrap()
        .is_none());
    let next = session.finish_preferences(first.run()).unwrap().unwrap();
    assert_eq!(session.wire_layout(paper, source), Some(unpin));
    assert!(session.finish_preferences(next.run()).unwrap().is_none());
    session.close().unwrap();
    assert_eq!(
        open_project(&root, &data)
            .unwrap()
            .wire_layout(paper, source),
        Some(unpin)
    );
}

#[test]
fn failed_layout_writes_roll_back_unless_a_newer_choice_supersedes_them() {
    let (_temp, root, data) = setup_project();
    let paper = "papers/ddpm.pdf";
    let source = "code/model.py";
    let pin = r#"{"pin":true}"#;
    let unpin = r#"{"pin":false}"#;
    let mut session = open_project(&root, &data).unwrap();
    session.database = Database::open_read_only(session.database.path()).unwrap();
    let write = session
        .request_wire_layout(paper, source, Some(pin.to_string()))
        .unwrap()
        .unwrap();
    assert_eq!(session.wire_layout(paper, source), Some(pin));
    assert!(session
        .request_wire_layout(paper, source, Some(unpin.to_string()))
        .unwrap()
        .is_none());
    let next = session.finish_preferences(write.run()).unwrap().unwrap();
    assert_eq!(session.wire_layout(paper, source), Some(unpin));
    assert_eq!(stored_layout(&session, paper, source), None);
    let error = match session.finish_preferences(next.run()) {
        Err(error) => error,
        Ok(_) => panic!("a rolled back layout write must be reported"),
    };
    assert_eq!(session.wire_layout(paper, source), None);
    assert!(!session.preferences_pending());
    assert!(stored_layout(&session, paper, source).is_none());
    assert!(error.to_string().contains(paper));
    assert!(error.to_string().contains(source));
    assert!(!data.join("config.json").exists());
}

#[test]
fn stroke_modes_are_cached_per_project_and_never_enter_project_files() {
    let (temp, root, data) = setup_project();
    let second = temp.path().join("second");
    fs::create_dir(&second).unwrap();
    let mut first = open_project(&root, &data).unwrap();
    let mut other = open_project(&second, &data).unwrap();
    let registry = first.registry().clone();
    let yaml = fs::read(root.join(LINKS_PATH)).unwrap();
    assert_eq!(first.stroke_mode(), StrokeMode::All);
    save(&mut other, StrokeMode::Hidden);
    for mode in [
        StrokeMode::Focus,
        StrokeMode::All,
        StrokeMode::Hidden,
        StrokeMode::Auto,
    ] {
        save(&mut first, mode);
        assert_eq!(first.stroke_mode(), mode);
        first.close().unwrap();
        assert!(first.request_stroke_mode(StrokeMode::All).is_err());
        first = open_project(&root, &data).unwrap();
        assert_eq!(first.stroke_mode(), mode);
        assert_eq!(first.registry(), &registry);
        assert_eq!(fs::read(root.join(LINKS_PATH)).unwrap(), yaml);
    }
    other.close().unwrap();
    assert_eq!(
        open_project(&second, &data).unwrap().stroke_mode(),
        StrokeMode::Hidden
    );
    let read_only = Database::open_read_only(first.database.path()).unwrap();
    first.database = read_only;
    let write = first
        .request_stroke_mode(StrokeMode::Focus)
        .unwrap()
        .unwrap();
    assert_eq!(first.stroke_mode(), StrokeMode::Focus);
    assert!(first.finish_preferences(write.run()).is_err());
    assert_eq!(first.stroke_mode(), StrokeMode::Auto);
    assert!(!data.join("config.json").exists());
}

#[test]
fn unset_stroke_mode_shows_all_wires_and_saved_modes_stay_explicit() {
    let (temp, root, data) = setup_project();
    let unset = temp.path().join("unset");
    fs::create_dir(&unset).unwrap();
    let mut session = open_project(&root, &data).unwrap();
    assert_eq!(session.stroke_mode(), StrokeMode::All);
    save(&mut session, StrokeMode::Auto);
    session.close().unwrap();
    let session = open_project(&root, &data).unwrap();
    assert_eq!(session.stroke_mode(), StrokeMode::Auto);
    let unset = open_project(&unset, &data).unwrap();
    assert_eq!(unset.stroke_mode(), StrokeMode::All);
    assert_eq!(stored_mode(&unset), StrokeMode::All);
}

#[test]
fn pending_preferences_coalesce_without_blocking_close_or_losing_the_last_choice() {
    let (_temp, root, data) = setup_project();
    let mut session = open_project(&root, &data).unwrap();
    let first = session
        .request_stroke_mode(StrokeMode::Focus)
        .unwrap()
        .unwrap();
    assert!(session
        .request_stroke_mode(StrokeMode::All)
        .unwrap()
        .is_none());
    assert!(session
        .request_stroke_mode(StrokeMode::Hidden)
        .unwrap()
        .is_none());
    assert_eq!(session.stroke_mode(), StrokeMode::Hidden);
    assert!(session.close().is_err());
    assert_eq!(stored_mode(&session), StrokeMode::All);
    let next = session.finish_preferences(first.run()).unwrap().unwrap();
    assert_eq!(stored_mode(&session), StrokeMode::Focus);
    assert_eq!(session.stroke_mode(), StrokeMode::Hidden);
    assert!(session.finish_preferences(next.run()).unwrap().is_none());
    assert_eq!(stored_mode(&session), StrokeMode::Hidden);
    assert!(!session.preferences_pending());
    session.close().unwrap();
}

#[test]
fn abandoned_requests_and_late_results_cannot_change_a_reopened_project() {
    let (_temp, root, data) = setup_project();
    let mut session = open_project(&root, &data).unwrap();
    let abandoned = session
        .request_stroke_mode(StrokeMode::Focus)
        .unwrap()
        .unwrap();
    drop(session);
    let mut session = open_project(&root, &data).unwrap();
    let write = session
        .request_stroke_mode(StrokeMode::Hidden)
        .unwrap()
        .unwrap();
    assert!(session
        .finish_preferences(abandoned.run())
        .unwrap()
        .is_none());
    assert!(session.preferences_pending());
    assert_eq!(session.stroke_mode(), StrokeMode::Hidden);
    assert_eq!(stored_mode(&session), StrokeMode::All);
    assert!(session.finish_preferences(write.run()).unwrap().is_none());
    assert_eq!(session.stroke_mode(), StrokeMode::Hidden);
    assert_eq!(stored_mode(&session), StrokeMode::Hidden);
}

#[test]
fn split_stroke_and_sidebar_changes_merge_in_either_order_and_reopen_per_project() {
    let (temp, root, data) = setup_project();
    let second = temp.path().join("other");
    fs::create_dir(&second).unwrap();
    let mut session = open_project(&root, &data).unwrap();
    let registry = session.registry().clone();
    let yaml = fs::read(root.join(LINKS_PATH)).unwrap();
    let mut split = SplitLayout {
        ratio: 0.67432,
        collapsed: None,
    };
    let mut sidebar = SidebarLayout {
        width: Some(204),
        regions_height: None,
    };
    assert_eq!(session.sidebar_layout(), SidebarLayout::default());
    let first = session.request_split_layout(split).unwrap().unwrap();
    assert!(session.close().is_err());
    assert!(session.request_sidebar_layout(sidebar).unwrap().is_none());
    assert!(session
        .request_stroke_mode(StrokeMode::All)
        .unwrap()
        .is_none());
    split.collapsed = Some(CollapsedPane::Source);
    assert!(session.request_split_layout(split).unwrap().is_none());
    sidebar.regions_height = Some(620);
    assert!(session.request_sidebar_layout(sidebar).unwrap().is_none());
    let latest = session.finish_preferences(first.run()).unwrap().unwrap();
    assert_eq!(session.split_layout(), split);
    assert_eq!(session.sidebar_layout(), sidebar);
    assert!(session.finish_preferences(latest.run()).unwrap().is_none());
    session.close().unwrap();
    assert!(session.request_split_layout(split).is_err());
    assert!(session.request_sidebar_layout(sidebar).is_err());
    let other = open_project(&second, &data).unwrap();
    assert_eq!(other.split_layout(), SplitLayout::default());
    assert_eq!(other.sidebar_layout(), SidebarLayout::default());
    assert_eq!(other.stroke_mode(), StrokeMode::All);
    let mut session = open_project(&root, &data).unwrap();
    assert_eq!(session.split_layout(), split);
    assert_eq!(session.sidebar_layout(), sidebar);
    assert_eq!(session.stroke_mode(), StrokeMode::All);
    sidebar.width = None;
    let change = session.request_sidebar_layout(sidebar).unwrap().unwrap();
    assert!(session
        .request_stroke_mode(StrokeMode::Focus)
        .unwrap()
        .is_none());
    split.collapsed = None;
    assert!(session.request_split_layout(split).unwrap().is_none());
    let latest = session.finish_preferences(change.run()).unwrap().unwrap();
    assert!(session.finish_preferences(latest.run()).unwrap().is_none());
    session.close().unwrap();
    let session = open_project(&root, &data).unwrap();
    assert_eq!(session.split_layout(), split);
    assert_eq!(session.sidebar_layout(), sidebar);
    assert_eq!(session.stroke_mode(), StrokeMode::Focus);
    assert_eq!(session.registry(), &registry);
    assert_eq!(fs::read(root.join(LINKS_PATH)).unwrap(), yaml);
}

#[test]
fn invalid_ratios_and_failed_combined_writes_keep_the_last_durable_layout() {
    let (_temp, root, data) = setup_project();
    let mut session = open_project(&root, &data).unwrap();
    let mut split = SplitLayout::default();
    for ratio in [0.1, 0.9] {
        split.ratio = ratio;
        let write = session.request_split_layout(split).unwrap().unwrap();
        assert!(session.finish_preferences(write.run()).unwrap().is_none());
    }
    for ratio in [f32::NAN, f32::INFINITY, -1.0, 0.0, 0.099, 0.901, 1.0] {
        assert!(session
            .request_split_layout(SplitLayout { ratio, ..split })
            .is_err());
        assert_eq!(session.split_layout(), split);
        assert!(!session.preferences_pending());
    }
    let sidebar = SidebarLayout {
        width: Some(540),
        regions_height: Some(96),
    };
    let write = session.request_sidebar_layout(sidebar).unwrap().unwrap();
    assert!(session.finish_preferences(write.run()).unwrap().is_none());
    for (width, height) in [(203, 96), (541, 96), (540, 95), (540, 621)] {
        assert!(session
            .request_sidebar_layout(SidebarLayout {
                width: Some(width),
                regions_height: Some(height),
            })
            .is_err());
        assert_eq!(session.sidebar_layout(), sidebar);
        assert!(!session.preferences_pending());
    }
    session.database = Database::open_read_only(session.database.path()).unwrap();
    let collapsed = SplitLayout {
        collapsed: Some(CollapsedPane::Paper),
        ..split
    };
    let write = session.request_split_layout(collapsed).unwrap().unwrap();
    assert!(session
        .request_sidebar_layout(SidebarLayout::default())
        .unwrap()
        .is_none());
    assert!(session
        .request_stroke_mode(StrokeMode::All)
        .unwrap()
        .is_none());
    let next = session.finish_preferences(write.run()).unwrap().unwrap();
    assert_eq!(session.split_layout(), collapsed);
    assert!(session.finish_preferences(next.run()).is_err());
    assert_eq!(session.split_layout(), split);
    assert_eq!(session.sidebar_layout(), sidebar);
    assert_eq!(session.stroke_mode(), StrokeMode::All);
    assert!(!session.preferences_pending());
}
