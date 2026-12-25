use super::super::geometry::FrameEdge;
use super::*;

fn region_area(app: &HeronApp, id: &str) -> PageArea {
    app.page_frames()
        .find(|(_, region_id, _)| *region_id == id)
        .map(|(area, _, _)| area.clone())
        .expect("region visible on page")
}

fn screen_bounds(app: &HeronApp, id: &str) -> Bounds<Pixels> {
    let pair = app.reading_pair.as_ref().unwrap();
    let layout = pair.anchors.layout.get().unwrap();
    let area = app
        .page_frames()
        .find(|(_, region_id, _)| *region_id == id)
        .unwrap()
        .0;
    layout.area(area)
}

fn save_box(
    view: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    start: Point<Pixels>,
    end: Point<Pixels>,
) -> String {
    let origin = view.debug_bounds("pdf-page").unwrap().origin;
    drag(view, origin + start, origin + end);
    release(view, origin + end);
    app.update_in(view, |app, _, cx| app.save_pdf_block(cx));
    pump_visual_until(view, app, |app| !app.paper_box_active());
    app.read_with(&*view, |app, _| {
        let id = app.selected_region.clone().expect("saved block selected");
        assert_eq!(region_area(app, &id).page as usize, 1);
        id
    })
}

/// 从框体内部起手拖动整框。
///
/// 「起点落在框体内算移动还是算新建子框」属于分发层，基线里它还挂在
/// `event.modifiers.alt` 这个旧三模式残留的开关后面。这条测试测的是移动本身
/// 的语义（只提交一次、undo/redo/Esc），所以从整框拖动入口起手，
/// 不把断言钉在某个修饰键上——修饰键随 S2 的按起点判定一起变，语义不变。
fn drag_frame_body(
    view: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    start: Point<Pixels>,
    end: Point<Pixels>,
) {
    app.update_in(view, |app, window, cx| {
        let layout = app
            .reading_pair
            .as_ref()
            .unwrap()
            .anchors
            .layout
            .get()
            .unwrap();
        assert!(
            app.begin_frame_move(layout, start, window, cx),
            "框体内的起点应能开始整框拖动"
        );
    });
    view.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
}

#[gpui::test]
fn box_body_drag_moves_once_and_undo_esc_restore(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let id = save_box(view, &app, at(130., 130.), at(370., 270.));
    let (before, rev0, page) = app.read_with(&*view, |app, _| {
        let page = app
            .reading_pair
            .as_ref()
            .unwrap()
            .anchors
            .layout
            .get()
            .unwrap()
            .page;
        (region_area(app, &id), revision(app), page)
    });
    let center = app.read_with(&*view, |app, _| screen_bounds(app, &id).center());
    let end = center + at(36., 28.);
    drag_frame_body(view, &app, center, end);
    app.read_with(&*view, |app, _| {
        assert!(app.frame_drag().is_some(), "{}", app.status.message);
        assert_eq!(revision(app), rev0);
        let persisted = app
            .session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .regions
            .iter()
            .find(|region| region.id == id)
            .unwrap();
        assert_eq!(persisted.theory.area.as_ref(), Some(&before));
        assert_ne!(region_area(app, &id), before);
    });
    release(view, end);
    pump_visual_until(view, &app, |app| !app.paper_box_active());
    let moved = app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), rev0 + 1);
        region_area(app, &id)
    });
    let expected_dx = (px(36.) / page.size.width * UNIT).round() as u32;
    let expected_dy = (px(28.) / page.size.height * UNIT).round() as u32;
    assert_eq!(moved.left, before.left + expected_dx);
    assert_eq!(moved.right, before.right + expected_dx);
    assert_eq!(moved.top, before.top + expected_dy);
    assert_eq!(moved.bottom, before.bottom + expected_dy);

    click(view, "btn-undo");
    app.read_with(&*view, |app, _| assert_eq!(region_area(app, &id), before));
    click(view, "btn-redo");
    let rev_after_redo = app.read_with(&*view, |app, _| {
        assert_eq!(region_area(app, &id), moved);
        assert_ne!(revision(app), rev0 + 1);
        revision(app)
    });

    let esc_start = app.read_with(&*view, |app, _| screen_bounds(app, &id).center());
    let esc_end = esc_start + at(-24., 18.);
    drag_frame_body(view, &app, esc_start, esc_end);
    view.simulate_keystrokes("escape");
    release(view, esc_end);
    app.read_with(&*view, |app, _| {
        assert_eq!(region_area(app, &id), moved);
        assert_eq!(revision(app), rev_after_redo);
        assert!(app.selected_region.as_deref() == Some(id.as_str()));
    });
}

