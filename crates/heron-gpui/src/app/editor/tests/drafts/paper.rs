use super::guards::activate_path;
use super::*;
use crate::app::tests::setup_pdf_project;

const MARKDOWN: &str = "theory/ddpm.md";
const PDF: &str = "papers/fixture.pdf";

#[gpui::test]
fn markdown_returns_either_draft_by_path_and_search(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture);
    let plain = PLAIN.repeat(140);
    fs::write(fixture.project.join(TEXT), &plain).unwrap();
    view.simulate_input("# 甲稿 ");
    view.simulate_keystrokes("shift-left shift-left");
    view.run_until_parked();
    let (state, selection) = app.read_with(&*view, |app, _| {
        (
            app.component.as_ref().unwrap().state.clone(),
            app.editor.as_ref().unwrap().selection(),
        )
    });
    click(view, "tree-src/scratch.txt");
    click(view, "btn-edit");
    view.simulate_input("乙稿 ");
    view.simulate_keystrokes("shift-left");
    let offset = point(px(0.), px(-960.));
    let (range, anchor) = app.update_in(view, |app, _, cx| {
        app.editor_scroll.set_offset(offset);
        cx.notify();
        (app.editor.as_ref().unwrap().selection(), app.editor_anchor)
    });
    view.run_until_parked();
    quick_open(view, &app, "ddpm.md");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().path, MARKDOWN);
        assert!(app.has_parked_source_draft(SOURCE) && app.has_parked_source_draft(TEXT));
    });
    assert!(view.debug_bounds("desk-drafts").is_some());
    click(view, "tree-src/scratch.txt");
    app.update_in(view, |app, window, _| {
        assert!(app.editor_focus.is_focused(window));
        assert_eq!(app.editor.as_ref().unwrap().selection(), range);
        assert_eq!(app.editor_anchor, anchor);
        assert_eq!(app.editor_scroll.offset(), offset);
        assert_eq!(app.editor.as_ref().unwrap().text(), format!("乙稿 {plain}"));
        assert!(!app.has_parked_source_draft(TEXT));
    });
    view.simulate_keystrokes("ctrl-z ctrl-y");
    quick_open(view, &app, "ddpm.md");
    app.update_in(view, |app, window, cx| {
        activate_path(app, "src/./%74rain.py", window, cx);
        assert!(app.component.as_ref().unwrap().state == state);
        assert!(state.read(cx).focus_handle(cx).is_focused(window));
        assert_eq!(app.editor.as_ref().unwrap().selection(), selection);
        assert!(!app.has_parked_source_draft(SOURCE));
    });
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), PYTHON);
    });
    view.simulate_keystrokes("ctrl-y");
    quick_open(view, &app, "ddpm.md");
    search::search(view, &app, "乙稿");
    view.simulate_keystrokes("enter");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().path, TEXT);
        assert!(app.has_parked_source_draft(SOURCE));
    });
    assert_eq!(
        fs::read_to_string(fixture.project.join(SOURCE)).unwrap(),
        PYTHON
    );
    assert_eq!(
        fs::read_to_string(fixture.project.join(TEXT)).unwrap(),
        plain
    );
}

#[gpui::test]
fn pdf_link_reuses_the_live_component_without_jumping_or_overwriting(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let other = "src/other.py";
    fs::write(fixture.project.join(other), "other()\n").unwrap();
    let (app, view) = workspace(cx, &fixture);
    view.simulate_input("# 甲 ");
    view.simulate_keystrokes("shift-left shift-left");
    view.run_until_parked();
    let (state, selection) = app.read_with(&*view, |app, _| {
        (
            app.component.as_ref().unwrap().state.clone(),
            app.editor.as_ref().unwrap().selection(),
        )
    });
    click(view, "tree-src/scratch.txt");
    click(view, "btn-edit");
    view.simulate_input("乙 ");
    fs::write(fixture.project.join(SOURCE), "external()\n").unwrap();
    quick_open(view, &app, "fixture.pdf");
    pump_visual_until(view, &app, |app| {
        app.document.as_ref().is_some_and(|doc| doc.pdf.is_some())
    });
    app.update_in(view, |app, window, cx| {
        assert!(app.load_paired_source("src/%74rain.py", Some(10), cx));
        assert!(app.open_paired_source(SOURCE, Some(10), window, cx));
        assert_eq!(app.document.as_ref().unwrap().path, PDF);
        assert!(app.component.as_ref().unwrap().state == state);
        assert!(state.read(cx).focus_handle(cx).is_focused(window));
        assert_eq!(app.editor.as_ref().unwrap().selection(), selection);
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("# 甲 {PYTHON}")
        );
        assert!(app.editor_error.is_some());
        assert!(!app.has_parked_source_draft(SOURCE));
        assert!(app.has_parked_source_draft(TEXT));
        assert!(app.open_paired_source(other, None, window, cx));
        assert_eq!(app.editor.as_ref().unwrap().text(), "other()\n");
        assert!(app.has_parked_source_draft(SOURCE));
    });
    view.simulate_input("# 丙 ");
    quick_open(view, &app, "train.py");
    app.update_in(view, |app, window, cx| {
        assert!(app.component.as_ref().unwrap().state == state);
        assert!(app.has_parked_source_draft(other));
        assert!(app.has_parked_source_draft(TEXT));
        app.save_editor(window, cx);
    });
    assert_eq!(
        fs::read_to_string(fixture.project.join(SOURCE)).unwrap(),
        "external()\n"
    );
    quick_open(view, &app, "other.py");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), "# 丙 other()\n");
        assert!(!app.has_parked_source_draft(other));
    });
}

