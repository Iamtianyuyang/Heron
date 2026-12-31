use std::fs;

use gpui::TestAppContext;
use heron_domain::links::{LinksFile, LINKS_PATH};
use heron_domain::links_yaml;

use super::*;
use crate::app::tests::{click, pump_visual_until, setup_pdf_project, setup_project};

pub(super) mod locked;

pub(super) fn assert_desk_rows(view: &mut gpui::VisualTestContext) -> gpui::Bounds<Pixels> {
    use crate::app::design::tokens;

    let shell = view.debug_bounds("shell-top-bar").unwrap();
    let desk = view.debug_bounds("desk-top-bar").unwrap();
    assert_eq!(shell.top(), px(0.));
    assert_eq!(shell.size.height, px(tokens::TOPBAR_HEIGHT));
    assert_eq!(desk.top(), shell.bottom());
    assert_eq!(desk.size.height, px(tokens::BAR));
    assert_eq!(desk.left(), shell.left());
    assert_eq!(desk.right(), shell.right());
    let nav = view.debug_bounds("shell-nav").unwrap();
    let actions = view.debug_bounds("shell-actions").unwrap();
    assert_eq!(shell.intersect(&nav), nav);
    assert_eq!(shell.intersect(&actions), actions);
    assert!(nav.right() <= actions.left());
    let mut edge = nav.left();
    for id in [
        "btn-view-document",
        "btn-view-algorithms",
        "btn-view-snapshots",
        "btn-view-writing",
        "btn-view-settings",
    ] {
        let tab = view.debug_bounds(id).unwrap_or_else(|| panic!("{id}"));
        assert_eq!(nav.intersect(&tab), tab, "{id}");
        assert!(
            tab.left() >= edge && tab.size.width > px(0.) && tab.size.height > px(0.),
            "{id}"
        );
        edge = tab.right();
    }
    edge = actions.left();
    for id in ["btn-search", "btn-mcp", "btn-shell-more"] {
        let item = view.debug_bounds(id).unwrap_or_else(|| panic!("{id}"));
        assert_eq!(actions.intersect(&item), item, "{id}");
        assert_eq!(item.left(), edge, "{id}");
        assert!(
            item.size.width > px(0.) && item.size.height > px(0.),
            "{id}"
        );
        edge = item.right() + px(tokens::GRID);
    }
    desk
}

pub(super) fn click_page(view: &mut gpui::VisualTestContext, id: &'static str) {
    let shell = view.debug_bounds("shell-top-bar").unwrap();
    let nav = view.debug_bounds("shell-nav").unwrap();
    assert_eq!(shell.intersect(&nav), nav);
    let tab = view.debug_bounds(id).unwrap_or_else(|| panic!("{id}"));
    assert_eq!(nav.intersect(&tab), tab, "{id}");
    assert!(tab.size.width > px(0.) && tab.size.height > px(0.), "{id}");
    view.simulate_click(tab.center(), gpui::Modifiers::none());
    view.run_until_parked();
}

#[gpui::test]
fn keeps_paper_visible_and_saves_only_the_source(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let registry = fs::read(project.join(LINKS_PATH)).unwrap();
    let paper = fs::read(project.join("theory/ddpm.md")).unwrap();
    let source = project.join("src/train.py");
    let original = fs::read_to_string(&source).unwrap();
    let (app, cx) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(cx, "link-lnk_noise");
    click(cx, "desk-edit-source");
    for (width, height) in [(1440., 900.), (960., 640.)] {
        cx.simulate_resize(size(px(width), px(height)));
        cx.run_until_parked();
        let reader = cx.debug_bounds("markdown-view").unwrap();
        let editor = cx.debug_bounds("editor-scroll").unwrap();
        assert!(reader.size.width >= px(300.) && editor.size.width >= px(300.));
        assert!(reader.right() <= editor.left() && editor.right() <= px(width));
        assert_eq!(reader.top(), editor.top());
        assert_eq!(editor.top(), assert_desk_rows(cx).bottom());
    }
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 9);
        assert_eq!(app.document.as_ref().unwrap().path, "theory/ddpm.md");
        assert_eq!(app.reading_pair.as_ref().unwrap().path, "src/train.py");
    });
    cx.simulate_input("# ");
    click(cx, "desk-return");
    assert!(cx.debug_bounds("editor-scroll").is_some());
    assert_eq!(fs::read_to_string(&source).unwrap(), original);
    cx.simulate_keystrokes("ctrl-s");
    assert_eq!(
        fs::read_to_string(&source).unwrap(),
        original.replace("    return", "#     return")
    );
    click(cx, "desk-return");
    assert!(cx.debug_bounds("editor-scroll").is_none());
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().path, "theory/ddpm.md");
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert_eq!(app.highlight, Some((3, 3)));
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 1);
    });
    assert_eq!(
        fs::read(fixture.project.join("theory/ddpm.md")).unwrap(),
        paper
    );
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        registry
    );
}

