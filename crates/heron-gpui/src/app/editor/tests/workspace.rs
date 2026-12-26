use super::*;
use crate::app::tests::Fixture;
use gpui::{Focusable, VisualTestContext};
use heron_domain::{links::LinksFile, links::LINKS_PATH, links_yaml};

mod preview;

const PYTHON: &str = "src/train.py";
const TEXT_FILE: &str = "src/scratch.txt";

fn workspace<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    empty: bool,
) -> (Entity<HeronApp>, &'a mut VisualTestContext) {
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    if empty {
        fs::write(
            project.join(LINKS_PATH),
            links_yaml(&LinksFile::default()).unwrap(),
        )
        .unwrap();
    }
    fs::write(project.join(TEXT_FILE), "standalone\r\n").unwrap();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    (app, view)
}

fn open(view: &mut VisualTestContext, app: &Entity<HeronApp>, path: &str) {
    app.update_in(view, |app, _, cx| app.open_document(path, cx));
    view.run_until_parked();
}

#[gpui::test]
fn compact_source_desk_reclaims_empty_inspector_and_regions(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture, true);
    for path in [TEXT_FILE, PYTHON] {
        open(view, &app, path);
        for (width, height) in [(1920., 1080.), (960., 640.)] {
            view.simulate_resize(size(px(width), px(height)));
            view.run_until_parked();
            let shell = view.debug_bounds("shell-top-bar").unwrap();
            let bar = view.debug_bounds("desk-top-bar").unwrap();
            assert_eq!(
                shell.size.height,
                px(crate::app::design::tokens::TOPBAR_HEIGHT)
            );
            assert_eq!(bar.top(), shell.bottom());
            assert_eq!(bar.size.height, px(crate::app::design::tokens::BAR));
            for (_, id, _) in crate::app::chrome::PRIMARY_NAV {
                let tab = view.debug_bounds(id).unwrap();
                assert!(tab.top() >= shell.top() && tab.bottom() <= shell.bottom());
            }
            assert!(view.debug_bounds("btn-import").is_none());
            for selector in ["btn-mcp", "btn-search", "btn-shell-more"] {
                assert!(view.debug_bounds(selector).is_some(), "missing {selector}");
            }
            assert!(view.debug_bounds("desk-route-paper").is_none());
            assert!(view.debug_bounds("sidebar-regions").is_none());
            assert!(view.debug_bounds("sidebar-height").is_none());
            assert!(view.debug_bounds("sidebar-width").is_some());
            assert!(view.debug_bounds("btn-sidebar-files").is_some());
            assert!(view.debug_bounds("btn-sidebar-outline").is_some());
            let sidebar = view.debug_bounds("sidebar").unwrap();
            click(view, "btn-edit");
            let editor = view.debug_bounds("editor-scroll").unwrap();
            assert_eq!(editor.left(), sidebar.right());
            assert_eq!(editor.right(), px(width));
            click(view, "desk-toggle-sidebar");
            assert!(view.debug_bounds("sidebar").is_none());
            assert_eq!(
                view.debug_bounds("editor-scroll").unwrap().size.width,
                px(width)
            );
            click(view, "desk-toggle-sidebar");
            assert_eq!(view.debug_bounds("sidebar").unwrap(), sidebar);
            click(view, "btn-stop-edit");
            assert!(view.debug_bounds("desk-more").is_some());
        }
    }
    open(view, &app, "theory/ddpm.md");
    assert!(view.debug_bounds("desk-more").is_none());
    assert!(view.debug_bounds("btn-view-writing").is_some());
    assert!(view.debug_bounds("sidebar-regions").is_some());
}

