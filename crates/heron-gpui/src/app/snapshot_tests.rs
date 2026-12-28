use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use gpui::{size, Entity, EntityInputHandler, Modifiers, TestAppContext, VisualTestContext};

use super::snapshots::SnapshotField;
use super::tests::fixtures::{tempdir, TempDir};
use super::*;

struct SnapshotFixture {
    _temp: TempDir,
    project: PathBuf,
    data: PathBuf,
}

fn setup_snapshot_project() -> SnapshotFixture {
    let temp = tempdir().unwrap();
    let project = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(project.join("code")).unwrap();
    fs::create_dir_all(project.join("theory")).unwrap();
    fs::create_dir_all(project.join("papers")).unwrap();
    fs::create_dir_all(&data).unwrap();
    fs::write(
        project.join("project.yaml"),
        "schema_version: \"0.1\"\nname: Snapshot GPUI fixture\n",
    )
    .unwrap();
    fs::write(project.join("code/a.py"), "print('alpha')\n").unwrap();
    fs::write(project.join("code/b.py"), "def beta():\n    return 1\n").unwrap();
    fs::write(project.join("theory/note.md"), "# Note\n").unwrap();
    fs::write(project.join("papers/paper.pdf"), b"%PDF-1.4\n").unwrap();
    SnapshotFixture {
        _temp: temp,
        project,
        data,
    }
}

fn open_snapshot_window<'a>(
    cx: &'a mut TestAppContext,
    fixture: &SnapshotFixture,
) -> (Entity<HeronApp>, &'a mut VisualTestContext) {
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, cx) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    // 启动会优先打开 `papers/` 下的 PDF（这里是只有文件头的占位 PDF），
    // 这组测试验证的是外壳顶栏里的快照面板，所以显式回到 Markdown 文档。
    app.update(&mut *cx, |app, cx| app.open_document("theory/note.md", cx));
    cx.run_until_parked();
    (app, cx)
}

