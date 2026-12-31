use super::super::commands::Operation;
use super::*;

fn strip_point(app: &HeronApp, line: usize) -> Point<Pixels> {
    let anchors = &app.reading_pair.as_ref().unwrap().anchors;
    assert_eq!(app.page_frames().count(), 1, "{}", app.status.message);
    let link = app
        .page_links()
        .find(|(_, link, _)| link.code.start == line as u32)
        .unwrap()
        .1;
    let routes = anchors.blocks.painted_routes.borrow();
    let route = routes.get(&link.id).expect("no painted strip crossing");
    let target = app.editor_scroll.bounds().left() - px(10.);
    let nearest = (0..=1000)
        .filter_map(|step| route.at(step as f32 / 1000.))
        .min_by_key(|position| (position.x - target).abs())
        .unwrap();
    assert!((nearest.x - target).abs() < px(2.), "{route:?}");
    point(target, nearest.y)
}

fn selected_line(app: &HeronApp) -> u32 {
    app.page_links()
        .find(|(_, link, _)| app.selected_link.as_ref() == Some(&link.id))
        .unwrap()
        .1
        .code
        .start
}

fn click_inspector(view: &mut VisualTestContext, selector: &'static str) {
    if view.debug_bounds("desk-pair-inspector").is_none() {
        click(view, "desk-toggle-inspector");
    }
    click(view, selector);
}

#[gpui::test]
fn cancelled_port_at_the_seam_does_not_label_the_next_split_drag(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = locked::paired(cx, &fixture);
    click(view, "desk-toggle-sidebar");
    click(view, "desk-toggle-inspector");
    let seam = view.debug_bounds("desk-split").unwrap().center().x;
    let inspector = view.debug_bounds("desk-pair-inspector").unwrap();
    assert_eq!(seam, inspector.left() * 0.5);
    // 导线槽把两栏拉开后，接缝（拖动热区）落在槽中央，端口挂在源码栏左缘。
    let source_left = app.read_with(&*view, |app, _| {
        app.reading_pair.as_ref().unwrap().source_start()
    });
    assert!(source_left > seam);
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, &app);
    let (edge, _hit, initial) = app.read_with(&*view, |app, _| {
        let hit = strip_point(app, 10);
        assert!((app.editor_scroll.bounds().left() - source_left).abs() <= px(1.));
        assert!((hit.x - (source_left - px(10.))).abs() <= px(1.));
        // 接缝 ±2px 是分隔条本体热区（S3b，chrome 压在内容之上），所以压端口要落在
        // 接缝内侧 4px 的点上——端口自己的命中区照样覆盖它。
        (
            point(source_left + px(4.), source_line(app, 10).y),
            hit,
            revision(app),
        )
    });
    drag(view, &app, edge, edge, true);
    app.read_with(&*view, |app, _| {
        assert!(app.status.tone == Tone::PaperCancelled);
    });
    // 压点必须同时满足：在 seam_core 内（|x - seam| < 2）且不在任何端口 hit_area 内；找不到直接 panic 不 fallback。
    let press = app.read_with(&*view, |app, _| {
        (0..=80)
            .map(|i| -2.0 + i as f32 * 0.05)
            .map(|dx| point(seam + px(dx), source_line(app, 10).y))
            .find(|p| (p.x - seam).abs() < px(2.) && !app.port_hit_at(*p))
            .expect("seam_core ±2px 内找不到不在端口热区里的压点")
    });
    app.read_with(&*view, |app, _| {
        assert!((press.x - seam).abs() < px(2.));
        assert!(!app.port_hit_at(press));
    });
    view.simulate_mouse_down(press, MouseButton::Left, Modifiers::none());
    let moved = press - at(96., 0.);
    view.simulate_mouse_move(moved, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    let guide = view.debug_bounds("desk-split-guide").unwrap();
    assert_eq!(guide.center().x, seam - px(96.));
    view.executor().advance_clock(Duration::from_millis(281));
    view.run_until_parked();
    let preview = view.debug_bounds("desk-split").unwrap();
    assert_eq!(preview.center().x, seam - px(96.));
    app.read_with(&*view, |app, _| {
        assert!(app.wire_drag().is_none());
        assert!(app.status.tone == Tone::Info);
        assert_eq!(app.status.message, Status::ready().message);
    });
    view.simulate_keystrokes("escape");
    view.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    let restored = view.debug_bounds("desk-split").unwrap();
    assert_eq!(restored.center().x, seam);
    app.read_with(&*view, |app, _| assert_eq!(revision(app), initial));
}