#[gpui::test]
fn standalone_menu_routes_commands_and_restores_component_focus(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture, true);
    open(view, &app, PYTHON);
    click(view, "btn-edit");
    let original = app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().text());
    let saved_buttons = ["btn-save", "btn-stop-edit"].map(|id| view.debug_bounds(id).unwrap());
    view.simulate_input("draft ");
    view.run_until_parked();
    assert_eq!(
        ["btn-save", "btn-stop-edit"].map(|id| view.debug_bounds(id).unwrap()),
        saved_buttons
    );
    let state = app.read_with(&*view, |app, _| {
        app.component.as_ref().unwrap().state.clone()
    });
    assert!(view.debug_bounds("btn-undo").is_none());
    assert!(view.debug_bounds("btn-redo").is_none());
    click(view, "desk-more");
    let menu = view.debug_bounds("desk-more-menu").unwrap();
    let bar = view.debug_bounds("desk-top-bar").unwrap();
    assert_eq!(
        menu.top(),
        bar.bottom() + px(crate::app::design::tokens::GRID)
    );
    for command in ["btn-undo", "btn-redo"] {
        let item = view.debug_bounds(command).unwrap();
        assert!(item.top() >= menu.top() && item.bottom() <= menu.bottom());
    }
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    view.update(|window, cx| assert!(state.read(cx).focus_handle(cx).is_focused(window)));
    let quick_open = view.debug_bounds("btn-quick-open").unwrap();
    click(view, "btn-shell-more");
    let files = view.debug_bounds("shell-file-menu").unwrap();
    assert_eq!(view.debug_bounds("btn-quick-open"), Some(quick_open));
    assert_eq!(bar.intersect(&quick_open), quick_open);
    for command in ["btn-open-project", "btn-import", "btn-export", "btn-reload"] {
        let item = view.debug_bounds(command).unwrap();
        assert_eq!(files.intersect(&item), item, "{command}");
    }
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    view.update(|window, cx| assert!(state.read(cx).focus_handle(cx).is_focused(window)));
    click(view, "desk-more");
    click(view, "desk-toggle-sidebar");
    assert!(view.debug_bounds("sidebar").is_some());
    assert!(view.debug_bounds("desk-more-menu").is_none());
    for (keys, expected) in [
        ("down enter", original.clone()),
        ("down down enter", format!("draft {original}")),
    ] {
        click(view, "desk-more");
        view.simulate_keystrokes(keys);
        view.run_until_parked();
        assert!(view.debug_bounds("desk-more-menu").is_none());
        app.update_in(view, |app, window, cx| {
            assert_eq!(app.editor.as_ref().unwrap().text(), expected);
            assert!(state.read(cx).focus_handle(cx).is_focused(window));
        });
    }
    for (tab, page) in [
        ("btn-view-algorithms", CenterView::Algorithms),
        ("btn-view-settings", CenterView::Settings),
        ("btn-view-snapshots", CenterView::Snapshots),
    ] {
        click(view, tab);
        app.update_in(view, |app, window, _| {
            assert_eq!(app.center_view, page);
            assert!(app.root_focus.is_focused(window));
        });
    }
    for selector in ["btn-mcp", "btn-search", "btn-shell-more"] {
        assert!(view.debug_bounds(selector).is_some(), "missing {selector}");
    }
    assert!(view.debug_bounds("btn-undo").is_none());
    assert!(view.debug_bounds("btn-redo").is_none());
    click(view, "btn-view-document");
    app.update_in(view, |app, window, cx| {
        assert_eq!(app.center_view, CenterView::Document);
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            format!("draft {original}")
        );
        assert!(state.read(cx).focus_handle(cx).is_focused(window));
        assert!(!app.pair_menu_open());
    });
    click(view, "btn-search");
    app.update_in(view, |app, window, _| {
        assert!(app.search_open && app.search_focus.is_focused(window));
    });
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    view.update(|window, cx| assert!(state.read(cx).focus_handle(cx).is_focused(window)));
}

#[gpui::test]
fn standalone_history_buttons_edit_text_in_both_engines(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture, false);
    for path in [TEXT_FILE, PYTHON] {
        open(view, &app, path);
        click(view, "btn-edit");
        let (original, revision) = app.read_with(&*view, |app, _| {
            assert_eq!(app.component.is_some(), path == PYTHON);
            (
                app.editor.as_ref().unwrap().text(),
                app.session.as_ref().unwrap().state().registry_revision,
            )
        });
        view.simulate_input("draft ");
        view.run_until_parked();
        click(view, "btn-undo");
        app.read_with(&*view, |app, _| {
            assert_eq!(app.editor.as_ref().unwrap().text(), original);
        });
        click(view, "btn-redo");
        app.read_with(&*view, |app, _| {
            assert_eq!(
                app.editor.as_ref().unwrap().text(),
                format!("draft {original}")
            );
            assert_eq!(
                app.session.as_ref().unwrap().state().registry_revision,
                revision
            );
        });
        click(view, "btn-undo");
        click(view, "btn-stop-edit");
    }
}