fn pump_snapshot_until(
    cx: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    predicate: impl Fn(&HeronApp) -> bool,
) {
    for _ in 0..240 {
        cx.run_until_parked();
        if app.read_with(&*cx, |app, _| predicate(app)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out waiting for snapshot background work");
}

#[track_caller]
fn click_snapshot(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing bounds for {selector}"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

fn assert_snapshot_layout(cx: &mut VisualTestContext, width: f32, height: f32) {
    let root = cx.debug_bounds("heron-root").expect("root bounds");
    assert_eq!(root.size.width, px(width));
    assert_eq!(root.size.height, px(height));
    let empty = cx.debug_bounds("snapshot-empty").is_some();
    assert_eq!(cx.debug_bounds("snapshot-header").is_none(), empty);
    if empty {
        let body = cx.debug_bounds("snapshot-body").unwrap();
        assert_eq!(body.size.width, root.size.width);
        assert_eq!(
            body.top(),
            cx.debug_bounds("shell-top-bar").unwrap().bottom()
        );
    }
    for selector in [
        "btn-view-snapshots",
        "snapshot-panel",
        if empty {
            "snapshot-empty-capture"
        } else {
            "snapshot-header"
        },
        "snapshot-body",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector} at {width}x{height}"));
        assert!(bounds.size.width > px(0.), "{selector} has zero width");
        assert!(bounds.size.height > px(0.), "{selector} has zero height");
        assert!(bounds.origin.x >= root.origin.x, "{selector} escapes left");
        assert!(bounds.origin.y >= root.origin.y, "{selector} escapes top");
        assert!(bounds.right() <= root.right(), "{selector} escapes right");
        assert!(
            bounds.bottom() <= root.bottom(),
            "{selector} escapes bottom"
        );
    }
}

#[gpui::test]
fn switching_pages_does_not_bypass_pending_snapshot_writes(cx: &mut TestAppContext) {
    let fixture = setup_snapshot_project();
    let (app, view) = open_snapshot_window(cx, &fixture);
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    crate::app::tests::click(view, "btn-view-settings");
    app.update_in(view, |app, window, cx| {
        assert_eq!(app.center_view, CenterView::Settings);
        for operation in 0..3 {
            app.snapshot_ui.capturing = operation == 0;
            app.snapshot_ui.restoring = operation == 1;
            app.snapshot_ui.forking = operation == 2;
            assert!(!app.on_window_should_close(window, cx));
            assert!(app.status.message.contains("快照操作尚未完成"));
            assert!(app.session.is_some());
        }
        app.snapshot_ui.forking = false;
        assert!(app.on_window_should_close(window, cx));
    });
}

fn close_snapshot_app(cx: &mut TestAppContext, app: &Entity<HeronApp>) {
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn snapshot_keyboard_changes_comparison_only_after_activation(cx: &mut TestAppContext) {
    let fixture = setup_snapshot_project();
    let (app, view) = open_snapshot_window(cx, &fixture);
    click_snapshot(view, "btn-view-snapshots");
    click_snapshot(view, "snapshot-capture");
    pump_snapshot_until(view, &app, |app| {
        !app.snapshot_ui.capturing && app.snapshot_ui.base.is_some()
    });
    let first = app.read_with(&*view, |app, _| {
        app.snapshot_ui.base.as_ref().unwrap().id.clone()
    });
    let source = fixture.project.join("code/a.py");
    fs::write(&source, "print('updated')\n").unwrap();
    click_snapshot(view, "snapshot-capture");
    pump_snapshot_until(view, &app, |app| {
        !app.snapshot_ui.capturing && app.snapshot_ui.base.as_ref().is_some_and(|b| b.id != first)
    });
    super::tests::tab_navigation::tab_to_list(view, &app);
    view.simulate_keystrokes("down");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_ne!(app.snapshot_ui.base.as_ref().unwrap().id, first)
    });
    super::tests::tab_navigation::press_control(view, "space");
    pump_snapshot_until(view, &app, |app| {
        !app.snapshot_ui.inspecting && app.snapshot_ui.base.as_ref().is_some_and(|b| b.id == first)
    });
    app.read_with(&*view, |app, _| {
        assert_eq!(app.snapshot_ui.diff.as_ref().unwrap().changes.len(), 1);
        assert!(!app.snapshot_ui.confirming_restore);
    });
    assert_eq!(fs::read_to_string(source).unwrap(), "print('updated')\n");
    close_snapshot_app(view, &app);
}

#[gpui::test]
fn snapshot_comparison_results_stay_on_the_snapshot_page(cx: &mut TestAppContext) {
    let fixture = setup_snapshot_project();
    let (app, view) = open_snapshot_window(cx, &fixture);
    click_snapshot(view, "btn-view-snapshots");
    click_snapshot(view, "snapshot-capture");
    pump_snapshot_until(view, &app, |app| {
        !app.snapshot_ui.capturing && app.snapshot_ui.base.is_some()
    });

    for changes in 0..=1 {
        if changes == 1 {
            fs::write(fixture.project.join("code/a.py"), "print('changed')\n").unwrap();
        }
        click_snapshot(view, "snapshot-inspect");
        pump_snapshot_until(view, &app, |app| !app.snapshot_ui.inspecting);
        app.read_with(&*view, |app, _| {
            assert_eq!(
                app.snapshot_ui.diff.as_ref().unwrap().changes.len(),
                changes
            );
            assert_eq!(
                app.status.message,
                if changes == 0 {
                    "磁盘上的项目文件与快照一致"
                } else {
                    "已核对 1 项项目变化"
                }
            );
        });
        click_snapshot(view, "btn-view-settings");
        app.read_with(&*view, |app, _| {
            assert_eq!(app.center_view, CenterView::Settings);
            assert_eq!(app.status.message, Status::ready().message);
        });
        click_snapshot(view, "btn-view-snapshots");
    }

    // Deliver a late comparison while Settings has its own feedback.
    app.update_in(view, |app, window, cx| {
        app.inspect_project_changes(window, cx);
        assert!(app.snapshot_ui.inspecting);
        app.switch_center_view(CenterView::Settings, window, cx);
        app.status = Status {
            tone: Tone::Warn,
            message: "设置未保存".into(),
        };
    });
    pump_snapshot_until(view, &app, |app| !app.snapshot_ui.inspecting);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.status.message, "设置未保存");
        assert_eq!(app.snapshot_ui.diff.as_ref().unwrap().changes.len(), 1);
    });
    close_snapshot_app(view, &app);
}