#[gpui::test]
fn failed_or_superseded_paper_load_leaves_the_last_choice_intact(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    fs::write(fixture.project.join("papers/broken.pdf"), b"broken").unwrap();
    fs::write(
        fixture.project.join("theory/deep.md"),
        format!("{}内容", "> ".repeat(70)),
    )
    .unwrap();
    let linked = fixture.project.join("theory/alias.md");
    let linked_target = fixture.project.join("theory/linked.md");
    fs::write(&linked_target, "# linked").unwrap();
    fs::hard_link(linked_target, linked).unwrap();
    let (app, view) = workspace(cx, &fixture);
    view.simulate_input("# 保留 ");
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        for path in [
            "theory/missing.md",
            "../outside.md",
            "theory/alias.md",
            "theory/deep.md",
            "papers/missing.pdf",
        ] {
            activate_path(app, path, window, cx);
            assert_eq!(app.document.as_ref().unwrap().path, SOURCE);
            assert!(!app.has_parked_source_drafts());
        }
        app.status = Status::ready();
        activate_path(app, "papers/broken.pdf", window, cx);
        assert!(app.pending_draft_pdf.is_some());
        assert_eq!(app.document.as_ref().unwrap().path, SOURCE);
    });
    pump_visual_until(view, &app, |app| app.status.tone == Tone::Error);
    app.update_in(view, |app, window, cx| {
        assert_eq!(app.document.as_ref().unwrap().path, SOURCE);
        assert!(!app.has_parked_source_drafts());
        activate_path(app, PDF, window, cx);
        assert!(app.pending_draft_pdf.is_some());
        activate_path(app, MARKDOWN, window, cx);
        assert!(app.pending_draft_pdf.is_none());
    });
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().path, MARKDOWN);
        assert!(app.has_parked_source_draft(SOURCE));
    });
    click(view, "desk-drafts");
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("# 保留 {PYTHON}")
        );
    });
}

#[gpui::test]
fn region_search_selects_only_after_pdf_commit_and_restores_focus(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = workspace(cx, &fixture);
    view.simulate_input("# 待审 ");
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        let id = app.session.as_ref().unwrap().registry().file.regions[0]
            .id
            .clone();
        app.selected_region = None;
        assert!(app.open_search(SearchMode::Content));
        app.search_results
            .push(SearchResult::Region(RegionSearchHit {
                region_id: id,
                path: PDF.into(),
                label: String::new(),
                summary: String::new(),
                quote: String::new(),
            }));
        app.activate_search_selected(Some(window), cx);
        assert_eq!(app.document.as_ref().unwrap().path, SOURCE);
        assert!(app.selected_region.is_none());
    });
    pump_visual_until(view, &app, |app| {
        app.document.as_ref().is_some_and(|doc| doc.pdf.is_some())
    });
    app.update_in(view, |app, window, _| {
        let region = &app.session.as_ref().unwrap().registry().file.regions[0];
        assert_eq!(app.selected_region.as_ref(), Some(&region.id));
        assert!(app.root_focus.is_focused(window));
        assert!(app.has_parked_source_draft(SOURCE));
    });
    click(view, "desk-drafts");
    app.update_in(view, |app, window, cx| {
        let state = &app.component.as_ref().unwrap().state;
        assert!(state.read(cx).focus_handle(cx).is_focused(window));
        assert!(app.editor.as_ref().unwrap().text().contains("待审"));
    });
}

#[gpui::test]
fn replacing_the_staged_pdf_preserves_the_editor(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = workspace(cx, &fixture);
    view.simulate_input("# 保留 ");
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        activate_path(app, PDF, window, cx);
        assert!(app.pending_draft_pdf.is_some());
        let path = fixture.project.join(PDF);
        let previous = path.with_extension("previous");
        fs::rename(&path, &previous).unwrap();
        fs::copy(previous, path).unwrap();
    });
    pump_visual_until(view, &app, |app| app.status.tone == Tone::Error);
    app.update_in(view, |app, window, cx| {
        assert_eq!(app.document.as_ref().unwrap().path, SOURCE);
        assert!(!app.has_parked_source_drafts());
        let state = &app.component.as_ref().unwrap().state;
        assert!(state.read(cx).focus_handle(cx).is_focused(window));
        assert!(app.editor.as_ref().unwrap().text().contains("保留"));
    });
}
