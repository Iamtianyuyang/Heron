use std::fs;

use gpui::TestAppContext;

use super::*;
use crate::app::tests::{click, pump_visual_until, setup_pdf_project, setup_project};

mod search;

#[gpui::test]
fn paired_tree_switch_clears_only_the_previous_save_notice(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::write(fixture.project.join("src/other.py"), "other()\n").unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    view.simulate_input("# saved ");
    view.simulate_keystrokes("ctrl-s");
    click(view, "tree-src/train.py");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.status.message, "已保存 src/train.py");
        assert_eq!(app.status.tone.color(), OK);
    });
    click(view, "tree-src/other.py");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, "src/other.py");
        assert_eq!(app.status.message, "就绪");
        assert!(app.status.tone == Tone::Info);
    });
    view.simulate_input("# draft ");
    click(view, "tree-src/train.py");
    app.read_with(&*view, |app, _| {
        assert!(app.has_parked_source_draft("src/other.py"));
        assert!(app.status.message.contains("src/other.py 的未保存修改"));
    });
}

#[gpui::test]
fn switches_two_dirty_files_without_jumping_or_saving(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let source = fixture.project.join("src/train.py");
    let other = fixture.project.join("src/other.py");
    let original = fs::read_to_string(&source)
        .unwrap()
        .replace("return model(x, t)", "model(x,t)")
        .replace('\n', "\r\n")
        + &"pass\r\n".repeat(120);
    fs::write(&source, &original).unwrap();
    fs::write(&other, "other()\n").unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    view.simulate_keystrokes("ctrl-home");
    app.update_in(view, |app, window, cx| {
        app.replace_text_in_range(None, "# draft", window, cx);
    });
    view.simulate_keystrokes("shift-left shift-left");
    let offset = point(px(0.), px(-960.));
    let (selection, anchor, hash) = app.update_in(view, |app, _, cx| {
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.selection().start.line, 0);
        assert_ne!(editor.selection().start, editor.selection().end);
        app.editor_scroll.set_offset(offset);
        cx.notify();
        (
            editor.selection(),
            app.editor_anchor,
            editor.file_hash().to_owned(),
        )
    });
    view.run_until_parked();
    click(view, "tree-src/other.py");
    view.simulate_input("# second ");
    click(view, "tree-src/train.py");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().path, "theory/ddpm.md");
        assert_eq!(app.highlight, Some((3, 3)));
        assert_eq!(app.reading_pair.as_ref().unwrap().path, "src/train.py");
        assert!(app.has_parked_source_draft("src/other.py"));
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.selection(), selection);
        assert_eq!(app.editor_anchor, anchor);
        assert_eq!(editor.file_hash(), hash);
        assert!(app.editor_crlf && app.editor_error.is_none());
        assert_eq!(app.editor_scroll.offset(), offset);
        assert_eq!(editor.text(), format!("# draft{original}"));
    });
    assert_eq!(fs::read_to_string(&source).unwrap(), original);
    assert_eq!(fs::read_to_string(&other).unwrap(), "other()\n");
    view.simulate_keystrokes("ctrl-z");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), original);
    });
    view.simulate_keystrokes("ctrl-y ctrl-s");
    assert_eq!(
        fs::read_to_string(&source).unwrap(),
        format!("# draft{original}")
    );
    click(view, "desk-drafts");
    assert!(view.debug_bounds("desk-drafts").is_none());
    view.simulate_keystrokes("ctrl-s");
    assert_eq!(fs::read_to_string(other).unwrap(), "# second other()\n");
}

#[gpui::test]
fn protects_composition_aliases_and_failed_switches(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::write(fixture.project.join("src/other.py"), "other()\n").unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    view.simulate_input("# local ");
    app.update_in(view, |app, window, cx| {
        let text = app.editor.as_ref().unwrap().text();
        assert!(app.open_tree_source("src/./%74rain.py", window, cx));
        assert!(!app.open_tree_source("src/missing.py", window, cx));
        assert!(!app.open_tree_source("theory/ddpm.md", window, cx));
        assert!(!app.load_paired_source("src/other.py", Some(1), cx));
        assert!(!app.has_parked_source_drafts());
        assert_eq!(app.editor.as_ref().unwrap().text(), text);
        app.replace_and_mark_text_in_range(None, "初稿", Some(2..2), window, cx);
        assert!(!app.open_tree_source("src/other.py", window, cx));
        assert!(app.editor_marked_range.is_some());
        assert!(!app.has_parked_source_drafts());
        app.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
        assert!(app.open_tree_source("src/other.py", window, cx));
        assert!(app.has_parked_source_draft("src\\%74rain.py"));
        assert_eq!(app.has_parked_source_draft("SRC/TRAIN.PY"), cfg!(windows));
        assert!(!app.load_paired_source("src/train.py", Some(1), cx));
        assert!(app.open_tree_source("src/%74rain.py", window, cx));
        assert!(!app.has_parked_source_drafts());
        assert_eq!(app.reading_pair.as_ref().unwrap().path, "src/train.py");
        assert_eq!(app.editor.as_ref().unwrap().text(), text);
    });
}

