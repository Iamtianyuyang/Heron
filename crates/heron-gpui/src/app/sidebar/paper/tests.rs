use super::*;
use crate::app::reading_pair::{drag_box, page_loaded};
use crate::app::tests::{click, pump_visual_until, setup_pdf_project, setup_project};
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use heron_pdf::{PdfBookmark, PdfOutline};

const PAPER: &str = "papers/fixture.pdf";

fn right_click(view: &mut VisualTestContext, selector: &'static str) {
    let bounds = view
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing bounds for {selector}"));
    let position = bounds.center();
    view.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    view.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    view.run_until_parked();
}

#[test]
fn preserves_bookmark_order_and_highlights_first_on_latest_reached_page() {
    let entries = [Some(6), None, Some(3), Some(3), Some(1), Some(7)]
        .into_iter()
        .enumerate()
        .map(|(index, page_index)| PdfBookmark {
            title: index.to_string(),
            page_index,
            depth: 0,
        })
        .collect();
    let chapters = Chapters::bookmarks(
        PdfOutline {
            entries,
            truncated: false,
        },
        7,
    );
    assert_eq!(chapters.rows[0].location, Some(7));
    assert_eq!(chapters.rows[1].location, None);
    assert_eq!(chapters.rows[5].location, None);
    assert_eq!(chapters.at(1), None);
    assert_eq!(chapters.at(3), Some(4));
    assert_eq!(chapters.at(4), Some(2));
    assert_eq!(chapters.at(6), Some(2));
    assert_eq!(chapters.at(7), Some(0));
    let mut index = Index::from(chapters);
    assert_eq!(index.pages(0, 2), 0..2);
    assert_eq!(index.pages(3, 25), 1..6);
    assert_eq!(index.pages(24, 25), 20..25);
    assert_eq!(index.pages(998, 1000), 997..1000);
    index = Index::default();
    assert!(index.show_grid());
    assert_eq!(index.pages(0, 34), 0..25);
    index.follow(26);
    assert_eq!(index.pages(25, 34), 25..34);
}

#[gpui::test]
fn page_grid_follows_the_reader_and_resets_on_document_change(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(true);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| app.open_document(PAPER, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "btn-sidebar-paper");
    app.update_in(view, |app, _, cx| {
        assert!(app.sidebar.paper.marks.is_empty());
        let document = app.document.as_ref().unwrap();
        let pdf = document.pdf.as_ref().unwrap();
        assert_eq!(document.bytes, pdf.document.source_bytes().len() as u64);
        assert_eq!(app.sidebar.paper.chapters.rows.len(), 31);
        pdf.scroll.set_offset(point(px(0.), px(-80.)));
        let session = app.session.as_mut().unwrap();
        let mut region = session.registry().file.regions[0].clone();
        region.theory.area.as_mut().unwrap().digest = document.pdf_digest.clone().unwrap();
        session.upsert_region(region).unwrap();
        cx.notify();
    });
    view.run_until_parked();
    let first = view.debug_bounds("paper-page-1").unwrap();
    let second = view.debug_bounds("paper-page-2").unwrap();
    assert_eq!(first.size.height, px(36.));
    assert_eq!(second.left() - first.right(), px(4.));
    click(view, "paper-page-1");
    app.read_with(&*view, |app, _| {
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        assert_eq!(pdf.scroll.offset().y, px(0.));
        assert_eq!(app.sidebar.paper.marks.get(&1), Some(&1));
    });
    click(view, "paper-page-4");
    click(view, "pdf-next");
    pump_visual_until(view, &app, |app| page_loaded(app, 4));
    app.read_with(&*view, |app, _| {
        assert_eq!(app.sidebar.paper.location, Some(5))
    });
    click(view, "paper-grid-toggle");
    click(view, "paper-next-group");
    click(view, "paper-page-26");
    pump_visual_until(view, &app, |app| page_loaded(app, 25));
    assert!(view.debug_bounds("paper-page-25").is_some());
    click(view, "paper-grid-toggle");
    assert!(view.debug_bounds("paper-page-25").is_none());
    click(view, "paper-prev-group");
    click(view, "paper-page-21");
    pump_visual_until(view, &app, |app| page_loaded(app, 20));
    app.update_in(view, |app, _, cx| app.open_document("src/train.py", cx));
    view.run_until_parked();
    assert!(view.debug_bounds("btn-sidebar-paper").is_none());
    assert!(view.debug_bounds("explorer-refresh").is_some());
}

#[gpui::test]
fn paired_reader_preserves_source_selection_and_guards_drawer_navigation(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| app.open_document(PAPER, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    view.simulate_input("draft ");
    view.simulate_keystrokes("shift-left shift-left");
    let original = app.read_with(&*view, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        let selection = editor.selection();
        assert_ne!(selection.start, selection.end);
        (
            editor.text(),
            selection,
            app.editor_scroll.offset(),
            app.selected_region.clone(),
            app.selected_link.clone(),
        )
    });
    click(view, "btn-sidebar-paper");
    click(view, "paper-page-4");
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    app.update_in(view, |app, window, cx| {
        assert!(app.editor_focus.is_focused(window));
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.text(), original.0);
        assert_eq!(editor.selection(), original.1);
        assert_eq!(app.editor_scroll.offset(), original.2);
        assert_eq!(app.selected_region, original.3);
        assert_eq!(app.selected_link, original.4);
        app.paired_pdf_scroll()
            .unwrap()
            .set_offset(point(px(0.), px(-120.)));
        app.editor_marked_range = Some(0..1);
        assert!(!app.go_to_pdf_page(4, cx));
        assert_eq!(app.paired_pdf_scroll().unwrap().offset().y, px(-120.));
        app.editor_marked_range = None;
    });
    click(view, "paper-page-4");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.paired_pdf_scroll().unwrap().offset().y, px(0.));
    });
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    drag_box(view);
    click(view, "desk-toggle-sidebar");
    click(view, "paper-page-5");
    app.read_with(&*view, |app, _| {
        assert!(page_loaded(app, 3));
        assert!(app.paper_box_active());
    });
    assert!(view.debug_bounds("paper-page-5").is_some());
    click(view, "desk-toggle-sidebar");
    click(view, "desk-cancel");
    click(view, "desk-toggle-sidebar");
    click(view, "paper-page-4");
    assert!(view.debug_bounds("btn-sidebar-paper").is_none());
    click(view, "desk-toggle-sidebar");
    click(view, "paper-page-5");
    pump_visual_until(view, &app, |app| page_loaded(app, 4));
    assert!(view.debug_bounds("btn-sidebar-paper").is_none());
}

