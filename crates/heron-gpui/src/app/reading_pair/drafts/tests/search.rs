use super::*;
use crate::app::reading_pair::tests::click_page;
use gpui::VisualTestContext;

const TRAIN: &str = "src/train.py";
const OTHER: &str = "src/other.py";
const CONTENTS: &str = "# test\r\nprobe_beta(1)\r\n# step\r\nprobe_beta(2)\r\n";

fn search(app: &Entity<HeronApp>, view: &mut VisualTestContext, query: &str) {
    view.simulate_keystrokes("ctrl-shift-f");
    assert!(app.read_with(&*view, |app, _| app.search_open));
    view.simulate_input(query);
    pump_visual_until(view, app, |app| !app.search_loading);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.search_query, query);
        assert!(app.search_error.is_none());
        assert!(!app.search_results.is_empty(), "no result for {query}");
    });
}

#[gpui::test]
fn failed_pdf_keeps_both_drafts_available_to_search_and_switching(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let paper = fixture.project.join("broken.pdf");
    let valid = fixture.project.join("papers/fixture.pdf");
    let first = fixture.project.join(TRAIN);
    let second = fixture.project.join(OTHER);
    let original = fs::read_to_string(&first).unwrap();
    fs::write(&paper, b"broken").unwrap();
    fs::write(&second, CONTENTS).unwrap();
    fs::write(fixture.project.join("src/fresh.py"), "fresh()\n").unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, window, cx| {
        app.open_document("broken.pdf", cx);
        assert!(app.open_tree_source(TRAIN, window, cx));
        app.replace_text_in_range(None, "# 甲草稿 ", window, cx);
        assert!(app.open_tree_source(OTHER, window, cx));
        app.replace_text_in_range(None, "# 乙草稿 ", window, cx);
        assert!(app.has_parked_source_draft(TRAIN));
    });
    pump_visual_until(view, &app, |app| {
        app.document.as_ref().unwrap().error.is_some()
    });
    app.update_in(view, |app, window, cx| {
        assert!(!app.open_tree_source("src/fresh.py", window, cx));
        assert!(!app.load_paired_source(TRAIN, None, cx));
        app.editor_marked_range = Some(0..1);
        assert!(!app.open_tree_source(TRAIN, window, cx));
        assert_eq!(app.editor_marked_range, Some(0..1));
        app.editor_marked_range = None;
    });
    click(view, "desk-drafts");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, TRAIN);
        assert!(app.editor.as_ref().unwrap().text().contains("甲草稿"));
        assert!(app.has_parked_source_draft(OTHER));
    });
    search(&app, view, "乙草稿");
    view.simulate_keystrokes("enter");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, OTHER);
        assert!(app.editor.as_ref().unwrap().text().contains("乙草稿"));
        assert!(app.has_parked_source_draft(TRAIN));
        assert!(app.document.as_ref().unwrap().error.is_some());
    });
    search(&app, view, "乙草稿");
    view.simulate_keystrokes("enter");
    click(view, "desk-drafts");
    view.simulate_keystrokes("shift-left shift-left");
    let (generation, selection) = app.read_with(&*view, |app, _| {
        let selection = app.editor.as_ref().unwrap().selection();
        assert_ne!(selection.start, selection.end);
        (app.pdf_generation, selection)
    });
    let check_first = |app: &HeronApp| {
        assert_eq!(app.document.as_ref().unwrap().path, "broken.pdf");
        assert_eq!(app.reading_pair.as_ref().unwrap().path, TRAIN);
        let editor = app.editor.as_ref().unwrap();
        assert!(editor.dirty());
        assert_eq!(editor.text(), format!("# 甲草稿 {original}"));
        assert_eq!(editor.selection(), selection);
        assert!(app.has_parked_source_draft(OTHER));
    };
    app.read_with(&*view, |app, _| check_first(app));
    assert!(view.debug_bounds("desk-pair-inspector").is_none());
    click(view, "desk-toggle-inspector");
    click(view, "pair-inspector-retry");
    pump_visual_until(view, &app, |app| {
        app.pdf_generation != generation && app.pdf_open_error().is_some()
    });
    app.read_with(&*view, |app, _| check_first(app));
    fs::copy(valid, &paper).unwrap();
    click(view, "pdf-open-retry");
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    app.read_with(&*view, |app, _| {
        check_first(app);
        assert!(app.document.as_ref().unwrap().error.is_none());
    });
    assert!(view.debug_bounds("pdf-open-retry").is_none());
    search(&app, view, "乙草稿");
    view.simulate_keystrokes("enter");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, OTHER);
        let editor = app.editor.as_ref().unwrap();
        assert!(editor.dirty());
        assert_eq!(editor.text(), format!("# 乙草稿 {CONTENTS}"));
        assert!(app.has_parked_source_draft(TRAIN));
        assert!(page_loaded(app, 0));
    });
    click(view, "desk-drafts");
    app.read_with(&*view, |app, _| check_first(app));
    assert_eq!(fs::read_to_string(first).unwrap(), original);
    assert_eq!(fs::read_to_string(second).unwrap(), CONTENTS);
}

