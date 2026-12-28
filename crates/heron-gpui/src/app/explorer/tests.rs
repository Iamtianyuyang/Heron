use super::*;
use crate::app::tests::{click, pump_visual_until, setup_project};
use gpui::{Modifiers, MouseButton, Point, TestAppContext, VisualTestContext};
use std::fs;

mod drafts;

fn right_click(view: &mut VisualTestContext, selector: &'static str) -> Point<Pixels> {
    let bounds = view
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing bounds for {selector}"));
    let position = bounds.center();
    view.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    view.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    view.run_until_parked();
    position
}

#[gpui::test]
fn right_click_opens_row_menu_without_opening_or_losing_selection(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::create_dir(fixture.project.join("empty")).unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    if view.debug_bounds("tree-src/train.py").is_none() {
        click(view, "tree-src");
    }
    if view.debug_bounds("tree-theory/ddpm.md").is_none() {
        click(view, "tree-theory");
    }
    pump_visual_until(view, &app, |app| {
        app.tree.index_of("src/train.py").is_some() && app.tree.index_of("theory/ddpm.md").is_some()
    });
    click(view, "tree-src/train.py");
    view.run_until_parked();
    let revision = app.read_with(&*view, |app, _| {
        assert_eq!(app.current_file(), Some("src/train.py"));
        app.session.as_ref().unwrap().state().registry_revision
    });
    right_click(view, "tree-theory/ddpm.md");
    assert!(view.debug_bounds("sidebar-context-menu").is_some());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.current_file(), Some("src/train.py"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision
        );
        assert_eq!(app.tree.selected, app.tree.index_of("theory/ddpm.md"));
        let menu = app.desk.sidebar_menu.as_ref().unwrap();
        assert_eq!(menu.items[0].label, "打开文件");
        assert_eq!(menu.items[1].label, "复制路径");
    });
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("sidebar-context-menu").is_none());
    app.update_in(view, |app, window, _| {
        assert!(app.tree.focus.is_focused(window));
        assert_eq!(app.current_file(), Some("src/train.py"));
    });
    right_click(view, "tree-theory/ddpm.md");
    view.simulate_keystrokes("down");
    app.update_in(view, |app, window, _| {
        let menu = app.desk.sidebar_menu.as_ref().unwrap();
        assert_eq!(menu.selected, 1);
        assert!(menu.focuses[1].is_focused(window));
    });
    view.simulate_keystrokes("enter");
    view.run_until_parked();
    assert!(view.debug_bounds("sidebar-context-menu").is_none());
    app.update_in(view, |app, window, _| {
        assert_eq!(app.current_file(), Some("src/train.py"));
        assert_eq!(app.status.message, "已复制路径 · theory/ddpm.md");
        assert!(app.tree.focus.is_focused(window));
    });
    right_click(view, "tree-theory/ddpm.md");
    view.simulate_keystrokes("enter");
    view.run_until_parked();
    assert!(view.debug_bounds("sidebar-context-menu").is_none());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.current_file(), Some("theory/ddpm.md"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision
        );
    });
    click(view, "tree-empty");
    pump_visual_until(view, &app, |app| app.tree.index_of("empty").is_some());
    for _ in 0..40 {
        if view.debug_bounds("explorer-footer-empty").is_some() {
            break;
        }
        view.run_until_parked();
    }
    assert!(view.debug_bounds("explorer-footer-empty").is_some());
    let selected = app.read_with(&*view, |app, _| {
        assert_eq!(app.tree.selected, app.tree.index_of("empty"));
        app.tree.selected
    });
    right_click(view, "explorer-footer-empty");
    assert!(view.debug_bounds("sidebar-context-menu").is_some());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.tree.selected, selected);
        let menu = app.desk.sidebar_menu.as_ref().unwrap();
        assert!(menu.items[0].action.is_none());
        assert_eq!(menu.selected, 1);
    });
    view.simulate_keystrokes("enter");
    view.run_until_parked();
    assert!(view.debug_bounds("sidebar-context-menu").is_none());
    app.update_in(view, |app, window, _| {
        assert_eq!(app.status.message, "已复制路径 · empty");
        assert_eq!(app.tree.selected, selected);
        assert!(app.tree.focus.is_focused(window));
    });
}

#[gpui::test]
fn keyboard_walks_one_level_at_a_time_and_preserves_open_branches(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let branch = "00代码/一/二/三/四/五/六/七/八/九/十";
    fs::create_dir_all(fixture.project.join(branch)).unwrap();
    let path = format!("{branch}/计算.py");
    fs::write(fixture.project.join(&path), "value = 23").unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    assert!(view.debug_bounds("tree-00代码/一").is_none());
    click(view, "tree-00代码");
    view.simulate_keystrokes("right left space");
    view.run_until_parked();
    assert!(view.debug_bounds("tree-00代码/一").is_none());
    view.simulate_keystrokes("home enter");
    view.run_until_parked();
    for _ in 0..10 {
        view.simulate_keystrokes("right right");
        view.run_until_parked();
    }
    view.simulate_keystrokes("right enter");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.current_file(), Some(path.as_str()));
        assert_eq!(app.editor.as_ref().unwrap().text(), "value = 23");
        assert_eq!(app.tree.selected, app.tree.index_of(&path));
        assert!(app.tree.expanded.contains(branch));
    });
}