#[gpui::test]
fn snapshot_capture_diff_restore_and_open_fork(cx: &mut TestAppContext) {
    let fixture = setup_snapshot_project();
    let (app, cx) = open_snapshot_window(cx, &fixture);
    click_snapshot(cx, "btn-view-snapshots");
    assert_snapshot_layout(cx, 1440., 900.);
    click_snapshot(cx, "snapshot-capture");
    pump_snapshot_until(cx, &app, |app| {
        app.snapshot_ui.base.is_some() && !app.snapshot_ui.capturing
    });
    assert!(!fixture.project.join("theory/links.yaml").exists());
    let base_id = app.read_with(&*cx, |app, _| {
        app.snapshot_ui.base.as_ref().unwrap().id.clone()
    });

    fs::write(fixture.project.join("code/a.py"), "print('local alpha')\n").unwrap();
    fs::write(
        fixture.project.join("code/b.py"),
        "def beta():\n    return 2\n",
    )
    .unwrap();
    fs::write(fixture.project.join("code/added.py"), "print('later')\n").unwrap();
    fs::write(fixture.project.join("theory/note.md"), "# Local note\n").unwrap();
    click_snapshot(cx, "snapshot-inspect");
    pump_snapshot_until(cx, &app, |app| {
        app.snapshot_ui.diff.is_some() && !app.snapshot_ui.inspecting
    });
    app.read_with(&*cx, |app, _| {
        let ui = &app.snapshot_ui;
        assert_eq!(ui.selected, vec!["code/a.py", "code/b.py"]);
        let diff = ui.diff.as_ref().unwrap();
        assert_eq!(diff.changes.len(), 4);
        assert!(diff
            .changes
            .iter()
            .any(|row| row.path == "code/added.py" && !row.eligible));
        assert!(diff
            .changes
            .iter()
            .any(|row| row.path == "theory/note.md" && !row.eligible));
    });

    click_snapshot(cx, "snapshot-diff-0");
    pump_snapshot_until(cx, &app, |app| {
        app.snapshot_ui.pair.is_some() && app.snapshot_ui.loading_pair.is_none()
    });
    app.read_with(&*cx, |app, _| {
        let pair = app.snapshot_ui.pair.as_ref().unwrap();
        assert_eq!(pair.path, "code/a.py");
        assert!(pair.current.contains("local alpha"));
        assert!(pair.snapshot.contains("print('alpha')"));
        assert!(app.snapshot_pair_row_count() > 0);
    });
    assert!(cx.debug_bounds("snapshot-diff-panel").is_some());
    assert!(cx.debug_bounds("snapshot-diff-current").is_some());
    assert!(cx.debug_bounds("snapshot-diff-snapshot").is_some());

    click_snapshot(cx, "snapshot-restore");
    assert!(app.read_with(&*cx, |app, _| app.snapshot_ui.confirming_restore));
    fs::write(fixture.project.join("code/a.py"), "print('race')\n").unwrap();
    click_snapshot(cx, "snapshot-confirm-restore");
    pump_snapshot_until(cx, &app, |app| !app.snapshot_ui.restoring);
    let failure = app.read_with(&*cx, |app, _| {
        let error = app.snapshot_ui.error.as_ref().unwrap();
        assert!(error.contains("已变化"));
        assert_eq!(error, &app.status.message);
        error.clone()
    });
    assert!(cx.debug_bounds("status-message").is_some());
    assert!(cx.debug_bounds("snapshot-error").is_none());
    click_snapshot(cx, "btn-view-settings");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Settings);
        assert_eq!(app.status.message, failure);
    });
    click_snapshot(cx, "btn-view-snapshots");
    app.update(&mut *cx, |app, cx| {
        app.status = Status {
            tone: Tone::Warn,
            message: "另有未保存的草稿".to_string(),
        };
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("status-message").is_some());
    assert!(cx.debug_bounds("snapshot-error").is_some());
    assert_eq!(
        fs::read_to_string(fixture.project.join("code/a.py")).unwrap(),
        "print('race')\n"
    );
    assert_eq!(
        fs::read_to_string(fixture.project.join("code/b.py")).unwrap(),
        "def beta():\n    return 2\n"
    );

    click_snapshot(cx, "snapshot-inspect");
    pump_snapshot_until(cx, &app, |app| {
        app.snapshot_ui.diff.is_some() && !app.snapshot_ui.inspecting
    });
    click_snapshot(cx, "snapshot-restore");
    click_snapshot(cx, "snapshot-confirm-restore");
    pump_snapshot_until(cx, &app, |app| {
        !app.snapshot_ui.restoring && app.snapshot_ui.mode.is_none()
    });
    app.read_with(&*cx, |app, _| {
        assert!(app.snapshot_ui.error.is_none());
        assert!(app.status.tone == Tone::Success);
    });
    assert!(cx.debug_bounds("snapshot-error").is_none());
    assert_eq!(
        fs::read_to_string(fixture.project.join("code/a.py")).unwrap(),
        "print('alpha')\n"
    );
    assert_eq!(
        fs::read_to_string(fixture.project.join("code/b.py")).unwrap(),
        "def beta():\n    return 1\n"
    );
    assert_eq!(
        fs::read_to_string(fixture.project.join("theory/note.md")).unwrap(),
        "# Local note\n"
    );
    assert!(fixture.project.join("code/added.py").exists());

    click_snapshot(cx, "snapshot-fork-mode");
    click_snapshot(cx, "snapshot-fork-name");
    cx.simulate_input("复现🙂");
    click_snapshot(cx, "snapshot-fork-create");
    pump_snapshot_until(cx, &app, |app| {
        app.snapshot_ui.fork_target.is_some() && !app.snapshot_ui.forking
    });
    let fork = app.read_with(&*cx, |app, _| app.snapshot_ui.fork_target.clone().unwrap());
    assert_eq!(
        fork,
        fs::canonicalize(fixture.data.join("research-copies/复现🙂")).unwrap()
    );
    assert_eq!(
        fs::read_to_string(fork.join("code/a.py")).unwrap(),
        "print('alpha')\n"
    );
    assert_eq!(
        fs::read_to_string(fork.join("code/b.py")).unwrap(),
        "def beta():\n    return 1\n"
    );
    assert_eq!(
        fs::read_to_string(fork.join("theory/note.md")).unwrap(),
        "# Note\n"
    );
    assert!(!fork.join("code/added.py").exists());
    assert!(!fork.join("theory/links.yaml").exists());

    let previous_generation = app.read_with(&*cx, |app, _| app.snapshot_generation);
    click_snapshot(cx, "snapshot-open-fork");
    pump_snapshot_until(cx, &app, |app| {
        app.session
            .as_ref()
            .is_some_and(|session| session.root() == fork)
            && app.center_view == CenterView::Document
    });
    app.read_with(&*cx, |app, _| {
        assert!(app.snapshot_generation != previous_generation);
        assert!(app.snapshot_ui.base.is_none());
        assert_eq!(app.session.as_ref().unwrap().root(), fork);
    });
    assert!(base_id.len() == 64);
    close_snapshot_app(cx, &app);
}