#[gpui::test]
fn search_switches_only_the_source_and_follows_unsaved_lines(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let train = fixture.project.join(TRAIN);
    let original = fs::read_to_string(&train).unwrap();
    let other = fixture.project.join(OTHER);
    fs::write(&other, CONTENTS).unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    app.update_in(view, |app, _, cx| assert!(app.go_to_pdf_page(3, cx)));
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    let offset = point(px(0.), px(-32.));
    app.update_in(view, |app, _, cx| {
        app.paired_pdf_scroll().unwrap().set_offset(offset);
        cx.notify();
    });
    view.simulate_keystrokes("ctrl-home");
    view.simulate_input("# 临时稿\n");
    let divider = view.debug_bounds("desk-split").unwrap();
    search(&app, view, "probe_beta");
    view.simulate_keystrokes("escape");
    app.read_with(&*view, |app, _| {
        assert!(!app.search_open);
        assert_eq!(app.reading_pair.as_ref().unwrap().path, TRAIN);
        assert!(!app.has_parked_source_drafts());
    });
    search(&app, view, "probe_beta");
    view.simulate_keystrokes("down enter");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, OTHER);
        assert!(app.has_parked_source_draft(TRAIN));
        assert_eq!(app.editor_cursor_position().unwrap().line, 3);
        assert!(page_loaded(app, 3));
        assert_eq!(app.paired_pdf_scroll().unwrap().offset(), offset);
    });
    assert_eq!(view.debug_bounds("desk-split").unwrap(), divider);
    view.simulate_input("# 本地 ");
    search(&app, view, "source line 5");
    view.simulate_keystrokes("enter");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, TRAIN);
        assert!(app.has_parked_source_draft(OTHER));
        assert_eq!(app.editor_cursor_position().unwrap().line, 5);
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("# 临时稿\n{original}")
        );
    });
    search(&app, view, "临时稿");
    view.simulate_keystrokes("enter");
    assert_eq!(
        app.read_with(&*view, |app, _| app.editor_cursor_position().unwrap().line),
        0
    );
    view.simulate_keystrokes("ctrl-z");
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("# 临时稿{original}")
        );
    });
    view.simulate_keystrokes("ctrl-z");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), format!("# {original}"));
    });
    view.simulate_keystrokes("ctrl-z");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), original)
    });
    search(&app, view, "本地");
    view.simulate_keystrokes("enter");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, OTHER);
        assert_eq!(app.editor_cursor_position().unwrap().line, 3);
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            CONTENTS.replace("probe_beta(2)", "# 本地 probe_beta(2)")
        );
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 1);
        assert!(page_loaded(app, 3));
        assert_eq!(app.paired_pdf_scroll().unwrap().offset(), offset);
    });
    assert_eq!(fs::read_to_string(train).unwrap(), original);
    assert_eq!(fs::read_to_string(other).unwrap(), CONTENTS);
}