#[gpui::test]
fn page_cursor_reuses_snapshot_deduplicates_revealed_child_and_survives_views(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let wide = fixture.project.join("00wide");
    fs::create_dir(&wide).unwrap();
    for number in 0..2003 {
        fs::write(wide.join(format!("file-{number:04}.rs")), "fn main() {}").unwrap();
    }
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    click(view, "tree-00wide");
    app.update_in(view, |app, _, cx| {
        let branch = &app.tree.directories["00wide"];
        assert_eq!(branch.entries.len(), 1000);
        assert!(branch.next.is_some());
        app.open_document("00wide/file-2002.rs", cx);
    });
    view.run_until_parked();
    assert!(view.debug_bounds("tree-00wide/file-2002.rs").is_some());
    assert!(view.debug_bounds("tree-00wide/file-0000.rs").is_none());
    fs::write(wide.join("file-1000-extra.rs"), "new").unwrap();
    click(view, "explorer-footer-00wide");
    click(view, "btn-sidebar-outline");
    click(view, "btn-sidebar-files");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.tree.selected, app.tree.index_of("00wide/file-1000.rs"));
        assert_eq!(app.tree.directories["00wide"].entries.len(), 2001);
        assert!(app.tree.index_of("00wide/file-1000-extra.rs").is_none());
    });
    let up = app.read_with(&*view, |app, _| {
        let tree = &app.tree;
        let footer = tree
            .rows
            .iter()
            .position(|row| *row == Row::Footer("00wide".into()))
            .unwrap();
        tree.rows[footer + 1..]
            .iter()
            .filter(|row| tree.selectable(row))
            .count()
    });
    view.simulate_keystrokes("end");
    for _ in 0..up {
        view.simulate_keystrokes("up");
    }
    view.simulate_keystrokes("enter");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let branch = &app.tree.directories["00wide"];
        assert_eq!(branch.entries.len(), 2003);
        assert!(branch.next.is_none());
        assert_eq!(app.tree.selected, app.tree.index_of("00wide/file-2000.rs"));
    });
}

#[gpui::test]
fn stale_completions_cannot_resurrect_collapsed_refreshed_or_retired_branches(
    cx: &mut TestAppContext,
) {
    let first = setup_project();
    let second = setup_project();
    fs::write(first.project.join("src/old.py"), "old()").unwrap();
    fs::write(second.project.join("src/new.py"), "new()").unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(first.project), first.data, cx));
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        let index = app.tree.index_of("src").unwrap();
        app.activate_tree_row(index, window, cx);
        let token = app.tree.directories["src"].loading.clone().unwrap();
        app.read_tree_page("src", None, cx);
        assert!(Arc::ptr_eq(
            &token,
            app.tree.directories["src"].loading.as_ref().unwrap()
        ));
        app.activate_tree_row(index, window, cx);
        assert!(token.load(Ordering::Relaxed));
    });
    view.run_until_parked();
    app.update_in(view, |app, window, cx| {
        assert!(!app.tree.expanded.contains("src"));
        assert!(!app.tree.directories["src"].loaded);
        app.activate_tree_row(app.tree.index_of("src").unwrap(), window, cx);
        let token = app.tree.directories["src"].loading.clone().unwrap();
        app.refresh_tree(cx);
        assert!(token.load(Ordering::Relaxed));
        let root = app.tree.directories[""].loading.clone().unwrap();
        app.load_project(second.project, cx);
        assert!(root.load(Ordering::Relaxed));
    });
    view.run_until_parked();
    click(view, "tree-src");
    assert!(view.debug_bounds("tree-src/new.py").is_some());
    assert!(view.debug_bounds("tree-src/old.py").is_none());
}

#[gpui::test]
fn unreadable_folder_stays_visible_and_retries_without_reloading_parent(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let folder = fixture.project.join("gone");
    fs::create_dir(&folder).unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.run_until_parked();
    fs::rename(&folder, folder.with_extension("moved")).unwrap();
    click(view, "tree-gone");
    app.read_with(&*view, |app, _| {
        assert!(app.tree.directories["gone"].error.is_some())
    });
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("恢复.md"), "# 恢复").unwrap();
    view.simulate_keystrokes("right enter");
    view.run_until_parked();
    assert!(view.debug_bounds("tree-gone/恢复.md").is_some());
    assert!(view.debug_bounds("tree-gone.moved").is_none());
    click(view, "explorer-refresh");
    assert!(view.debug_bounds("tree-gone.moved").is_some());
}

#[gpui::test]
fn deferred_root_candidate_beyond_first_page_never_overwrites_manual_open(cx: &mut TestAppContext) {
    let temp = crate::app::tests::fixtures::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    for number in 0..1001 {
        fs::write(root.join(format!("a-{number}.rs")), "sample").unwrap();
    }
    fs::write(root.join("README.md"), "# hello").unwrap();
    let app = cx.new(|cx| HeronApp::new(Some(root.clone()), temp.path().join("data"), cx));
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        assert_eq!(app.current_file(), Some("README.md"));
        assert_eq!(app.tree.directories[""].entries.len(), 1001);
        assert_eq!(app.tree.selected, app.tree.index_of("README.md"));
        assert!(app.pending_reading_selection.is_none());
        assert!(app.saved_reading_position("README.md").is_some());
        app.document = None;
        app.refresh_tree(cx);
        app.auto_open_document(cx);
        assert_eq!(app.current_file(), Some("README.md"));
        assert!(!app.tree.await_initial_document);
    });
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        app.pending_reading_selection = None;
        app.reading_positions.clear();
        app.document = None;
        app.refresh_tree(cx);
        app.auto_open_document(cx);
        assert!(app.tree.await_initial_document);
        assert_eq!(app.current_file(), None);
        app.open_document("a-0.rs", cx);
    });
    cx.run_until_parked();
    app.read_with(cx, |app, _| assert_eq!(app.current_file(), Some("a-0.rs")));
}
