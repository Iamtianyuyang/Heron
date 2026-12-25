use super::*;

const PAPER: &str = "papers/fixture.pdf";
const OTHER: &str = "papers/other.pdf";

fn open(app: &Entity<HeronApp>, view: &mut VisualTestContext, path: &str, page: usize) {
    app.update_in(view, |app, _, cx| app.open_document(path, cx));
    pump_visual_until(view, app, |app| page_loaded(app, page));
    app.read_with(&*view, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().path, path);
    });
}

fn return_to_paper(app: &Entity<HeronApp>, view: &mut VisualTestContext, path: &str) {
    click(view, "desk-return");
    pump_visual_until(view, app, |app| {
        !app.reading_write_pending() && !app.session.as_ref().unwrap().preferences_pending()
    });
    app.read_with(&*view, |app, _| {
        assert!(app.reading_pair.is_none());
        let choice = app.session.as_ref().unwrap().reading_pair(path).unwrap();
        assert!(choice.source.is_none());
    });
}

fn assert_other(app: &Entity<HeronApp>, view: &mut VisualTestContext) {
    assert!(view.debug_bounds("desk-checkpoint-resume").is_none());
    assert!(view.debug_bounds("desk-checkpoint-verify").is_none());
    assert!(view.debug_bounds("desk-checkpoint-summary").is_none());
    app.update_in(view, |app, window, cx| {
        let request = app.snapshot_ui.research.request;
        app.resume_checkpoint(window, cx);
        assert_eq!(app.snapshot_ui.research.request, request);
        assert!(!app.research_copy_open());
        assert_eq!(app.document.as_ref().unwrap().path, OTHER);
        assert!(page_loaded(app, 0));
        let state = &app.snapshot_ui.research.checkpoint;
        assert_eq!(state.current.as_ref().unwrap().paper, PAPER);
        assert!(!app.checkpoint_needs_review(&state.current.as_ref().unwrap().link_id));
        assert_ne!(state.location, Some(CheckpointLocation::Stale));
        assert!(
            !matches!(app.status.tone, Tone::Warn | Tone::Error),
            "{}",
            app.status.message
        );
    });
}

#[gpui::test]
fn checkpoint_stays_with_its_paper_across_switch_and_restart(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, saved) = saved_checkpoint(cx, &fixture);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.saved_reading_position(PAPER).unwrap().pdf_page, Some(4));
    });
    fs::copy(saved.root.join(PAPER), saved.root.join(OTHER)).unwrap();
    open(&app, view, OTHER, 0);
    assert_other(&app, view);
    app.update_in(view, |app, window, cx| {
        assert!(app.open_paired_source("src/train.py", None, window, cx));
    });
    view.run_until_parked();
    assert!(view.debug_bounds("editor-scroll").is_some());
    assert_other(&app, view);
    return_to_paper(&app, view, OTHER);
    open(&app, view, PAPER, 3);
    click(view, "desk-checkpoint-resume");
    finish_request(&app, view);
    assert!(view.debug_bounds("desk-checkpoint-summary").is_some());
    app.update_in(view, |app, window, cx| {
        app.resume_checkpoint(window, cx);
        assert!(app.research_copy_open());
        app.open_document(OTHER, cx);
    });
    finish_request(&app, view);
    pump_visual_until(view, &app, |app| {
        page_loaded(app, 0) && !app.reading_write_pending()
    });
    assert_other(&app, view);
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap()
    });
    let source = saved.root.join("src/train.py");
    fs::write(&source, saved.edited.repeat(2)).unwrap();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(saved.root), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    assert_other(&app, view);
    app.read_with(&*view, |app, _| {
        let state = &app.snapshot_ui.research.checkpoint;
        assert_eq!(state.location, Some(CheckpointLocation::Ambiguous));
        assert!(!state.expanded);
        assert!(app.reading_pair.is_none());
    });
    open(&app, view, PAPER, 3);
    assert!(view.debug_bounds("desk-edit-source").is_none());
    app.update_in(view, |app, window, cx| {
        assert!(app.excerpt.is_none());
        assert!(app.open_paired_source("src/train.py", None, window, cx));
    });
    view.run_until_parked();
    app.update_in(view, |app, _, cx| {
        let id = app.page_links().next().unwrap().1.id.clone();
        assert!(app.snapshot_ui.checkpoint_blocks(&id));
        assert!(app.checkpoint_needs_review(&id));
        app.select_link(&id, cx);
        assert!(app.excerpt.is_none());
        assert_eq!(app.editor_cursor_position().unwrap().line, 0);
    });
    view.run_until_parked();
    assert!(view.debug_bounds("desk-route-review").is_some());
    assert!(view.debug_bounds("desk-route-lines").is_none());
    fs::write(&source, saved.edited).unwrap();
    click(view, "desk-checkpoint-resume");
    finish_request(&app, view);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 9);
        assert_eq!(app.page_links().next().unwrap().1.note, "原批注");
        assert_eq!(app.checkpoint_location_label(), "研究位置 · L10");
    });
    assert!(view.debug_bounds("desk-checkpoint-summary").is_some());
    app.update_in(view, |app, _, cx| assert!(app.go_to_pdf_page(1, cx)));
    pump_visual_until(view, &app, |app| page_loaded(app, 1));
    return_to_paper(&app, view, PAPER);
    app.update_in(view, |app, window, cx| {
        app.resume_checkpoint(window, cx);
        assert!(app.research_copy_open());
        app.open_document(OTHER, cx);
        app.open_document(PAPER, cx);
    });
    finish_request(&app, view);
    pump_visual_until(view, &app, |app| page_loaded(app, 1));
    app.read_with(&*view, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().path, PAPER);
        assert!(app.reading_pair.is_none());
        assert_eq!(app.checkpoint_location_label(), "研究位置 · L10");
    });
}