#[gpui::test]
fn recovers_changed_and_missing_files_without_overwriting(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let source = fixture.project.join("src/train.py");
    let other = fixture.project.join("src/other.py");
    fs::write(&other, "other()\n").unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    app.update_in(view, |app, window, cx| {
        app.replace_text_in_range(None, "# local ", window, cx);
    });
    click(view, "tree-src/other.py");
    view.simulate_input("# second ");
    let original = fs::read_to_string(&source).unwrap();
    let changed = original.replace("model", "other");
    fs::write(&source, &changed).unwrap();
    click(view, "desk-drafts");
    assert!(view.debug_bounds("editor-error").is_some());
    view.simulate_keystrokes("ctrl-s");
    assert_eq!(fs::read_to_string(&source).unwrap(), changed);
    let error = app.read_with(&*view, |app, _| {
        assert!(app.editor.as_ref().unwrap().text().contains("# local "));
        app.editor_error.clone().unwrap()
    });
    click(view, "btn-reload-file");
    assert!(view.debug_bounds("btn-confirm-reload").is_some());
    fs::rename(&other, other.with_extension("moved")).unwrap();
    click(view, "desk-drafts");
    assert!(view.debug_bounds("editor-error").is_some());
    view.simulate_keystrokes("ctrl-s");
    assert!(!other.exists());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), "# second other()\n");
        assert!(app.editor.as_ref().unwrap().dirty());
    });
    click(view, "desk-drafts");
    assert!(view.debug_bounds("btn-confirm-reload").is_none());
    view.simulate_keystrokes("ctrl-z ctrl-s");
    app.read_with(&*view, |app, _| {
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert_eq!(app.editor.as_ref().unwrap().text(), original);
        assert_eq!(app.editor_error.as_ref(), Some(&error));
    });
    assert_eq!(fs::read_to_string(source).unwrap(), changed);
}

#[gpui::test]
fn full_queue_can_swap_without_evicting_edits(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let source = fixture.project.join("src/train.py");
    let original = fs::read_to_string(&source).unwrap();
    for index in 0..=LIMIT {
        fs::write(fixture.project.join(format!("src/{index}.py")), "pass\n").unwrap();
    }
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    app.update_in(view, |app, window, cx| {
        app.replace_text_in_range(None, "# first ", window, cx);
    });
    for index in 0..LIMIT {
        app.update_in(view, |app, window, cx| {
            assert!(app.open_tree_source(&format!("src/{index}.py"), window, cx));
        });
        view.run_until_parked();
        view.simulate_input(&format!("# {index} "));
    }
    app.update_in(view, |app, window, cx| {
        assert!(!app.open_tree_source(&format!("src/{LIMIT}.py"), window, cx));
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("# {} pass\n", LIMIT - 1)
        );
    });
    click(view, "desk-drafts");
    app.read_with(&*view, |app, _| {
        assert!(app.editor.as_ref().unwrap().text().contains("# first "));
        let drafts = &app.source_drafts.0;
        assert_eq!(drafts.len(), LIMIT);
        for (index, draft) in drafts.iter().enumerate() {
            assert_eq!(draft.path, format!("src/{index}.py"));
            assert_eq!(draft.editor.text(), format!("# {index} pass\n"));
        }
    });
    fs::write(&source, "external()\n").unwrap();
    view.simulate_keystrokes("ctrl-s ctrl-z");
    app.update_in(view, |app, window, cx| {
        assert!(app.editor_error.is_some());
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert_eq!(app.editor.as_ref().unwrap().text(), original);
        assert!(!app.open_tree_source(&format!("src/{LIMIT}.py"), window, cx));
        assert_eq!(app.reading_pair.as_ref().unwrap().path, "src/train.py");
        assert!(app.open_tree_source("src/0.py", window, cx));
        assert_eq!(app.source_drafts.0.len(), LIMIT);
        assert!(app.has_parked_source_draft("src/train.py"));
        assert!(app.guard_parked_source_drafts(cx));
        assert!(app.open_tree_source("src/train.py", window, cx));
        assert!(app.editor_error.is_some());
    });
    view.simulate_keystrokes("ctrl-y");
    app.read_with(&*view, |app, _| {
        assert!(app.editor.as_ref().unwrap().text().contains("# first "));
    });
    assert_eq!(fs::read_to_string(source).unwrap(), "external()\n");
}

#[gpui::test]
fn preserves_pdf_scroll_and_blocks_a_pending_box(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    fs::write(fixture.project.join("src/other.py"), "other()\n").unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(640.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    view.simulate_input("# draft ");
    drag_box(view);
    let offset = point(px(0.), px(-32.));
    app.update_in(view, |app, window, cx| {
        assert!(!app.open_tree_source("src/other.py", window, cx));
        assert!(app.paper_box_active());
        app.clear_paper_box();
        app.paired_pdf_scroll().unwrap().set_offset(offset);
        cx.notify();
    });
    view.run_until_parked();
    click(view, "tree-src/other.py");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.paired_pdf_scroll().unwrap().offset(), offset);
    });
    click(view, "desk-drafts");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().path, "papers/fixture.pdf");
        assert_eq!(app.paired_pdf_scroll().unwrap().offset(), offset);
        assert!(app.editor.as_ref().unwrap().text().contains("# draft "));
    });
}
