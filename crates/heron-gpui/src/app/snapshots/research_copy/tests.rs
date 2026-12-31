use std::fs;

use super::*;
use crate::app::reading_pair::{drag_box, page_loaded};
use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
use gpui::{TestAppContext, VisualTestContext};
use heron_domain::links::LINKS_PATH;

fn stage(app: &HeronApp) -> Option<&Stage> {
    app.snapshot_ui
        .research
        .dialog
        .as_ref()
        .map(|dialog| &dialog.stage)
}

fn assert_difference(app: &Entity<HeronApp>, view: &mut VisualTestContext) {
    click(view, "desk-more");
    click(view, "desk-copy-diff");
    pump_visual_until(view, app, |app| !matches!(stage(app), Some(Stage::Loading)));
    app.read_with(&*view, |app, _| match stage(app) {
        Some(Stage::Difference {
            rows, truncated, ..
        }) => {
            assert!(!truncated);
            assert_eq!(rows.len(), 1);
            let (line, text) = rows[0].current.as_ref().unwrap();
            let (old_line, old) = rows[0].snapshot.as_ref().unwrap();
            assert_eq!((*line, *old_line), (10, 10));
            assert_eq!(text, &format!("# {old}"));
        }
        Some(Stage::Failed(message)) => panic!("{message}"),
        _ => panic!("missing comparison"),
    });
    assert!(view.debug_bounds("snapshot-diff-panel").is_some());
    click(view, "desk-copy-cancel");
    assert!(view.debug_bounds("desk-copy-dialog").is_none());
    assert!(view.debug_bounds("pdf-page").is_some());
    assert!(view.debug_bounds("editor-scroll").is_some());
}