#[gpui::test]
fn region_only_reopen_guards_restored_excerpt_until_verified(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, saved) = saved_checkpoint(cx, &fixture);
    fs::copy(saved.root.join(PAPER), saved.root.join(OTHER)).unwrap();
    return_to_paper(&app, view, PAPER);
    open(&app, view, OTHER, 0);
    let link_id = app.update_in(view, |app, _, cx| {
        let saved = app
            .snapshot_ui
            .research
            .checkpoint
            .current
            .as_ref()
            .unwrap();
        let link_id = saved.link_id.clone();
        let region_id = saved.region_id.clone();
        app.select_region(&region_id, cx);
        assert!(app.selected_link.is_none());
        assert_eq!(app.excerpt_link().unwrap().id, link_id);
        link_id
    });
    pump_visual_until(view, &app, |app| !app.reading_write_pending());
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap()
    });
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| {
        let mut app = HeronApp::new(Some(saved.root), data, cx);
        assert_eq!(app.document.as_ref().unwrap().path, OTHER);
        assert!(app.selected_link.is_none());
        assert!(app.snapshot_ui.checkpoint_blocks(&link_id));
        assert!(app.excerpt.is_none());
        app.open_document(PAPER, cx);
        app
    });
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    app.update_in(view, |app, window, cx| {
        app.prepare_reopened_checkpoint(Err(heron_app::AppError::Validation("核验失败".into())));
        assert!(app
            .snapshot_ui
            .checkpoint_blocks(&app.excerpt_link().unwrap().id));
        assert!(app.excerpt.is_none());
        app.edit_linked_source(window, cx);
        assert!(app.reading_pair.is_none());
        cx.notify();
    });
    view.run_until_parked();
    assert!(view.debug_bounds("desk-edit-source").is_none());
    assert!(view.debug_bounds("desk-checkpoint-resume").is_none());
    click(view, "desk-checkpoint-verify");
    finish_request(&app, view);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 9);
        assert_eq!(app.excerpt.as_ref().unwrap().start, 10);
    });
}

#[gpui::test]
fn unknown_checkpoint_checks_scope_before_navigation_and_rejects_changed_pdf(
    cx: &mut TestAppContext,
) {
    let fixture = setup_pdf_project(false);
    let (app, view, saved) = saved_checkpoint(cx, &fixture);
    fs::copy(saved.root.join(PAPER), saved.root.join(OTHER)).unwrap();
    app.update_in(view, |app, window, cx| {
        assert!(app.begin_research_dialog(window, cx));
        app.snapshot_ui.research.dialog.as_mut().unwrap().stage =
            Stage::CheckingCheckpoint(app.pdf_generation);
        app.run_copy_task(window, cx, || {
            Err(heron_app::AppError::Validation("旧论文核验失败".into()))
        });
        app.open_document(OTHER, cx);
    });
    finish_request(&app, view);
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    assert_other(&app, view);
    fs::write(
        saved.root.join("src/train.py"),
        format!("# moved\n{}", saved.edited),
    )
    .unwrap();
    app.update_in(view, |app, _, cx| {
        app.snapshot_ui.research.checkpoint = CheckpointState {
            available: true,
            ..Default::default()
        };
        app.prepare_reopened_checkpoint(Err(heron_app::AppError::Validation("核验失败".into())));
        cx.notify();
    });
    view.run_until_parked();
    assert!(view.debug_bounds("desk-checkpoint-resume").is_none());
    app.update_in(view, |app, _, _| {
        app.snapshot_ui.research.checkpoint.unverified = None;
        app.refresh_excerpt();
        assert_eq!(app.excerpt.as_ref().unwrap().start, 10);
    });
    click(view, "desk-checkpoint-verify");
    finish_request(&app, view);
    assert_other(&app, view);
    app.read_with(&*view, |app, _| {
        assert!(app.status.message.contains(PAPER));
        assert!(app.excerpt.is_none());
        assert_eq!(app.checkpoint_location_label(), "已移至 L11");
    });
    open(&app, view, PAPER, 3);
    app.update_in(view, |app, _, cx| {
        app.go_to_pdf_page(1, cx);
        app.document.as_mut().unwrap().pdf_digest = Some("ab".repeat(32));
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 1));
    click(view, "desk-checkpoint-resume");
    finish_request(&app, view);
    app.read_with(&*view, |app, _| {
        assert!(page_loaded(app, 1));
        let state = &app.snapshot_ui.research.checkpoint;
        assert_eq!(state.location, Some(CheckpointLocation::Stale));
        assert!(app
            .snapshot_ui
            .checkpoint_blocks(&state.current.as_ref().unwrap().link_id));
    });
}