#[gpui::test]
fn port_center_at_seam_core_takes_port_instead_of_split(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = locked::paired(cx, &fixture);
    click(view, "desk-toggle-sidebar");
    click(view, "desk-toggle-inspector");
    let seam = view.debug_bounds("desk-split").unwrap().center().x;
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, &app);
    view.run_until_parked();

    // 端口挂在源码栏左缘（导线槽跨过接缝），压端口圆心必须由端口接管而不是分栏。
    let center = app.read_with(&*view, |app, _| {
        let hits = app
            .reading_pair
            .as_ref()
            .unwrap()
            .anchors
            .blocks
            .painted_port_hits
            .borrow();
        hits.iter()
            .map(|r| r.center())
            .find(|p| app.port_hit_at(*p))
            .expect("前提：存在圆心落在端口 hit_area 内的端口")
    });
    app.read_with(&*view, |app, _| {
        assert!(app.port_hit_at(center));
        // 导线槽把接缝与端口分开：接缝核心不再是端口命中区，压它只能起分栏。
        assert!(
            !app.port_hit_at(point(seam, center.y)),
            "接缝核心不该命中端口"
        );
    });
    view.simulate_mouse_down(center, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    let moved = center + at(28., 8.);
    view.simulate_mouse_move(moved, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    let after_split_x = view.debug_bounds("desk-split").unwrap().center().x;
    app.read_with(&*view, |app, _| {
        assert!(
            app.wire_drag().is_some(),
            "压端口圆心应起连线拖动而不是分栏：{}",
            app.status.message
        );
        assert_eq!(after_split_x, seam, "分栏不能被拖动");
    });
    view.simulate_keystrokes("escape");
    view.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
}

#[gpui::test]
fn strip_selects_each_wire_and_replacement_preserves_old_blocks(cx: &mut TestAppContext) {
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
    drag_box(view);
    click(view, "desk-connect");
    let (id, first, second, paper) = app.read_with(&*view, |app, _| {
        assert_eq!(selected_line(app), 10);
        (
            app.selected_link.clone().unwrap(),
            source_line(app, 3),
            source_line(app, 7),
            paper_frame(app),
        )
    });
    for position in [first, second] {
        view.simulate_click(position, Modifiers::none());
        view.run_until_parked();
        click(view, "desk-code-block");
        wait_saved(view, &app);
    }
    view.simulate_click(paper.center(), Modifiers::none());
    view.run_until_parked();
    let initial = app.read_with(&*view, |app, _| revision(app));
    click_inspector(view, "pair-inspector-replace");
    view.simulate_keystrokes("escape");
    wait_saved(view, &app);
    let (first, second, paper) = app.read_with(&*view, |app, _| {
        (source_line(app, 3), source_line(app, 7), paper_frame(app))
    });
    click_inspector(view, "pair-inspector-replace");
    view.simulate_click(paper.center(), Modifiers::none());
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| assert_eq!(revision(app), initial));
    click_inspector(view, "pair-inspector-replace");
    view.simulate_click(first, Modifiers::none());
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), initial + 1, "{}", app.status.message);
        assert_eq!(app.selected_link.as_ref(), Some(&id));
        assert_eq!(selected_line(app), 3);
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .code_blocks
            .iter()
            .any(|block| block.code.start == 10));
    });
    click(view, "btn-undo");
    app.read_with(&*view, |app, _| assert_eq!(selected_line(app), 10));
    click(view, "btn-redo");
    app.read_with(&*view, |app, _| assert_eq!(selected_line(app), 3));
    drag(
        view,
        &app,
        second - at(EDITOR_GUTTER_WIDTH - 4., 0.),
        paper.center(),
        false,
    );
    for line in [3, 7, 3] {
        let hit = app.read_with(&*view, |app, _| strip_point(app, line));
        view.simulate_click(hit, Modifiers::none());
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            assert_eq!(selected_line(app), line as u32, "{hit:?}")
        });
    }
    let hit = app.read_with(&*view, |app, _| strip_point(app, 7));
    let center = view.debug_bounds("desk-split").unwrap().center();
    for delta in [at(0., 0.), at(1., 12.), at(-96., 3.)] {
        view.simulate_mouse_down(hit, MouseButton::Left, Modifiers::none());
        view.simulate_mouse_move(hit + delta, MouseButton::Left, Modifiers::none());
        view.run_until_parked();
        assert!(
            view.debug_bounds("desk-split-guide").is_none(),
            "拖连线不应带出分栏预览"
        );
        if delta.y != px(12.) {
            view.simulate_keystrokes("escape");
        }
        view.simulate_mouse_up(hit, MouseButton::Left, Modifiers::none());
        view.run_until_parked();
        assert_eq!(view.debug_bounds("desk-split").unwrap().center(), center);
        app.read_with(&*view, |app, _| assert_eq!(selected_line(app), 3));
    }
    view.simulate_click(second, Modifiers::none());
    view.run_until_parked();
    let before = app.read_with(&*view, |app, _| {
        assert_eq!(selected_line(app), 7);
        assert_eq!(app.editor.as_ref().unwrap().selection().start.line, 6);
        revision(app)
    });
    let first_wire = app.read_with(&*view, |app, _| strip_point(app, 3));
    view.simulate_click(first_wire, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(selected_line(app), 3);
        assert_eq!(revision(app), before);
    });
    click_inspector(view, "pair-inspector-replace");
    view.simulate_click(second, Modifiers::none());
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before);
        assert_eq!(selected_line(app), 3);
    });
    click(view, "pair-inspector-disconnect");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before + 1, "{}", app.status.message);
        assert_eq!(app.page_links().count(), 1);
        assert_eq!(app.page_frames().count(), 1);
        assert_eq!(
            app.session
                .as_ref()
                .unwrap()
                .registry()
                .file
                .code_blocks
                .len(),
            3
        );
    });
    click(view, "btn-undo");
    app.read_with(&*view, |app, _| assert_eq!(selected_line(app), 3));
    let start = paper.origin + at(0., 120.);
    let end = paper.bottom_right() + at(0., 120.);
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    click(view, "desk-paper-block");
    wait_saved(view, &app);
    let target = app.read_with(&*view, |app, _| app.selected_region.clone());
    view.simulate_click(paper.center(), Modifiers::none());
    view.run_until_parked();
    click_inspector(view, "pair-inspector-replace");
    view.simulate_click(paper.center() + at(0., 120.), Modifiers::none());
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_region, target, "{}", app.status.message);
        assert_eq!(app.page_links().count(), 2);
        assert_eq!(app.page_frames().count(), 2);
    });
}