#[gpui::test]
fn standalone_navigation_protects_ime_and_keeps_project_context_accessible(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture, false);
    open(view, &app, PYTHON);
    assert!(view.debug_bounds("sidebar-regions").is_none());
    click(view, "desk-toggle-context");
    assert!(view.debug_bounds("sidebar-regions").is_some());
    assert!(view.debug_bounds("btn-canvas-mode").is_some());
    assert!(view.debug_bounds("link-lnk_noise").is_some());
    click(view, "btn-edit");
    let state = app.read_with(&*view, |app, _| {
        app.component.as_ref().unwrap().state.clone()
    });
    state.update_in(view, |state, window, cx| {
        state.replace_and_mark_text_in_range(None, "ni", Some(2..2), window, cx);
    });
    view.run_until_parked();
    view.simulate_keystrokes("ctrl-p");
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        assert!(!app.search_open);
        assert!(state.read(cx).focus_handle(cx).is_focused(window));
        assert!(state.read(cx).is_composing());
    });
    for button in [
        "desk-more",
        "btn-search",
        "btn-shell-more",
        "btn-view-snapshots",
        "desk-toggle-sidebar",
        "desk-toggle-context",
    ] {
        click(view, button);
        assert!(view.debug_bounds("sidebar-regions").is_some());
        app.update_in(view, |app, window, cx| {
            assert_eq!(app.center_view, CenterView::Document);
            assert!(!app.pair_menu_open() && !app.shell_menu_open() && !app.search_open);
            assert!(state.read(cx).focus_handle(cx).is_focused(window));
            assert!(state.read(cx).is_composing());
        });
    }
    // 组词时无法打开更多菜单，直接验证撤销命令也受保护。
    assert!(view.debug_bounds("btn-undo").is_none());
    app.update_in(view, |app, window, cx| app.undo_toolbar(window, cx));
    view.run_until_parked();
    view.update(|window, cx| {
        assert!(state.read(cx).focus_handle(cx).is_focused(window));
        assert!(state.read(cx).is_composing());
    });
}

#[gpui::test]
fn unrelated_project_context_is_collapsed_but_reachable_and_protects_edits(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let (app, view) = workspace(cx, &fixture, false);
    open(view, &app, TEXT_FILE);
    assert!(view.debug_bounds("sidebar-regions").is_none());
    assert!(view.debug_bounds("link-lnk_noise").is_none());
    click(view, "desk-toggle-context");
    assert!(view.debug_bounds("sidebar-regions").is_some());
    assert!(view.debug_bounds("link-lnk_noise").is_some());
    open(view, &app, TEXT_FILE);
    click(view, "btn-view-snapshots");
    click(view, "btn-view-document");
    assert!(view.debug_bounds("link-lnk_noise").is_some());
    open(view, &app, PYTHON);
    assert!(view.debug_bounds("sidebar-regions").is_some());
    assert!(view.debug_bounds("link-lnk_noise").is_some());
    open(view, &app, TEXT_FILE);
    assert!(view.debug_bounds("sidebar-regions").is_some());
    click(view, "desk-toggle-context");
    assert!(view.debug_bounds("link-lnk_noise").is_none());
    open(view, &app, PYTHON);
    assert!(view.debug_bounds("sidebar-regions").is_none());
    assert!(view.debug_bounds("link-lnk_noise").is_none());
    open(view, &app, TEXT_FILE);
    assert!(view.debug_bounds("sidebar-regions").is_none());
    click(view, "desk-toggle-context");
    click(view, "region-edit");
    view.simulate_keystrokes("ctrl-a");
    view.simulate_input("保留草稿");
    click(view, "desk-toggle-context");
    assert!(view.debug_bounds("region-edit-label").is_some());
    click(view, "region-edit-save");
    app.read_with(&*view, |app, _| {
        let region = &app.session.as_ref().unwrap().registry().file.regions[0];
        assert_eq!(region.label, "保留草稿");
    });
}