#[gpui::test]
fn pdf_navigation_preserves_draft_and_detects_conflicts(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let source = project.join("src/train.py");
    let (app, cx) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    app.update_in(cx, |app, _, cx| app.open_document("papers/fixture.pdf", cx));
    pump_visual_until(cx, &app, |app| {
        app.document
            .as_ref()
            .and_then(|document| document.pdf.as_ref())
            .is_some_and(|pdf| pdf.pages.contains_key(&0) && !pdf.highlight_loading)
    });
    click(cx, "desk-edit-source");
    cx.simulate_input("# draft");
    click(cx, "pdf-next");
    pump_visual_until(cx, &app, |app| {
        app.document
            .as_ref()
            .and_then(|document| document.pdf.as_ref())
            .is_some_and(|pdf| pdf.pages.contains_key(&1))
    });
    app.update_in(cx, |app, window, cx| {
        assert!(!app.on_window_should_close(window, cx));
        assert!(app.snapshot_has_draft_for("src/train.py"));
        assert!(!app.snapshot_has_draft_for("papers/fixture.pdf"));
        app.open_document("theory/ddpm.md", cx);
        assert_eq!(app.editor_cursor_position().unwrap().line, 9);
        assert_eq!(app.document.as_ref().unwrap().path, "papers/fixture.pdf");
    });
    fs::write(&source, "# external change\n").unwrap();
    click(cx, "btn-save");
    assert!(cx.debug_bounds("editor-error").is_some());
    assert_eq!(fs::read_to_string(&source).unwrap(), "# external change\n");
    app.read_with(&*cx, |app, _| {
        assert!(app.editor.as_ref().unwrap().text().contains("# draft"));
    });
    for (width, height) in [(1440., 900.), (960., 640.)] {
        cx.simulate_resize(size(px(width), px(height)));
        cx.run_until_parked();
        let reload = cx.debug_bounds("btn-reload-file").unwrap();
        assert!(reload.right() <= px(width), "{reload:?}");
    }
    click(cx, "btn-reload-file");
    let cancel = cx.debug_bounds("btn-cancel-reload").unwrap();
    let confirm = cx.debug_bounds("btn-confirm-reload").unwrap();
    assert!(cancel.right() <= px(960.) && confirm.right() <= cancel.left());
    click(cx, "btn-confirm-reload");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), "# external change\n");
        assert!(!app.editor.as_ref().unwrap().dirty());
    });
    click(cx, "desk-return");
    app.read_with(&*cx, |app, _| {
        assert!(app.reading_pair.is_none(), "{}", app.status.message);
        assert_eq!(
            app.document
                .as_ref()
                .unwrap()
                .pdf
                .as_ref()
                .unwrap()
                .current_page,
            1
        );
        let reading = app.session.as_ref().unwrap().reading_state().unwrap();
        assert!(reading.positions.iter().any(|position| {
            position.document_path == "papers/fixture.pdf" && position.pdf_page == Some(2)
        }));
        assert!(app.editor.is_none());
    });
}