#[gpui::test]
fn undone_conflicts_keep_redo_across_search_and_tree_without_trapping_close(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let train = fixture.project.join(TRAIN);
    let other = fixture.project.join(OTHER);
    let original = fs::read_to_string(&train).unwrap();
    fs::write(&other, CONTENTS).unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    view.simulate_keystrokes("ctrl-home");
    app.update_in(view, |app, window, cx| {
        app.replace_text_in_range(None, "# local ", window, cx);
    });
    fs::write(&train, "external()\n").unwrap();
    view.simulate_keystrokes("ctrl-s ctrl-z");
    let error = app.read_with(&*view, |app, _| {
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert_eq!(app.editor.as_ref().unwrap().text(), original);
        app.editor_error.clone().unwrap()
    });
    search(&app, view, "external()");
    view.simulate_keystrokes("enter");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, TRAIN);
        assert_eq!(app.editor_error.as_ref(), Some(&error));
        assert!(app.status.message.contains("重新载入"));
        assert!(app.status.message.contains("重新搜索"));
        assert!(!app.status.message.contains("草稿"));
    });
    search(&app, view, "probe_beta");
    view.simulate_keystrokes("enter");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, OTHER);
        assert!(app.has_parked_source_draft(TRAIN));
        assert!(app.editor_error.is_none());
        assert!(!app.status.message.contains("未保存"));
    });
    click_page(view, "btn-view-snapshots");
    app.update_in(view, |app, window, cx| {
        assert_eq!(app.center_view, CenterView::Snapshots);
        assert!(app.snapshot_has_draft_for(TRAIN));
        assert!(!app.snapshot_has_draft_for(OTHER));
        app.capture_project_snapshot(window, cx);
        assert!(!app.snapshot_ui.capturing);
        assert!(app.snapshot_ui.base.is_none());
        assert!(app.status.tone == Tone::Warn);
        let message = app.snapshot_ui.error.as_deref().unwrap();
        assert_eq!(message, app.status.message);
        assert!(message.contains("待核对") && message.contains("文档") && message.contains("草稿"));
        assert!(!message.contains(OTHER) && !message.contains("请保存"));
    });
    click_page(view, "btn-view-document");
    assert!(view.debug_bounds("desk-drafts").is_some());
    app.update_in(view, |app, window, _| {
        assert_eq!(app.center_view, CenterView::Document);
        assert_eq!(app.reading_pair.as_ref().unwrap().path, OTHER);
        assert!(app.editor_focus.is_focused(window));
    });
    search(&app, view, "external()");
    app.read_with(&*view, |app, _| {
        assert!(matches!(
            app.search_results.first(),
            Some(SearchResult::Content(hit)) if hit.path == TRAIN && hit.line == 1 && hit.matched == "external()"
        ));
    });
    view.simulate_keystrokes("enter");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, OTHER);
        assert_eq!(app.editor_cursor_position().unwrap().line, 1);
        assert!(app.status.message.contains("草稿"));
        assert!(app.status.message.contains("重新载入"));
        assert!(app.status.message.contains("重新搜索"));
        assert!(app.has_parked_source_draft(TRAIN));
    });
    click(view, "tree-src/other.py");
    view.simulate_keystrokes("ctrl-home");
    app.update_in(view, |app, window, cx| {
        app.replace_text_in_range(None, "# other ", window, cx);
    });
    let moved = other.with_extension("moved");
    fs::rename(&other, &moved).unwrap();
    view.simulate_keystrokes("ctrl-s ctrl-z");
    app.read_with(&*view, |app, _| {
        assert!(app.editor_error.is_some());
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert_eq!(app.editor.as_ref().unwrap().text(), CONTENTS);
    });
    click(view, "tree-src/train.py");
    app.update_in(view, |app, _, cx| {
        assert!(app.has_parked_source_draft(OTHER));
        assert_eq!(app.editor_error.as_ref(), Some(&error));
        assert_eq!(app.editor.as_ref().unwrap().text(), original);
        assert!(!app.status.message.contains("未保存"));
        assert!(!app.guard_source_draft(cx));
        assert!(!app.guard_window_buffers(cx));
    });
    view.simulate_keystrokes("ctrl-y ctrl-s");
    app.update_in(view, |app, _, cx| {
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("# local {original}")
        );
        assert!(app.guard_source_draft(cx));
    });
    click(view, "desk-drafts");
    app.update_in(view, |app, _, cx| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, OTHER);
        assert!(app.editor_error.is_some());
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert!(app.guard_parked_source_drafts(cx));
        assert!(app.guard_window_buffers(cx));
    });
    view.simulate_keystrokes("ctrl-y ctrl-s");
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("# other {CONTENTS}")
        );
    });
    assert_eq!(fs::read_to_string(train).unwrap(), "external()\n");
    assert!(!other.exists());
    assert_eq!(fs::read_to_string(moved).unwrap(), CONTENTS);
}