#[gpui::test]
fn four_corner_handles_resize_even_with_wire_connected(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    crate::app::reading_pair::drag_box(view);
    click(view, "desk-connect");
    pump_visual_until(view, &app, |app| {
        app.page_links().count() == 1 && !app.paper_box_active()
    });
    let id = app.read_with(&*view, |app, _| {
        app.selected_region.clone().expect("已连线的框处于选中")
    });
    let (links_before, blocks_before) = app.read_with(&*view, |app, _| {
        (
            app.page_links().count(),
            app.session
                .as_ref()
                .unwrap()
                .registry()
                .file
                .code_blocks
                .len(),
        )
    });
    for (left, top, delta) in [
        (true, true, at(-24., -20.)),
        (false, true, at(24., -20.)),
        (true, false, at(-24., 20.)),
        (false, false, at(24., 20.)),
    ] {
        // 悬停框体让把手出现（S3 语义），再移到角上按下。
        let hover_center = app.read_with(&*view, |app, _| screen_bounds(app, &id).center());
        view.simulate_mouse_move(hover_center, None, Modifiers::none());
        view.run_until_parked();
        let handle_center = app.read_with(&*view, |app, _| {
            let layout = app
                .reading_pair
                .as_ref()
                .unwrap()
                .anchors
                .layout
                .get()
                .unwrap();
            let frame = screen_bounds(app, &id);
            Handle::controls(app, frame, layout)
                .into_iter()
                .find(|(handle, _)| *handle == Handle::Corner { left, top })
                .map(|(_, bounds)| bounds.center())
                .expect("corner handle present")
        });
        assert!(
            app.read_with(&*view, |app, _| app.hits_resize_handle(handle_center)),
            "角点应命中 resize 把手"
        );
        let before = app.read_with(&*view, |app, _| region_area(app, &id));
        let end = handle_center + delta;
        drag(view, handle_center, end);
        app.read_with(&*view, |app, _| {
            assert!(
                app.selected_link.is_some(),
                "压角不应动连线选中：{left},{top}"
            );
        });
        release(view, end);
        pump_visual_until(view, &app, |app| !app.paper_box_active());
        app.read_with(&*view, |app, _| {
            let after = region_area(app, &id);
            assert_ne!(after, before, "压角拖动必须改 area：{left},{top}");
            assert_eq!(app.page_links().count(), links_before, "压角改大小不能断线");
            assert_eq!(
                app.session
                    .as_ref()
                    .unwrap()
                    .registry()
                    .file
                    .code_blocks
                    .len(),
                blocks_before
            );
        });
    }
}

