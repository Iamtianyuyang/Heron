use std::fs;

use gpui::{size, Entity, KeyDownEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext};
use heron_editor::{Position, TextRange};

use super::*;
use crate::app::reading_pair::{drag_box, page_loaded};
use crate::app::tests::{click, pump_visual_until, setup_pdf_project, Fixture};

fn delete_event(key: &'static str, held: bool) -> KeyDownEvent {
    KeyDownEvent {
        keystroke: Keystroke::parse(key).unwrap(),
        is_held: held,
        prefer_character_input: false,
    }
}

fn revision(app: &HeronApp) -> u64 {
    app.session.as_ref().unwrap().state().registry_revision
}

fn wait_saved(view: &mut VisualTestContext, app: &Entity<HeronApp>) {
    pump_visual_until(view, app, |app| !app.paper_box_active());
}

fn open(cx: &mut TestAppContext) -> (Fixture, Entity<HeronApp>, &mut VisualTestContext) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    (fixture, app, view)
}

fn select_code_block(view: &mut VisualTestContext, app: &Entity<HeronApp>, line: u32) -> String {
    app.update_in(view, |app, _, cx| app.jump_to_source_line(line, cx));
    view.run_until_parked();
    click(view, "desk-code-block");
    wait_saved(view, app);
    app.read_with(&*view, |app, _| {
        let blocks = &app.session.as_ref().unwrap().registry().file.code_blocks;
        let block = blocks.last().expect("created source block");
        assert!(app.selected_code_block_delete_ready());
        block.id.clone()
    })
}

#[test]
fn selected_block_delete_key_rejects_modifiers_repeat_and_other_keys() {
    let none = Modifiers::none();
    assert_eq!(
        selected_block_delete_key("Backspace", none, false),
        Some(SelectedBlockDeleteKey::Backspace)
    );
    assert_eq!(
        selected_block_delete_key("Delete", none, false),
        Some(SelectedBlockDeleteKey::Delete)
    );
    assert_eq!(selected_block_delete_key("delete", none, true), None);
    assert_eq!(selected_block_delete_key("enter", none, false), None);
    for modifiers in [
        Modifiers {
            control: true,
            ..none
        },
        Modifiers { alt: true, ..none },
        Modifiers {
            shift: true,
            ..none
        },
        Modifiers {
            platform: true,
            ..none
        },
    ] {
        assert_eq!(
            selected_block_delete_key("delete", modifiers, false),
            None,
            "{modifiers:?}"
        );
    }
}

#[test]
fn selected_block_delete_guard_requires_every_safe_precondition() {
    let key = Some(SelectedBlockDeleteKey::Delete);
    let ready = SelectedBlockDeleteState {
        eligible_block: true,
        ..Default::default()
    };
    assert!(selected_block_delete_input_allowed(key, ready));
    assert!(selected_block_delete_allowed(key, ready));
    assert!(!selected_block_delete_allowed(None, ready));
    for blocked in [
        SelectedBlockDeleteState {
            composing: true,
            ..ready
        },
        SelectedBlockDeleteState {
            text_focused: true,
            ..ready
        },
        SelectedBlockDeleteState {
            overlay_open: true,
            ..ready
        },
        SelectedBlockDeleteState {
            gesture_active: true,
            ..ready
        },
        SelectedBlockDeleteState {
            pending_write: true,
            ..ready
        },
    ] {
        assert!(
            !selected_block_delete_input_allowed(key, blocked),
            "{blocked:?}"
        );
        assert!(!selected_block_delete_allowed(key, blocked), "{blocked:?}");
    }
    for refusal_only in [
        SelectedBlockDeleteState {
            parked_drafts: true,
            ..ready
        },
        SelectedBlockDeleteState {
            eligible_block: false,
            ..ready
        },
    ] {
        assert!(selected_block_delete_input_allowed(key, refusal_only));
        assert!(!selected_block_delete_allowed(key, refusal_only));
    }
}