#[gpui::test]
fn confirms_a_copy_then_edits_and_compares_without_touching_originals(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    fs::write(
        project.join("project.yaml"),
        "schema_version: \"0.1\"\nname: Copy fixture\ncode_roots:\n  - src\n",
    )
    .unwrap();
    let originals = [
        "src/train.py",
        "papers/fixture.pdf",
        LINKS_PATH,
        "project.yaml",
    ]
    .map(|name| {
        let path = project.join(name);
        let bytes = fs::read(&path).unwrap();
        (path, bytes)
    });
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    click(view, "desk-connect");
    assert!(view.debug_bounds("desk-pair-inspector").is_none());
    click(view, "desk-toggle-inspector");
    click(view, "pair-inspector-edit");
    view.simulate_input("从倒数第二步采样。下一步检查方差。");
    click(view, "desk-more");
    assert!(view.debug_bounds("desk-more-menu").is_none());
    app.update_in(view, |app, window, cx| {
        assert!(app.editing_paper_note());
        app.open_research_copy(window, cx);
        assert!(!app.research_copy_open());
    });
    view.run_until_parked();
    assert!(view.debug_bounds("desk-copy-dialog").is_none());
    click(view, "desk-note-save");
    let link = app.read_with(&*view, |app, _| app.page_links().next().unwrap().1.clone());
    assert_eq!(link.note, "从倒数第二步采样。下一步检查方差。");
    for confirm in [false, true] {
        click(view, "desk-more");
        click(view, "desk-copy-create");
        pump_visual_until(view, &app, |app| {
            !matches!(stage(app), Some(Stage::Loading))
        });
        let destination = app.read_with(&*view, |app, _| match stage(app) {
            Some(Stage::Preview(plan)) => plan.destination().to_path_buf(),
            Some(Stage::Failed(message)) => panic!("{message}"),
            _ => panic!("no preview"),
        });
        assert!(
            view.debug_bounds("desk-copy-cancel").unwrap().right()
                < view.debug_bounds("desk-copy-confirm").unwrap().left()
        );
        assert!(!destination.exists());
        if !confirm {
            app.update_in(view, |app, _, cx| {
                app.load_project(fixture.data.clone(), cx);
                assert!(matches!(stage(app), Some(Stage::Preview(_))));
                assert!(app.open_error.is_none());
            });
            view.simulate_keystrokes("escape");
            view.run_until_parked();
            assert!(!destination.exists());
            assert!(view.debug_bounds("desk-copy-dialog").is_none());
            continue;
        }
        click(view, "desk-copy-confirm");
        pump_visual_until(view, &app, |app| {
            !matches!(stage(app), Some(Stage::Creating)) && page_loaded(app, 0)
        });
        app.update_in(view, |app, window, cx| {
            if let Some(Stage::Failed(message)) = stage(app) {
                panic!("{message}");
            }
            assert_eq!(
                app.session.as_ref().unwrap().root(),
                destination.canonicalize().unwrap()
            );
            assert_eq!(app.research_project_title(), "Heron · 研究副本");
            assert_eq!(app.page_links().next().unwrap().1, &link);
            assert_eq!(app.editor_cursor_position().unwrap().line, 9);
            window.focus(&app.editor_focus, cx);
        });
    }
    let copy = app.read_with(&*view, |app, _| {
        app.session.as_ref().unwrap().root().to_path_buf()
    });
    assert!(!copy.join(LINKS_PATH).exists());
    view.simulate_input("# ");
    click(view, "desk-more");
    click(view, "desk-copy-diff");
    assert!(view.debug_bounds("desk-copy-dialog").is_none());
    app.update_in(view, |app, window, cx| {
        assert!(!app.on_window_should_close(window, cx));
        app.load_project(fixture.project.clone(), cx);
        assert_eq!(app.session.as_ref().unwrap().root(), copy);
    });
    click(view, "btn-save");
    pump_visual_until(view, &app, |app| app.showing_copy_edit(&link.id));
    assert!(view.debug_bounds("desk-route-copy-edit").is_some());
    assert!(view.debug_bounds("desk-route-code").is_none());
    assert_difference(&app, view);
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap()
    });
    let root = copy.clone();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(root), fixture.data.clone(), cx));
    view.simulate_resize(size(px(960.), px(640.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    pump_visual_until(view, &app, |app| app.showing_copy_edit(&link.id));
    assert_difference(&app, view);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.page_links().next().unwrap().1, &link);
        assert_eq!(app.research_project_title(), "Heron · 研究副本");
    });
    assert!(!copy.join(LINKS_PATH).exists());
    let path = copy.join("src/train.py");
    let current = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("# inserted\n{current}")).unwrap();
    app.update_in(view, |app, window, cx| app.reload_editor(window, cx));
    view.run_until_parked();
    assert!(view.debug_bounds("desk-route-review").is_some());
    assert!(view.debug_bounds("desk-route-copy-edit").is_none());
    for (path, bytes) in originals {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

#[gpui::test]
fn publishing_blocks_duplicate_confirmation_close_and_project_switch(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    app.update_in(view, |app, window, cx| {
        let generation = app.snapshot_generation;
        app.snapshot_ui.research.dialog = Some(Dialog {
            stage: Stage::Creating,
            previous: app.root_focus.clone(),
            cancel: cx.focus_handle(),
            confirm: cx.focus_handle(),
        });
        assert!(!app.on_window_should_close(window, cx));
        app.confirm_research_copy(window, cx);
        app.load_project(fixture.data.clone(), cx);
        assert!(matches!(stage(app), Some(Stage::Creating)));
        assert_eq!(app.snapshot_generation, generation);
        assert!(app.open_error.is_none());
        assert_eq!(app.snapshot_ui.research.request, 0);
    });
}

#[test]
fn copy_difference_beyond_the_normal_preview_limit_keeps_real_line_numbers() {
    let prefix = "unchanged\n".repeat(DIFF_LINE_LIMIT + 99);
    let Stage::Difference {
        rows, truncated, ..
    } = difference::changed_lines(SnapshotPair {
        path: "code/ddpm.py".into(),
        current: format!("{prefix}steps - 2\n"),
        snapshot: format!("{prefix}steps - 1\n"),
    })
    else {
        panic!("missing diff")
    };
    assert!(!truncated);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].current.as_ref().unwrap().0, DIFF_LINE_LIMIT + 100);
    assert_eq!(rows[0].snapshot.as_ref().unwrap().0, DIFF_LINE_LIMIT + 100);
}