#[gpui::test]
fn snapshot_fork_input_ime_limits_and_compact_layout(cx: &mut TestAppContext) {
    let fixture = setup_snapshot_project();
    let (app, cx) = open_snapshot_window(cx, &fixture);
    click_snapshot(cx, "btn-view-snapshots");
    click_snapshot(cx, "snapshot-capture");
    pump_snapshot_until(cx, &app, |app| app.snapshot_ui.base.is_some());
    click_snapshot(cx, "snapshot-fork-mode");
    click_snapshot(cx, "snapshot-fork-name");
    cx.simulate_input(&"界".repeat(100));
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.snapshot_ui.fork_name.chars().count(), 80);
    });

    app.update_in(cx, |app, window, cx| {
        app.snapshot_set_selected_text_range(0..40, window, cx);
    });
    cx.simulate_input(&"x".repeat(80));
    app.read_with(&*cx, |app, _| {
        let name = &app.snapshot_ui.fork_name;
        assert_eq!(name.chars().count(), 80);
        assert_eq!(name.chars().take(40).collect::<String>(), "x".repeat(40));
        assert_eq!(name.chars().skip(40).collect::<String>(), "界".repeat(40));
    });

    app.update_in(cx, |app, window, cx| {
        app.focus_snapshot_field(SnapshotField::ForkName, window, cx);
        assert_eq!(app.active_input_target(window), Some(InputTarget::Snapshot));
        app.snapshot_set_selected_text_range(0..80, window, cx);
        app.replace_text_in_range(None, "", window, cx);
        app.replace_and_mark_text_in_range(None, "复", Some(0..1), window, cx);
        assert_eq!(app.snapshot_marked_text_range(), Some(0..1));
    });
    click_snapshot(cx, "btn-view-settings");
    app.update_in(cx, |app, window, cx| {
        assert_eq!(app.center_view, CenterView::Snapshots);
        assert_eq!(app.active_input_target(window), Some(InputTarget::Snapshot));
        assert_eq!(app.snapshot_marked_text_range(), Some(0..1));
        app.replace_text_in_range(None, "复现", window, cx);
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.snapshot_ui.fork_name, "复现");
        assert_eq!(app.snapshot_marked_text_range(), None);
    });
    cx.simulate_keystrokes("escape");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.snapshot_ui.active_field, None);
    });

    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    assert_snapshot_layout(cx, 960., 640.);
    for selector in [
        "snapshot-fork-panel",
        "snapshot-fork-name",
        "snapshot-fork-create",
        "snapshot-fork-local",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing {selector} at 960x640"));
        let root = cx.debug_bounds("heron-root").unwrap();
        assert!(bounds.size.width > px(0.));
        assert!(bounds.origin.x >= root.origin.x);
        assert!(bounds.right() <= root.right());
        assert!(bounds.bottom() <= root.bottom());
    }
    close_snapshot_app(cx, &app);
}