#[test]
fn selected_block_delete_warning_notifies_only_when_the_status_changes() {
    let mut status = Status::ready();
    assert!(apply_selected_block_delete_warning(
        &mut status,
        "关联仍存在".into()
    ));
    assert!(status.tone == Tone::Warn);
    assert_eq!(status.message, "关联仍存在");
    assert!(!apply_selected_block_delete_warning(
        &mut status,
        "关联仍存在".into()
    ));
    assert!(status.tone == Tone::Warn);
    assert_eq!(status.message, "关联仍存在");
    assert!(apply_selected_block_delete_warning(
        &mut status,
        "请先保存草稿".into()
    ));
    assert!(status.tone == Tone::Warn);
    assert_eq!(status.message, "请先保存草稿");
}

#[gpui::test]
fn selected_standalone_block_deletes_and_restores_without_editing_source(cx: &mut TestAppContext) {
    let (fixture, app, view) = open(cx);
    let id = select_code_block(view, &app, 4);
    let source = fixture.project.join("src/train.py");
    let original = fs::read(&source).unwrap();
    let (before, revision_before) = app.read_with(&*view, |app, _| {
        assert!(
            app.selected_code_block_delete_ready(),
            "{}",
            app.status.message
        );
        (
            app.session.as_ref().unwrap().registry().file.clone(),
            revision(app),
        )
    });
    let event = delete_event("delete", false);
    let handled = app.update_in(view, |app, window, cx| {
        window.focus(&app.root_focus, cx);
        app.handle_selected_code_block_delete_key(&event, window, cx)
    });
    assert!(handled);
    app.read_with(&*view, |app, _| {
        assert!(!app.selected_code_block_delete_ready());
        assert_eq!(revision(app), revision_before + 1, "{}", app.status.message);
        assert!(app.status.tone == Tone::Success);
        assert_eq!(app.selected_code_id(), None);
        let file = &app.session.as_ref().unwrap().registry().file;
        assert!(file.code_blocks.iter().all(|block| block.id != id));
        assert_eq!(file.links, before.links);
        assert_eq!(file.regions, before.regions);
    });
    assert_eq!(fs::read(&source).unwrap(), original);
    click(view, "btn-undo");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.session.as_ref().unwrap().registry().file, before);
        assert_eq!(app.selected_code_id(), Some(id.as_str()));
        assert!(app.selected_code_block_delete_ready());
    });
}

#[gpui::test]
fn delete_key_leaves_editor_text_selection_and_dirty_block_alone(cx: &mut TestAppContext) {
    let (_fixture, app, view) = open(cx);
    let id = select_code_block(view, &app, 4);
    let (before, revision_before) = app.read_with(&*view, |app, _| {
        (
            app.session.as_ref().unwrap().registry().file.clone(),
            revision(app),
        )
    });
    let (status_tone, status_message) = app.read_with(&*view, |app, _| {
        (app.status.tone.clone(), app.status.message.clone())
    });
    app.update_in(view, |app, _, cx| {
        app.editor
            .as_mut()
            .unwrap()
            .set_selection(TextRange {
                start: Position { line: 0, column: 0 },
                end: Position { line: 0, column: 1 },
            })
            .unwrap();
        app.select_code_block(Some(id.clone()));
        cx.notify();
    });
    let event = delete_event("delete", false);
    let handled = app.update_in(view, |app, window, cx| {
        window.focus(&app.root_focus, cx);
        app.handle_selected_code_block_delete_key(&event, window, cx)
    });
    assert!(!handled);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), revision_before);
        assert_eq!(app.session.as_ref().unwrap().registry().file, before);
        assert!(app.status.tone == status_tone);
        assert_eq!(app.status.message, status_message);
        assert!(app.selected_code_block_delete_ready());
    });
    app.update_in(view, |app, _, cx| {
        let editor = app.editor.as_mut().unwrap();
        editor
            .set_selection(TextRange::cursor(Position { line: 0, column: 0 }))
            .unwrap();
        editor.replace_selection("dirty").unwrap();
        app.select_code_block(Some(id.clone()));
        cx.notify();
    });
    let handled = app.update_in(view, |app, window, cx| {
        window.focus(&app.root_focus, cx);
        app.handle_selected_code_block_delete_key(&event, window, cx)
    });
    assert!(!handled);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), revision_before);
        assert_eq!(app.session.as_ref().unwrap().registry().file, before);
    });
}