#[gpui::test]
fn edge_handles_resize_single_axis_without_touching_other_edges(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let id = save_box(view, &app, at(150., 150.), at(390., 300.));
    for (side, delta) in [
        (FrameEdge::Right, at(28., 12.)),
        (FrameEdge::Left, at(-20., 10.)),
        (FrameEdge::Top, at(14., -18.)),
        (FrameEdge::Bottom, at(-12., 22.)),
    ] {
        let (handle_center, before, rev) = app.read_with(&*view, |app, _| {
            let pair = app.reading_pair.as_ref().unwrap();
            let layout = pair.anchors.layout.get().unwrap();
            let frame = screen_bounds(app, &id);
            let center = Handle::controls(app, frame, layout)
                .into_iter()
                .find(|(handle, _)| {
                    matches!(handle, Handle::Edge { side: candidate } if *candidate == side)
                })
                .map(|(_, bounds)| bounds.center())
                .expect("edge handle present on frame");
            (center, region_area(app, &id), revision(app))
        });
        let end = handle_center + delta;
        drag(view, handle_center, end);
        release(view, end);
        pump_visual_until(view, &app, |app| !app.paper_box_active());
        app.read_with(&*view, |app, _| {
            let after = region_area(app, &id);
            match side {
                FrameEdge::Left => {
                    assert_ne!(after.left, before.left);
                    assert_eq!(
                        (after.right, after.top, after.bottom),
                        (before.right, before.top, before.bottom)
                    );
                }
                FrameEdge::Right => {
                    assert_ne!(after.right, before.right);
                    assert_eq!(
                        (after.left, after.top, after.bottom),
                        (before.left, before.top, before.bottom)
                    );
                }
                FrameEdge::Top => {
                    assert_ne!(after.top, before.top);
                    assert_eq!(
                        (after.left, after.right, after.bottom),
                        (before.left, before.right, before.bottom)
                    );
                }
                FrameEdge::Bottom => {
                    assert_ne!(after.bottom, before.bottom);
                    assert_eq!(
                        (after.left, after.right, after.top),
                        (before.left, before.right, before.top)
                    );
                }
            }
            assert_eq!(revision(app), rev + 1, "{}", app.status.message);
        });
    }
}

#[gpui::test]
fn shift_drag_inside_frame_draws_child_without_moving_parent(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    let parent_id = save_box(view, &app, at(120., 120.), at(400., 300.));
    let (outer_before, rev) = app.read_with(&*view, |app, _| {
        (region_area(app, &parent_id), revision(app))
    });
    let center = app.read_with(&*view, |app, _| screen_bounds(app, &parent_id).center());
    let start = center + at(-40., -15.);
    let end = center + at(45., 35.);
    drag_with(
        view,
        start,
        end,
        Modifiers {
            shift: true,
            ..Modifiers::none()
        },
    );
    release(view, end);
    app.read_with(&*view, |app, _| {
        assert!(app.paper_draft_ready(), "{}", app.status.message);
        assert_eq!(region_area(app, &parent_id), outer_before);
        assert_eq!(revision(app), rev);
    });
    app.update_in(view, |app, _, cx| app.save_pdf_block(cx));
    pump_visual_until(view, &app, |app| !app.paper_box_active());
    app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        let child = file
            .regions
            .iter()
            .find(|region| region.id != parent_id)
            .expect("child region saved");
        assert_eq!(child.parent_id.as_deref(), Some(parent_id.as_str()));
        assert_eq!(region_area(app, &parent_id), outer_before);
    });
}

#[gpui::test]
fn wires_frames_and_selected_handles_are_available_without_any_mode_button(
    cx: &mut TestAppContext,
) {
    let fixture = setup_pdf_project(false);
    let (app, view, _) = paired(cx, &fixture);
    drag_box(view);
    click(view, "desk-connect");
    pump_visual_until(view, &app, |app| !app.paper_box_active());
    // 无模式：顶栏没有 pdf-mode-* 按钮，但连线、框、把手都要在。
    for gone in ["pdf-mode-text", "pdf-mode-box", "pdf-mode-wire"] {
        assert!(view.debug_bounds(gone).is_none(), "{gone} 应该已经删除");
    }
    let (moves, wires_present) = app.update_in(view, |app, _, cx| {
        let wires_present = app.render_pair_wires(cx).is_some();
        assert!(wires_present);
        assert!(app.page_frames().next().is_some());
        assert!(app.page_links().next().is_some());
        let pair = app.reading_pair.as_ref().unwrap();
        let layout = pair.anchors.layout.get().unwrap();
        let frame = app
            .page_frames()
            .find(|(_, id, _)| app.selected_region.as_deref() == Some(*id))
            .map(|(area, _, _)| layout.area(area));
        let grip = frame.map(|frame| Handle::controls(app, frame, layout)[0].1.center());
        let movable = grip.is_some_and(|grip| app.hits_adjustment(layout, grip));
        (movable, wires_present)
    });
    assert!(moves && wires_present);
}