#[gpui::test]
fn markdown_headings_scroll_only_the_paper(cx: &mut TestAppContext) {
    let fixture = setup_project();
    std::fs::write(
        fixture.project.join("theory/ddpm.md"),
        "# DDPM\n\npredict noise\n\n## 采样\n\n推导\n",
    )
    .unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    click(view, "link-lnk_noise");
    click(view, "desk-edit-source");
    let selected = app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().selection());
    click(view, "btn-sidebar-paper");
    click(view, "paper-chapter-1");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.sidebar.paper.current, Some(1));
        assert_eq!(app.document.as_ref().unwrap().line, 5);
        assert_eq!(app.editor.as_ref().unwrap().selection(), selected);
        assert_eq!(
            app.saved_reading_position("theory/ddpm.md").unwrap().line,
            5
        );
    });
}

#[gpui::test]
fn page_context_menu_jumps_on_enter_and_escape_restores_row_focus(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(true);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| app.open_document(PAPER, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "btn-sidebar-paper");
    let revision = app.read_with(&*view, |app, _| {
        assert_eq!(
            app.document
                .as_ref()
                .unwrap()
                .pdf
                .as_ref()
                .unwrap()
                .current_page,
            0
        );
        app.session.as_ref().unwrap().state().registry_revision
    });
    right_click(view, "paper-page-4");
    assert!(view.debug_bounds("sidebar-context-menu").is_some());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.sidebar.paper.selected, Some(ContextTarget::Page(4)));
        assert_eq!(
            app.document
                .as_ref()
                .unwrap()
                .pdf
                .as_ref()
                .unwrap()
                .current_page,
            0
        );
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision
        );
        assert_eq!(
            app.desk.sidebar_menu.as_ref().unwrap().items[0].label,
            "跳转到第 4 页"
        );
    });
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("sidebar-context-menu").is_none());
    app.update_in(view, |app, window, _| {
        assert!(app
            .sidebar
            .paper
            .selected_focus
            .as_ref()
            .is_some_and(|focus| focus.is_focused(window)));
        assert_eq!(
            app.document
                .as_ref()
                .unwrap()
                .pdf
                .as_ref()
                .unwrap()
                .current_page,
            0
        );
    });
    right_click(view, "paper-page-4");
    view.simulate_keystrokes("enter");
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    assert!(view.debug_bounds("sidebar-context-menu").is_none());
    app.update_in(view, |app, window, _| {
        assert_eq!(
            app.document
                .as_ref()
                .unwrap()
                .pdf
                .as_ref()
                .unwrap()
                .current_page,
            3
        );
        assert!(app.root_focus.is_focused(window));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision
        );
    });
}

#[gpui::test]
fn chapter_context_menu_jumps_and_returns_focus_on_escape(cx: &mut TestAppContext) {
    let fixture = setup_project();
    std::fs::write(
        fixture.project.join("theory/ddpm.md"),
        "# DDPM\n\npredict noise\n\n## 采样\n\n推导\n",
    )
    .unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    click(view, "btn-sidebar-paper");
    view.run_until_parked();
    let before = app.read_with(&*view, |app, _| {
        assert!(app.sidebar.paper.chapters.rows.len() >= 2);
        assert_eq!(app.sidebar.paper.selected, None);
        (
            app.sidebar.paper.current,
            app.document.as_ref().unwrap().line,
            app.session.as_ref().unwrap().state().registry_revision,
        )
    });
    right_click(view, "paper-chapter-1");
    assert!(view.debug_bounds("sidebar-context-menu").is_some());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.sidebar.paper.selected, Some(ContextTarget::Chapter(1)));
        assert_eq!(app.sidebar.paper.current, before.0);
        assert_eq!(app.document.as_ref().unwrap().line, before.1);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            before.2
        );
        assert_eq!(
            app.desk.sidebar_menu.as_ref().unwrap().items[0].label,
            "跳转到此章节"
        );
    });
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("sidebar-context-menu").is_none());
    app.update_in(view, |app, window, _| {
        assert!(app
            .sidebar
            .paper
            .selected_focus
            .as_ref()
            .is_some_and(|focus| focus.is_focused(window)));
        assert_eq!(app.document.as_ref().unwrap().line, before.1);
    });
    right_click(view, "paper-chapter-1");
    view.simulate_keystrokes("enter");
    view.run_until_parked();
    assert!(view.debug_bounds("sidebar-context-menu").is_none());
    app.update_in(view, |app, window, _| {
        assert_eq!(app.sidebar.paper.current, Some(1));
        assert_eq!(app.document.as_ref().unwrap().line, 5);
        assert!(app.root_focus.is_focused(window));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            before.2
        );
    });
}