#[gpui::test]
fn explicit_search_line_wins_over_a_verified_markdown_link(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let train = fixture.project.join(TRAIN);
    let contents = fs::read_to_string(&train).unwrap();
    fs::write(&train, contents.replace("return model(x, t)", "model(x,t)")).unwrap();
    fs::write(fixture.project.join(OTHER), CONTENTS).unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    let selected = app.read_with(&*view, |app, _| app.selected_link.clone().unwrap());
    search(&app, view, "probe_beta");
    view.simulate_keystrokes("enter");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().path, "theory/ddpm.md");
        assert_eq!(app.reading_pair.as_ref().unwrap().path, OTHER);
        assert_eq!(app.editor_cursor_position().unwrap().line, 1);
    });
    search(&app, view, "source line 6");
    view.simulate_keystrokes("enter");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_link.as_ref(), Some(&selected));
        assert_eq!(app.highlight, Some((3, 3)));
        assert_eq!(app.reading_pair.as_ref().unwrap().path, TRAIN);
        assert_eq!(app.editor_cursor_position().unwrap().line, 5);
    });
}

#[gpui::test]
fn recovered_source_needs_a_fresh_search_after_a_line_shift(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let other = fixture.project.join(OTHER);
    fs::write(&other, CONTENTS).unwrap();
    let mut session = open_project(&fixture.project, &fixture.data).unwrap();
    let editor = EditorDocument::open_project(&session, OTHER).unwrap();
    let recovered = format!("# pending\r\n{CONTENTS}");
    session
        .prepare_source_draft(OTHER)
        .unwrap()
        .run(Some(heron_app::SourceDraft {
            base_hash: editor.file_hash().to_string(),
            encoding: editor.encoding().name().into(),
            text: recovered.clone(),
        }))
        .unwrap();
    session.close().unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    search(&app, view, "probe_beta");
    view.simulate_keystrokes("enter");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, OTHER);
        assert_eq!(app.editor.as_ref().unwrap().text(), recovered);
        assert!(app.editor.as_ref().unwrap().dirty());
        assert_eq!(app.editor_cursor_position().unwrap().line, 0);
        assert!(app.status.message.contains("重新搜索"));
    });
    search(&app, view, "probe_beta");
    view.simulate_keystrokes("enter");
    assert_eq!(
        app.read_with(&*view, |app, _| app.editor_cursor_position().unwrap().line),
        2
    );
    assert_eq!(fs::read_to_string(other).unwrap(), CONTENTS);
}

#[gpui::test]
fn stale_search_targets_and_a_pending_box_keep_the_pair(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let other = fixture.project.join(OTHER);
    let prefix = format!("İ标🙂{}", "n".repeat(302));
    fs::write(&other, format!("# test\r\n{prefix}probe_beta(1)\r\n")).unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    search(&app, view, "probe_beta");
    view.simulate_keystrokes("enter");
    app.read_with(&*view, |app, _| {
        assert!(app.paper_box_active());
        assert_eq!(app.reading_pair.as_ref().unwrap().path, TRAIN);
    });
    view.simulate_keystrokes("escape");
    search(&app, view, "probe_beta");
    fs::write(
        &other,
        format!("# test\r\n{prefix}now_gone(1)\r\nprobe_beta(1)\r\n"),
    )
    .unwrap();
    view.simulate_keystrokes("enter");
    app.read_with(&*view, |app, _| {
        assert!(app.status.tone == Tone::Warn);
        assert_eq!(app.reading_pair.as_ref().unwrap().path, TRAIN);
    });
    search(&app, view, "probe_beta");
    fs::rename(&other, other.with_extension("moved")).unwrap();
    view.simulate_keystrokes("enter");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, TRAIN);
        assert_eq!(app.document.as_ref().unwrap().path, "papers/fixture.pdf");
        assert!(!app.has_parked_source_drafts());
        assert!(app.status.tone == Tone::Error);
    });
    app.update_in(view, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, "初稿", Some(2..2), window, cx);
    });
    view.simulate_keystrokes("ctrl-shift-f");
    app.read_with(&*view, |app, _| {
        assert!(!app.search_open && app.editor_marked_range.is_some());
    });
}