#[gpui::test]
fn protected_repeat_drag_warns_before_release_and_keeps_the_link(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = locked::paired(cx, &fixture);
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, &app);
    app.update_in(view, |app, _, cx| {
        let mut link = app.page_links().next().unwrap().1.clone();
        link.role = Role::Reference;
        app.session.as_mut().unwrap().upsert_link(link).unwrap();
        cx.notify();
    });
    view.run_until_parked();
    let (gutter, paper, before) = app.read_with(&*view, |app, _| {
        let link = app.page_links().next().unwrap().1;
        assert_eq!(link.role, Role::Reference);
        (
            source_line(app, link.code.start as usize) - at(EDITOR_GUTTER_WIDTH - 4., 0.),
            paper_frame(app).center(),
            revision(app),
        )
    });
    view.simulate_mouse_down(gutter, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(paper, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.wire_drag().unwrap().hint(), "此关联受保护，无法断开");
        assert_eq!(revision(app), before);
    });
    view.simulate_mouse_up(paper, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.wire_drag().is_none());
        assert_eq!(app.status.message, "此关联受保护，无法断开");
        assert_eq!(revision(app), before);
        assert_eq!(app.page_links().count(), 1);
    });
    assert!(view.debug_bounds("desk-wire-transfer").is_none());
}

#[gpui::test]
fn disconnect_transfers_note_and_position_only_after_confirmation(cx: &mut TestAppContext) {
    transfer_note(cx, false);
}

#[gpui::test]
fn transfer_keeps_one_summary_and_frame_when_only_other_source_is_linked(cx: &mut TestAppContext) {
    transfer_note(cx, true);
}

