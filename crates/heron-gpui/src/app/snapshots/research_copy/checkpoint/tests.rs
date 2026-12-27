use std::fs;

use super::*;
use crate::app::reading_pair::{drag_box, page_loaded};
use crate::app::tests::{click, pump_visual_until, setup_pdf_project, Fixture};
use crate::app::SearchResult;
use gpui::{TestAppContext, VisualTestContext};
use heron_domain::links::LINKS_PATH;

fn finish_request(app: &Entity<HeronApp>, view: &mut VisualTestContext) {
    pump_visual_until(view, app, |app| {
        match app
            .snapshot_ui
            .research
            .dialog
            .as_ref()
            .map(|dialog| &dialog.stage)
        {
            Some(
                Stage::Failed(message)
                | Stage::Editing {
                    error: Some(message),
                    saving: false,
                },
            ) => panic!("{message}"),
            None => true,
            _ => false,
        }
    });
}

mod paper;

struct SavedCopy {
    root: PathBuf,
    yaml: Vec<u8>,
    edited: String,
}

fn saved_checkpoint<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<HeronApp>, &'a mut VisualTestContext, SavedCopy) {
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    fs::write(
        project.join("project.yaml"),
        "schema_version: \"0.1\"\nname: Checkpoint fixture\ncode_roots:\n  - src\n",
    )
    .unwrap();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    app.update_in(view, |app, _, cx| app.go_to_pdf_page(3, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    drag_box(view);
    click(view, "desk-connect");
    assert!(view.debug_bounds("desk-pair-inspector").is_none());
    click(view, "desk-toggle-inspector");
    click(view, "pair-inspector-edit");
    view.simulate_input("原批注");
    click(view, "desk-note-save");
    click(view, "desk-more");
    assert!(view.debug_bounds("desk-checkpoint-edit").is_none());
    click(view, "desk-copy-create");
    pump_visual_until(view, &app, |app| {
        matches!(
            app.snapshot_ui
                .research
                .dialog
                .as_ref()
                .map(|dialog| &dialog.stage),
            Some(Stage::Preview(_))
        )
    });
    click(view, "desk-copy-confirm");
    finish_request(&app, view);
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    let root = app.update_in(view, |app, window, cx| {
        window.focus(&app.editor_focus, cx);
        app.session.as_ref().unwrap().root().to_path_buf()
    });
    let source = root.join("src/train.py");
    let registry = root.join(LINKS_PATH);
    let yaml = fs::read(&registry).unwrap();
    view.simulate_input("# ");
    click(view, "desk-more");
    click(view, "desk-checkpoint-edit");
    assert!(view.debug_bounds("desk-more-menu").is_none());
    assert!(view.debug_bounds("desk-checkpoint-form").is_none());
    click(view, "btn-save");
    let edited = fs::read_to_string(&source).unwrap();
    click(view, "desk-more");
    click(view, "desk-checkpoint-edit");
    assert!(view.debug_bounds("desk-more-menu").is_none());
    view.simulate_input("修改理由：检查采样范围");
    view.simulate_keystrokes("escape");
    click(view, "desk-checkpoint-save");
    app.update_in(view, |app, window, cx| {
        assert!(!app.on_window_should_close(window, cx));
        assert_eq!(app.snapshot_ui.reason, "修改理由：检查采样范围");
        assert_eq!(app.snapshot_ui.active_field, Some(SnapshotField::Next));
    });
    view.simulate_keystrokes("tab tab");
    view.simulate_input("验证方差");
    view.simulate_keystrokes("ctrl-s");
    finish_request(&app, view);
    assert!(view.debug_bounds("desk-checkpoint-summary").is_some());
    (app, view, SavedCopy { root, yaml, edited })
}

#[gpui::test]
fn checkpoint_follows_only_unique_code_and_keeps_notes_and_manual_page(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let original = fs::read(fixture.project.join("src/train.py")).unwrap();
    let (app, view, SavedCopy { root, yaml, edited }) = saved_checkpoint(cx, &fixture);
    let source = root.join("src/train.py");
    let registry = root.join(LINKS_PATH);
    click(view, "pdf-prev");
    click(view, "pdf-prev");
    pump_visual_until(view, &app, |app| page_loaded(app, 1));
    assert!(view.debug_bounds("desk-checkpoint-summary").is_none());
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap()
    });
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(root), data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 1));
    if view.debug_bounds("desk-checkpoint-resume").is_none() {
        click(view, "desk-more");
    }
    click(view, "desk-checkpoint-resume");
    finish_request(&app, view);
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    app.read_with(&*view, |app, _| {
        let saved = app
            .snapshot_ui
            .research
            .checkpoint
            .current
            .as_ref()
            .unwrap();
        assert_eq!(saved.reason, "修改理由：检查采样范围");
        assert_eq!(saved.next, "验证方差");
        assert_eq!(saved.start, 10);
        let wire = app.drawn_wire(&saved.link_id);
        let end = *wire.last().expect("verified checkpoint reaches its source");
        assert_eq!(app.drawn_readonly_end(), Some(end));
        assert!(
            !app.port_hit_at(end),
            "a read-only endpoint must not accept drags"
        );
        assert_eq!(app.page_links().next().unwrap().1.note, "原批注");
        assert_eq!(app.editor_cursor_position().unwrap().line, 9);
    });
    view.simulate_resize(size(px(960.), px(640.)));
    fs::write(&source, format!("# moved\n{edited}")).unwrap();
    click(view, "desk-more");
    click(view, "desk-checkpoint-resume");
    finish_request(&app, view);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.excerpt.as_ref().unwrap().start, 11);
        assert_eq!(app.editor_cursor_position().unwrap().line, 10);
        assert_eq!(app.checkpoint_location_label(), "已移至 L11");
        let (_, link, _) = app.page_links().next().unwrap();
        assert_eq!(app.displayed_source_lines(link), (11, 11));
    });
    assert!(view.debug_bounds("desk-route-lines").is_some());
    // The copy has moved one row. The saved registry has not changed.
    // Another region, lnk_noise, still has a saved link at L10.
    for (query, count) in [("原批注 L11", 1), ("原批注 L10", 0), ("L10", 1)] {
        view.simulate_keystrokes("ctrl-shift-f");
        view.run_until_parked();
        click(view, "search-mode-associations");
        view.simulate_input(query);
        pump_visual_until(view, &app, |app| !app.search_loading);
        app.read_with(&*view, |app, _| {
            assert_eq!(app.search_error, None);
            assert_eq!(app.search_query, query);
            assert_eq!(app.search_results.len(), count, "{query}");
            if count == 1 {
                let SearchResult::Association(hit) = &app.search_results[0] else {
                    panic!("expected association search");
                };
                let (link, _) = hit.resolve(app.session.as_ref().unwrap()).unwrap();
                assert_eq!(link.id == "lnk_noise", query == "L10");
            }
        });
        view.simulate_keystrokes("escape");
        view.run_until_parked();
    }
    app.update_in(view, |app, _, cx| app.jump_to_source_line(1, cx));
    click(view, "desk-route-code");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 10)
    });
    for (text, expected) in [
        (format!("{edited}{edited}"), CheckpointLocation::Ambiguous),
        (
            edited.replace("model(x, t)", "other(x)"),
            CheckpointLocation::Changed,
        ),
    ] {
        fs::write(&source, text).unwrap();
        click(view, "desk-more");
        click(view, "desk-checkpoint-resume");
        finish_request(&app, view);
        assert!(view.debug_bounds("desk-route-review").is_some());
        assert!(view.debug_bounds("desk-route-lines").is_none());
        app.read_with(&*view, |app, _| {
            assert_eq!(app.snapshot_ui.research.checkpoint.location, Some(expected));
            assert!(app.excerpt.is_none());
            let (_, link, _) = app.page_links().next().unwrap();
            assert_eq!(link.note, "原批注");
            assert!(app.snapshot_ui.checkpoint_blocks(&link.id));
            assert!(app.checkpoint_target().is_none());
        });
    }
    let root = app.update_in(view, |app, _, _| {
        let mut session = app.session.take().unwrap();
        let root = session.root().to_owned();
        session.close().unwrap();
        root
    });
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(root), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    assert!(view.debug_bounds("editor-scroll").is_none());
    app.update_in(view, |app, window, cx| {
        assert!(app.reading_pair.is_none());
        let checkpoint = &app.snapshot_ui.research.checkpoint;
        assert_eq!(checkpoint.location, Some(CheckpointLocation::Changed));
        let saved = checkpoint.current.as_ref().unwrap();
        assert!(app.snapshot_ui.checkpoint_blocks(&saved.link_id));
        assert!(app.excerpt.is_none());
        assert!(app.open_tree_source("src/train.py", window, cx));
    });
    view.run_until_parked();
    assert!(view.debug_bounds("editor-scroll").is_some());
    let page = view.debug_bounds("pdf-page").unwrap();
    let inside = point(
        page.left() + page.size.width * 0.45,
        page.top() + page.size.height * 0.21,
    );
    view.simulate_mouse_down(inside, MouseButton::Left, gpui::Modifiers::none());
    view.simulate_mouse_up(inside, MouseButton::Left, gpui::Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let (_, link, _) = app.page_links().next().unwrap();
        assert_eq!(link.note, "原批注");
        assert!(app.snapshot_ui.checkpoint_blocks(&link.id));
        assert!(app.excerpt.is_none());
        assert_eq!(app.editor_cursor_position().unwrap().line, 0);
    });
    assert_eq!(fs::read(registry).unwrap(), yaml);
    assert_eq!(
        fs::read(fixture.project.join("src/train.py")).unwrap(),
        original
    );
}