#[gpui::test]
fn delete_key_does_not_remove_a_linked_code_block(cx: &mut TestAppContext) {
    let (fixture, app, view) = open(cx);
    let id = select_code_block(view, &app, 4);
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, &app);
    let source = fixture.project.join("src/train.py");
    let original = fs::read(&source).unwrap();
    let (before, revision_before, selected_region, selected_link) =
        app.read_with(&*view, |app, _| {
            assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 2);
            (
                app.session.as_ref().unwrap().registry().file.clone(),
                revision(app),
                app.selected_region.clone(),
                app.selected_link.clone(),
            )
        });
    app.update_in(view, |app, _, cx| {
        app.editor
            .as_mut()
            .unwrap()
            .set_selection(TextRange {
                start: Position { line: 0, column: 0 },
                end: Position { line: 0, column: 1 },
            })
            .unwrap();
        app.select_code_block(Some(id.clone()));
        cx.notify();
    });
    let (status_tone, status_message) = app.read_with(&*view, |app, _| {
        (app.status.tone.clone(), app.status.message.clone())
    });
    let event = delete_event("backspace", false);
    let handled = app.update_in(view, |app, window, cx| {
        window.focus(&app.root_focus, cx);
        assert!(!app.selected_code_block_delete_ready());
        app.handle_selected_code_block_delete_key(&event, window, cx)
    });
    assert!(!handled);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), revision_before);
        assert_eq!(app.session.as_ref().unwrap().registry().file, before);
        assert!(app.status.tone == status_tone);
        assert_eq!(app.status.message, status_message);
        assert_eq!(app.selected_code_id(), Some(id.as_str()));
        assert_eq!(app.selected_region, selected_region);
        assert_eq!(app.selected_link, selected_link);
        assert_ne!(
            app.editor.as_ref().unwrap().selection(),
            TextRange::cursor(Position { line: 0, column: 0 })
        );
    });
    assert_eq!(fs::read(&source).unwrap(), original);
    let root_selection = TextRange::cursor(Position { line: 3, column: 0 });
    app.update_in(view, |app, window, cx| {
        app.editor
            .as_mut()
            .unwrap()
            .set_selection(root_selection)
            .unwrap();
        app.select_code_block(Some(id.clone()));
        window.focus(&app.root_focus, cx);
    });
    let handled = app.update_in(view, |app, window, cx| {
        assert!(!app.has_parked_source_drafts());
        assert!(!app.inline_actions_open());
        assert!(!app.paper_box_active());
        assert_eq!(app.editor.as_ref().unwrap().selection(), root_selection);
        app.handle_selected_code_block_delete_key(&event, window, cx)
    });
    assert!(!handled);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), revision_before);
        assert_eq!(app.session.as_ref().unwrap().registry().file, before);
        assert!(app.status.tone == Tone::Warn);
        assert_eq!(
            app.status.message,
            "此代码块仍有关联，请先断开连线或解除参数配对。"
        );
        assert_eq!(app.selected_code_id(), Some(id.as_str()));
        assert_eq!(app.selected_region, selected_region);
        assert_eq!(app.selected_link, selected_link);
        assert_eq!(app.editor.as_ref().unwrap().selection(), root_selection);
    });
    assert_eq!(fs::read(&source).unwrap(), original);
    app.update_in(view, |app, _, cx| app.undo_action(cx));
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), revision_before + 1);
        assert_ne!(app.session.as_ref().unwrap().registry().file, before);
    });
    app.update_in(view, |app, _, cx| app.redo_action(cx));
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), revision_before + 2);
        assert_eq!(app.session.as_ref().unwrap().registry().file, before);
    });
}