fn transfer_note(cx: &mut TestAppContext, second_source: bool) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    if second_source {
        fs::copy(project.join("src/train.py"), project.join("src/eval.py")).unwrap();
    }
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    click(view, "desk-connect");
    if second_source {
        app.update_in(view, |app, _, cx| {
            let mut other = app.page_links().next().unwrap().1.clone();
            other.id = "lnk_other_source".into();
            other.code.path = "src/eval.py".into();
            app.session.as_mut().unwrap().upsert_link(other).unwrap();
            cx.notify();
        });
        view.run_until_parked();
    }
    click_inspector(view, "pair-inspector-edit");
    view.simulate_input("留在原文旁边");
    click(view, "desk-note-save");
    let (id, region) = app.read_with(&*view, |app, _| {
        (
            app.selected_link.clone().unwrap(),
            app.selected_region.clone().unwrap(),
        )
    });
    let card: &'static str = Box::leak(format!("paper-note-{id}").into_boxed_str());
    let retained: &'static str = Box::leak(format!("paper-note-{region}").into_boxed_str());
    let from = view.debug_bounds(card).unwrap().center();
    let to = from + at(175., 32.);
    view.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    view.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    let saved = view.debug_bounds(card).unwrap().origin;
    let page = view.debug_bounds("pdf-page").unwrap();
    let saved_left = (saved.x - page.left()) / page.size.width;
    let saved_top = (saved.y - page.top()) / page.size.height;
    let initial = app.read_with(&*view, |app, _| revision(app));
    click_inspector(view, "pair-inspector-replace");
    assert!(view.debug_bounds("desk-wire-cancel").is_none());
    let (gutter, paper) = app.read_with(&*view, |app, _| {
        let line = app.page_links().next().unwrap().1.code.start;
        (
            source_line(app, line as usize) - at(EDITOR_GUTTER_WIDTH - 4., 0.),
            paper_frame(app),
        )
    });
    // 再连一次含注释的线：拒绝，不弹确认框、不动那条线（S3 规格二.A）。
    let refusal = "含注释 · 先清除再断开";
    view.simulate_mouse_down(gutter, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(paper.center(), MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.wire_drag().unwrap().hint(), refusal);
        assert_eq!(revision(app), initial);
    });
    view.simulate_mouse_up(paper.center(), MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.wire_drag().is_none());
        assert_eq!(app.status.message, refusal);
        assert_eq!(revision(app), initial);
        assert_eq!(app.page_links().next().unwrap().1.note, "留在原文旁边");
        let blocks = &app.reading_pair.as_ref().unwrap().anchors.blocks;
        assert!(blocks.operation.is_none());
    });
    assert!(view.debug_bounds("desk-wire-transfer").is_none());
    // 明确选择「保留到原文并断开」仍然走确认，这条动词没有被砍。
    click(view, "pair-inspector-disconnect");
    app.read_with(&*view, |app, _| {
        let blocks = &app.reading_pair.as_ref().unwrap().anchors.blocks;
        assert!(matches!(&blocks.operation, Some(Operation::Transfer(wire)) if wire == &id));
    });
    click(view, "desk-wire-transfer");
    wait_saved(view, &app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), initial + 1, "{}", app.status.message);
        assert_eq!(app.page_links().count(), 0);
        assert_eq!(app.page_frames().count(), 1);
        assert_eq!(app.paper_summaries().count(), 1);
        assert_eq!(
            app.paper_summaries().next().unwrap().0.summary,
            "留在原文旁边"
        );
        let session = app.session.as_ref().unwrap();
        assert!(session
            .margin_position("papers/fixture.pdf", &format!("pdf-link-note:{id}"))
            .is_none());
        assert!(session
            .margin_position("papers/fixture.pdf", &format!("pdf-region-note:{region}"))
            .is_some());
    });
    assert_eq!(view.debug_bounds(retained).unwrap().origin, saved);
    click(view, "btn-undo");
    assert_eq!(view.debug_bounds(card).unwrap().origin, saved);
    click(view, "btn-redo");
    assert_eq!(view.debug_bounds(retained).unwrap().origin, saved);
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap()
    });
    let (app, view) = cx.add_window_view(move |_, cx| {
        HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx)
    });
    view.simulate_resize(size(px(1440.), px(900.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    let reopened = view.debug_bounds("pdf-page").unwrap();
    let restored = view.debug_bounds(retained).unwrap().origin;
    assert!((restored.x - reopened.left() - reopened.size.width * saved_left).abs() <= px(1.));
    assert!((restored.y - reopened.top() - reopened.size.height * saved_top).abs() <= px(1.));
    if second_source {
        for (path, count) in [("src/eval.py", 1), ("src/train.py", 0)] {
            app.update_in(view, |app, _, cx| {
                assert!(app.load_paired_source(path, None, cx))
            });
            view.run_until_parked();
            app.read_with(&*view, |app, _| {
                assert_eq!(app.page_links().count(), count);
                assert!(app.page_links().all(|(_, link, _)| link.code.path == path));
                assert_eq!(app.page_frames().count(), 1);
                assert_eq!(app.paper_summaries().count(), 1);
            });
            assert_eq!(view.debug_bounds(retained).unwrap().origin, restored);
        }
    }
    click(view, retained);
    app.read_with(&*view, |app, _| assert!(app.editing_paper_note()));
    view.simulate_input("补充");
    click(view, "desk-note-save");
    app.read_with(&*view, |app, _| {
        assert!(app
            .paper_summaries()
            .next()
            .unwrap()
            .0
            .summary
            .contains("补充"))
    });
}
