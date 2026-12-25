use super::*;
use crate::app::reading_pair::tests::locked::{paired, PAPER};
use crate::app::tests::{click, pump_visual_until, setup_pdf_project, Fixture};
use gpui::{TestAppContext, VisualTestContext};
use std::fs;

fn close(app: &Entity<HeronApp>, view: &mut VisualTestContext) {
    pump_visual_until(view, app, |app| {
        !app.reading_write_pending() && !app.session.as_ref().unwrap().preferences_pending()
    });
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap()
    });
}

fn connect(app: &Entity<HeronApp>, view: &mut VisualTestContext) {
    drag_box(view);
    click(view, "desk-connect");
    pump_visual_until(view, app, |app| app.page_links().next().is_some());
}

fn reopen<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<HeronApp>, &'a mut VisualTestContext) {
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    (app, view)
}

#[gpui::test]
fn source_save_updates_the_baseline_and_dirty_return_preserves_the_real_pair(
    cx: &mut TestAppContext,
) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let before = app.read_with(&*view, |app, _| {
        app.editor.as_ref().unwrap().file_hash().to_owned()
    });
    view.simulate_input("edited ");
    click(view, "desk-return");
    app.read_with(&*view, |app, _| {
        assert!(app.editor.as_ref().unwrap().dirty());
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .reading_pair(PAPER)
            .unwrap()
            .source
            .is_some());
    });
    click(view, "btn-save");
    close(&app, view);
    for _ in 0..2 {
        let (app, view) = reopen(cx, &fixture);
        assert!(view.debug_bounds("editor-scroll").is_some());
        app.read_with(&*view, |app, _| {
            let editor = app.editor.as_ref().unwrap();
            assert!(editor.text().contains("edited "));
            assert!(!editor.dirty());
            assert_ne!(editor.file_hash(), before.as_str());
            let choice = app.session.as_ref().unwrap().reading_pair(PAPER).unwrap();
            assert_eq!(choice.source.as_ref().unwrap().1, editor.file_hash());
        });
        close(&app, view);
    }
}

#[gpui::test]
fn stale_or_missing_source_never_reopens_through_a_residual_link_or_namesake(
    cx: &mut TestAppContext,
) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    connect(&app, view);
    let original = app.read_with(&*view, |app, _| {
        assert!(app.selected_link.is_some());
        app.session
            .as_ref()
            .unwrap()
            .reading_pair(PAPER)
            .unwrap()
            .clone()
    });
    close(&app, view);
    let source = fixture.project.join("src/train.py");
    let alternate = fixture.project.join("code/train.py");
    fs::create_dir(fixture.project.join("code")).unwrap();
    fs::copy(&source, &alternate).unwrap();
    fs::write(&source, "replacement").unwrap();
    for missing in [false, true] {
        if missing {
            fs::rename(&source, fixture.project.join("src/moved.py")).unwrap();
        }
        let (app, view) = reopen(cx, &fixture);
        assert!(view.debug_bounds("editor-scroll").is_none());
        app.read_with(&*view, |app, _| {
            assert!(app.reading_pair.is_none());
            assert_eq!(
                app.session.as_ref().unwrap().reading_pair(PAPER),
                Some(&original)
            );
        });
        close(&app, view);
    }
    fs::copy(&alternate, &source).unwrap();
    let (app, view) = reopen(cx, &fixture);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, "src/train.py")
    });
}

#[gpui::test]
fn a_replaced_paper_cannot_borrow_the_previous_pair(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    close(&app, view);
    let document = fixture.project.join(PAPER);
    let mut updated = fs::read(&document).unwrap();
    updated.extend_from_slice(b"\n% changed PDF\n");
    fs::write(&document, updated).unwrap();
    let (app, view) = reopen(cx, &fixture);
    app.read_with(&*view, |app, _| {
        assert!(app.reading_pair.is_none());
        let original = app.session.as_ref().unwrap().reading_pair(PAPER).unwrap();
        assert_ne!(
            app.document.as_ref().unwrap().pdf_digest.as_ref(),
            Some(&original.pdf_digest)
        );
    });
}

#[gpui::test]
fn reading_only_wins_over_a_real_saved_link_and_explicit_open_still_works(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    connect(&app, view);
    let selected = app.read_with(&*view, |app, _| app.selected_link.clone().unwrap());
    click(view, "desk-return");
    close(&app, view);
    let (app, view) = reopen(cx, &fixture);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_link.as_ref(), Some(&selected));
        assert!(app.reading_pair.is_none());
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .reading_pair(PAPER)
            .unwrap()
            .source
            .is_none());
    });
    click(view, "desk-edit-source");
    assert!(view.debug_bounds("editor-scroll").is_some());
    close(&app, view);
    let (app, view) = reopen(cx, &fixture);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, "src/train.py")
    });
}

#[gpui::test]
fn a_verified_link_takes_precedence_without_overwriting_another_explicit_choice(
    cx: &mut TestAppContext,
) {
    let fixture = setup_pdf_project(false);
    let alternate = "src/other.py";
    fs::write(fixture.project.join(alternate), "# independent source\n").unwrap();
    let (app, view, _) = paired(cx, &fixture);
    connect(&app, view);
    app.update_in(view, |app, window, cx| {
        assert!(app.open_tree_source(alternate, window, cx))
    });
    let selected = app.read_with(&*view, |app, _| app.selected_link.clone().unwrap());
    close(&app, view);
    let (app, view) = reopen(cx, &fixture);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_link.as_ref(), Some(&selected));
        assert_eq!(app.reading_pair.as_ref().unwrap().path, "src/train.py");
        let choice = app.session.as_ref().unwrap().reading_pair(PAPER).unwrap();
        assert_eq!(choice.source.as_ref().unwrap().0, alternate);
    });
}

#[gpui::test]
fn recovered_draft_keeps_its_text_and_does_not_change_the_saved_disk_identity(
    cx: &mut TestAppContext,
) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    close(&app, view);
    let mut session = open_project(&fixture.project, &fixture.data).unwrap();
    let choice = session.reading_pair(PAPER).unwrap().clone();
    let (path, hash) = choice.source.as_ref().unwrap();
    let original = fs::read(fixture.project.join(path)).unwrap();
    let draft = heron_app::SourceDraft {
        base_hash: hash.clone(),
        encoding: "utf-8".into(),
        text: "# unsaved draft".into(),
    };
    session
        .prepare_source_draft(path)
        .unwrap()
        .run(Some(draft.clone()))
        .unwrap();
    session.close().unwrap();
    let (app, view) = reopen(cx, &fixture);
    app.read_with(&*view, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert!(editor.dirty());
        assert_eq!(editor.text(), draft.text);
        assert_eq!(
            app.session.as_ref().unwrap().reading_pair(PAPER),
            Some(&choice)
        );
        assert_eq!(fs::read(fixture.project.join(path)).unwrap(), original);
    });
}