#[gpui::test]
fn snapshot_capture_blocks_dirty_source_and_discards_stale_generation(cx: &mut TestAppContext) {
    let fixture = setup_snapshot_project();
    let (app, cx) = open_snapshot_window(cx, &fixture);
    app.update_in(cx, |app, window, cx| {
        app.open_document("code/a.py", cx);
        app.start_editing(window, cx);
    });
    cx.simulate_input("draft ");
    click_snapshot(cx, "btn-view-snapshots");
    app.update_in(cx, |app, window, _| {
        assert_eq!(app.center_view, CenterView::Snapshots);
        assert!(app.root_focus.is_focused(window));
    });
    click_snapshot(cx, "snapshot-capture");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(app.snapshot_ui.base.is_none());
        assert!(app
            .snapshot_ui
            .error
            .as_deref()
            .is_some_and(|error| error.contains("草稿")));
    });

    app.update_in(cx, |app, window, cx| {
        app.save_editor(window, cx);
        app.capture_project_snapshot(window, cx);
        app.reset_snapshots_for_project();
    });
    pump_snapshot_until(cx, &app, |app| !app.snapshot_ui.capturing);
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(app.snapshot_ui.base.is_none());
        assert!(!app.snapshot_ui.capturing);
    });
    close_snapshot_app(cx, &app);
}
