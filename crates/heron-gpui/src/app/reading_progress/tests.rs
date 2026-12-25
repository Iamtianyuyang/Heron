use super::*;
use crate::app::reading_pair::page_loaded;
use crate::app::tests::{pump_visual_until, setup_pdf_project};
use gpui::TestAppContext;

const PAPER: &str = "papers/fixture.pdf";

#[test]
fn reading_keys_follow_project_path_identity() {
    assert_eq!(
        reading_key("Doc.pdf") == reading_key("doc.pdf"),
        cfg!(windows)
    );
    assert_eq!(
        reading_key("a/b.pdf") == reading_key("a\\b.pdf"),
        cfg!(windows)
    );
}

fn disk_page(app: &HeronApp) -> Option<u32> {
    app.session
        .as_ref()?
        .reading_state()
        .unwrap()
        .positions
        .into_iter()
        .find(|position| position.document_path == PAPER)?
        .pdf_page
}

#[gpui::test]
fn reopens_unlinked_pdf_from_recent_positions(cx: &mut TestAppContext) {
    use heron_domain::links::{LinksFile, LINKS_PATH};
    use std::fs;

    let fixture = setup_pdf_project(false);
    fs::write(
        fixture.project.join(LINKS_PATH),
        heron_domain::links_yaml(&LinksFile::default()).unwrap(),
    )
    .unwrap();
    fs::create_dir(fixture.project.join("code")).unwrap();
    fs::write(fixture.project.join("code/model.py"), "pass\n").unwrap();
    fs::write(fixture.project.join("stale.pdf"), "not a PDF").unwrap();
    let mut session = open_project(&fixture.project, &fixture.data).unwrap();
    for path in [PAPER, "stale.pdf", "unavailable.pdf"] {
        session.save_reading_position(path, 1, Some(4)).unwrap();
    }
    assert!(session.reading_state().unwrap().selection.is_none());
    session.close().unwrap();

    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    app.read_with(&*view, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().path, PAPER);
        assert!(app.reading_pair.is_some());
        assert!(app.selected_link.is_none());
        assert_eq!(disk_page(app), Some(4));
    });
}