#[gpui::test]
fn opens_matching_code_and_switches_from_tree(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    fs::write(
        project.join(LINKS_PATH),
        links_yaml(&LinksFile::default()).unwrap(),
    )
    .unwrap();
    fs::create_dir(project.join("code")).unwrap();
    fs::write(project.join("code/ddpm.py"), "def sample():\n    pass\n").unwrap();
    fs::write(project.join("code/other.py"), "# other\n").unwrap();
    const LONG: &str = "code/扩散模型反向采样与预测噪声的完整计算过程.py";
    fs::write(project.join(LONG), "# sample\n").unwrap();
    let (app, cx) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, "code/ddpm.py");
    });
    assert!(cx.debug_bounds("tree-code").is_none());
    // The wire gap shrinks before it can push the source pane below the
    // split layout's source minimum, so the editor keeps a full column.
    assert!(cx.debug_bounds("editor-scroll").unwrap().size.width >= px(470.));
    click(cx, "desk-toggle-sidebar");
    assert!(cx.debug_bounds("tree-code/ddpm.py").is_some());
    click(cx, "tree-code/other.py");
    cx.simulate_input("# ");
    assert!(cx.debug_bounds("tree-code").is_none());
    click(cx, "desk-toggle-sidebar");
    click(cx, "tree-code/ddpm.py");
    assert!(cx.debug_bounds("tree-code").is_none());
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, "code/ddpm.py");
        assert!(app.has_parked_source_draft("code/other.py"));
    });
    assert_eq!(
        fs::read_to_string(fixture.project.join("code/other.py")).unwrap(),
        "# other\n"
    );
    let desk = assert_desk_rows(cx);
    let path = cx.debug_bounds("desk-source-path").unwrap();
    let slot = cx.debug_bounds("btn-quick-open").unwrap();
    let inset = px(crate::app::design::tokens::GRID);
    assert!(
        path.left() - slot.left() <= px(32.),
        "document icon must leave room for the filename: {path:?} {slot:?}"
    );
    assert!(path.left() > slot.left() + inset && path.left() < path.right());
    assert_eq!(path.right(), slot.right() - inset);
    let drafts = cx.debug_bounds("desk-drafts").unwrap();
    let more = cx.debug_bounds("desk-more").unwrap();
    for item in [slot, drafts, more] {
        assert_eq!(desk.intersect(&item), item);
    }
    assert!(path.size.width >= px(120.) && slot.right() <= drafts.left());
    assert!(drafts.right() <= more.left());
    assert!(more.right() <= px(960.));
    click(cx, "desk-toggle-sidebar");
    click(cx, "tree-code/扩散模型反向采样与预测噪声的完整计算过程.py");
    cx.simulate_input("# 草稿");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, LONG);
        assert!(app.editor.as_ref().unwrap().dirty());
        assert!(app.has_parked_source_draft("code/other.py"));
    });
    // Unsaved source belongs to the code pane. The paper label and the
    // overflow button must stay put when the save action appears.
    assert_eq!(cx.debug_bounds("btn-quick-open"), Some(slot));
    assert_eq!(cx.debug_bounds("desk-source-path"), Some(path));
    let code_name = cx.debug_bounds("desk-route-file").unwrap();
    let parked = cx.debug_bounds("desk-drafts").unwrap();
    let save = cx.debug_bounds("btn-save").unwrap();
    let associations = cx.debug_bounds("desk-associations").unwrap();
    assert!(code_name.size.width >= px(120.));
    assert!(code_name.right() <= parked.left() && parked.right() <= save.left());
    assert!(save.right() <= associations.left() && associations.right() <= more.left());
    for item in [code_name, parked, save, associations] {
        assert_eq!(desk.intersect(&item), item);
    }
    assert_eq!(cx.debug_bounds("desk-more"), Some(more));
    click(cx, "btn-quick-open");
    assert!(cx.debug_bounds("search-input").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    click(cx, "btn-save");
    assert!(cx.debug_bounds("btn-save").is_none());
    assert_eq!(cx.debug_bounds("desk-drafts"), Some(drafts));
    assert_eq!(cx.debug_bounds("desk-source-path"), Some(path));
    assert_eq!(
        fs::read_to_string(fixture.project.join(LONG)).unwrap(),
        "# 草稿# sample\n"
    );
    click(cx, "desk-toggle-sidebar");
    click(cx, "tree-code/ddpm.py");
    click(cx, "desk-drafts");
    assert!(cx.debug_bounds("desk-drafts").is_none());
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, "code/other.py");
        assert_eq!(app.editor.as_ref().unwrap().text(), "# # other\n");
    });
    click(cx, "btn-save");
    click(cx, "desk-toggle-sidebar");
    click(cx, "tree-code/ddpm.py");
    click(cx, "btn-edit");
    app.read_with(&*cx, |app, _| {
        assert!(app.reading_pair.is_none());
        assert!(app.editor.as_ref().unwrap().text().starts_with("# DDPM"));
    });
}