#[gpui::test]
fn explicit_area_jumps_persist_but_refresh_keeps_the_reading_page(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(true);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    app.update_in(view, |app, _, cx| app.open_document(PAPER, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    for follow_link in [false, true] {
        app.update_in(view, |app, _, cx| {
            assert!(app.go_to_pdf_page(3, cx));
            app.sanitize_selection(cx);
            assert_eq!(disk_page(app), Some(4));
            assert!(!app.reading_write_pending());
            let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
            assert_eq!(pdf.current_page, 3);
            if follow_link {
                app.select_link("lnk_noise", cx);
            } else {
                app.select_region("reg_noise", cx);
            }
            assert!(app.reading_write_pending());
            assert_eq!(app.saved_reading_position(PAPER).unwrap().pdf_page, Some(1));
        });
        pump_visual_until(view, &app, |app| {
            page_loaded(app, 0) && !app.reading_write_pending()
        });
        app.update_in(view, |app, _, cx| {
            assert_eq!(disk_page(app), Some(1));
            app.open_document(PAPER, cx);
            assert_eq!(app.document.as_ref().unwrap().pending_pdf_page, Some(0));
        });
        pump_visual_until(view, &app, |app| page_loaded(app, 0));
    }
}

#[gpui::test]
fn reversing_to_the_stored_page_and_reopening_use_the_last_intent(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(true);
    let copy = fixture.project.parent().unwrap().join("lock-probe");
    std::fs::create_dir(&copy).unwrap();
    let copy = copy.canonicalize().unwrap();
    let database = fixture.data.join("heron.db");
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    app.update_in(view, |app, _, cx| app.open_document(PAPER, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    let page = view.debug_bounds("pdf-page").unwrap();
    let distance = f32::from(page.size.height + page.size.width / 64.);
    let blocker = Database::open(database).unwrap();
    app.update_in(view, |app, window, cx| {
        assert!(app.go_to_pdf_page(3, cx));
        assert_eq!(disk_page(app), Some(4));
        let session = app.session.as_ref().unwrap();
        let state = session.state().clone();
        let reading = session.reading_state().unwrap();
        let result = blocker.seed_research_copy(&state, &reading, &copy, || {
            let start = Instant::now();
            app.scroll_pdf_pages(distance, cx);
            assert_eq!(app.saved_reading_position(PAPER).unwrap().pdf_page, Some(5));
            assert!(app.reading_write_pending());
            assert!(!app.on_window_should_close(window, cx));
            assert!(app.go_to_pdf_page(3, cx));
            assert_eq!(app.saved_reading_position(PAPER).unwrap().pdf_page, Some(4));
            app.open_document(PAPER, cx);
            assert_eq!(app.document.as_ref().unwrap().pending_pdf_page, Some(3));
            assert!(start.elapsed() < Duration::from_secs(2));
            Err(std::io::Error::other("roll back the lock probe"))
        });
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("roll back the lock probe"));
    });
    pump_visual_until(view, &app, |app| {
        page_loaded(app, 3) && !app.reading_write_pending()
    });
    app.read_with(&*view, |app, _| {
        assert_eq!(disk_page(app), Some(4));
        assert!(app.reading_writes.positions.is_empty());
    });
}

#[gpui::test]
fn a_later_document_keeps_its_selection_and_both_positions(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    app.update_in(view, |app, _, cx| app.open_document(PAPER, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    let page = view.debug_bounds("pdf-page").unwrap();
    let distance = f32::from(page.size.height + page.size.width / 64.);
    app.update_in(view, |app, _, cx| {
        app.scroll_pdf_pages(distance, cx);
        assert!(app.reading_write_pending());
        app.open_document("src/train.py", cx);
        app.go_to_document_line(7, cx);
        app.go_to_document_line(9, cx);
        assert_eq!(app.saved_reading_position("src/train.py").unwrap().line, 9);
        assert!(app.reading_writes.selection.is_some());
    });
    pump_visual_until(view, &app, |app| !app.reading_write_pending());
    app.read_with(&*view, |app, _| {
        let state = app.session.as_ref().unwrap().reading_state().unwrap();
        assert_eq!(disk_page(app), Some(2));
        assert!(state
            .positions
            .iter()
            .any(|item| item.document_path == "src/train.py" && item.line == 9));
        assert_eq!(
            state.selection.unwrap().document_path.as_deref(),
            Some("src/train.py")
        );
    });
}

#[gpui::test]
fn failed_deferred_selection_releases_the_guard_and_can_be_corrected(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    let previous = app.update_in(view, |app, _, cx| {
        app.open_document("theory/ddpm.md", cx);
        let previous = app.pending_reading_selection.clone();
        app.save_sidebar(
            heron_app::SidebarLayout {
                width: Some(316),
                ..Default::default()
            },
            cx,
        );
        app.selected_link = Some("x".repeat(129));
        app.queue_current_reading_selection(cx);
        assert!(app.reading_writes.selection.is_some());
        assert!(!app.reading_writes.selection_busy);
        previous
    });
    pump_visual_until(view, &app, |app| {
        !app.reading_write_pending() && !app.session.as_ref().unwrap().preferences_pending()
    });
    app.update_in(view, |app, _, cx| {
        assert!(app.status.tone == Tone::Error);
        assert!(app.status.message.contains("阅读选择未保存"));
        assert_eq!(app.pending_reading_selection, previous);
        assert_eq!(
            app.session
                .as_ref()
                .unwrap()
                .reading_state()
                .unwrap()
                .selection,
            previous
        );
        assert!(!app.guard_preference_write(cx));
        app.select_link("lnk_noise", cx);
        assert!(!app.status.message.contains("阅读选择未保存"));
        let selection = app
            .session
            .as_ref()
            .unwrap()
            .reading_state()
            .unwrap()
            .selection
            .unwrap();
        assert_eq!(selection.link_id.as_deref(), Some("lnk_noise"));
    });
}

#[gpui::test]
fn rejected_write_never_masks_a_same_page_retry(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    app.update_in(view, |app, _, cx| app.open_document(PAPER, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    let page = view.debug_bounds("pdf-page").unwrap();
    let distance = f32::from(page.size.height + page.size.width / 64.);
    app.update_in(view, |app, _, cx| {
        app.document.as_mut().unwrap().line = 0;
        app.scroll_pdf_pages(distance, cx);
    });
    pump_visual_until(view, &app, |app| !app.reading_write_pending());
    app.update_in(view, |app, _, cx| {
        assert!(app.status.message.contains("阅读位置未保存"));
        assert_eq!(disk_page(app), Some(1));
        assert_eq!(app.saved_reading_position(PAPER).unwrap().pdf_page, Some(1));
        app.document.as_mut().unwrap().line = 1;
        assert!(app.go_to_pdf_page(1, cx));
        assert!(app.reading_write_pending());
    });
    pump_visual_until(view, &app, |app| !app.reading_write_pending());
    app.read_with(&*view, |app, _| {
        assert_eq!(disk_page(app), Some(2));
        assert!(!app.status.message.contains("阅读位置未保存"));
    });
}
