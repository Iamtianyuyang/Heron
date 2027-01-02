use super::geometry;
use super::*;
use crate::app::reading_pair::page_loaded;
use crate::app::tests::{click, pump_visual_until, setup_pdf_project, Fixture};
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use heron_app::AnnotationRect;
use heron_pdf::NormalizedRect;

#[gpui::test]
fn annotate_mode_chip_is_visible_and_exits_inside_the_pdf_viewport(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = open_pure_pdf(cx, &fixture);
    click(view, "pdf-annot-highlight");
    view.run_until_parked();
    let page = view.debug_bounds("pdf-scroll").expect("viewport laid out");
    let chip = view
        .debug_bounds("pdf-annot-mode-chip")
        .expect("active tool shows a mode chip");
    let exit = view
        .debug_bounds("pdf-annot-mode-exit")
        .expect("mode chip offers an exit");
    // 整条提示要真的能看到，而不是只剩被页边卡片盖住的那一截。
    assert!(chip.size.width >= px(120.), "chip collapsed: {chip:?}");
    assert!(chip.size.height >= px(20.), "chip collapsed: {chip:?}");
    assert!(chip.left() >= page.left() && chip.top() >= page.top());
    assert!(chip.right() <= page.right() && chip.bottom() <= page.bottom());
    assert!(exit.left() >= chip.left() && exit.right() <= chip.right());
    assert!(exit.top() >= chip.top() && exit.bottom() <= chip.bottom());
    // 页面捕获层先拿到鼠标按下；它必须避让提示条，否则“退出”永远收不到点击。
    let label = chip.origin + point(px(24.), chip.size.height / 2.);
    app.read_with(&*view, |app, _| {
        assert!(app.annotation_press_blocked(label));
        assert!(
            !app.annotation_press_blocked(point(chip.right() + px(80.), chip.bottom() + px(80.)))
        );
    });
    view.simulate_click(label, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(
            app.pdf_annotations.highlight.is_none(),
            "clicking the mode chip must not start a highlight"
        );
        assert_eq!(app.pdf_annotation_tool(), Some(AnnotateTool::Highlight));
    });
    click(view, "pdf-annot-mode-exit");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.pdf_annotation_tool(), None);
        assert!(app.status.message.contains("已退出标注工具"));
    });
    assert!(view.debug_bounds("pdf-annot-mode-chip").is_none());
}

#[test]
fn normalized_rects_and_points_survive_zoom_without_drift() {
    let rect = AnnotationRect::from_normalized(0.2, 0.3, 0.4, 0.05).unwrap();
    for scale in [1.0_f32, 1.5, 2.0] {
        let page = Bounds::new(
            point(px(100. * scale), px(64. * scale)),
            size(px(680. * scale), px(880. * scale)),
        );
        let drawn = geometry::screen_rect(page, rect);
        let expected_origin = page.origin + point(page.size.width * 0.2, page.size.height * 0.3);
        assert!(f32::from((drawn.origin.x - expected_origin.x).abs()) < 1.0);
        assert!(f32::from((drawn.origin.y - expected_origin.y).abs()) < 1.0);
        assert!(f32::from((drawn.size.width - page.size.width * 0.4).abs()) < 1.0);
    }
}

#[test]
fn ink_thinning_and_polyline_hit_tolerance_are_stable() {
    let page = Bounds::new(point(px(0.), px(0.)), size(px(1000.), px(1000.)));
    let mut points = Vec::new();
    let start = AnnotationPoint::from_normalized(0.1, 0.2).unwrap();
    points.push(start);
    let tiny_step = AnnotationPoint::from_normalized(0.1005, 0.2005).unwrap();
    assert!(!geometry::push_ink_point(&mut points, tiny_step, 1000.));
    let next = AnnotationPoint::from_normalized(0.14, 0.2).unwrap();
    assert!(geometry::push_ink_point(&mut points, next, 1000.));
    let end = AnnotationPoint::from_normalized(0.3, 0.2).unwrap();
    assert!(geometry::push_ink_point(&mut points, end, 1000.));
    assert_eq!(points.len(), 3);
    assert!(geometry::hit_ink(page, &points, point(px(180.), px(204.))));
    assert!(!geometry::hit_ink(page, &points, point(px(180.), px(232.))));
    assert!(geometry::hit_ink(page, &[start], point(px(101.), px(200.))));
}

#[test]
fn floating_bar_flips_and_clamps_inside_viewport() {
    let viewport = Bounds::new(point(px(200.), px(48.)), size(px(800.), px(700.)));
    let bar_size = size(px(188.), px(28.));
    let top_anchor = Bounds::new(point(px(205.), px(52.)), size(px(80.), px(16.)));
    let below = geometry::bar_origin(viewport, top_anchor, bar_size);
    assert!(below.y >= top_anchor.bottom());
    assert!(below.x >= viewport.left() + px(8.));
    let bottom_anchor = Bounds::new(point(px(900.), px(730.)), size(px(80.), px(16.)));
    let above = geometry::bar_origin(viewport, bottom_anchor, bar_size);
    assert!(above.y + bar_size.height <= bottom_anchor.top() + px(1.));
    assert!(above.x + bar_size.width <= viewport.right());
}

fn open_pure_pdf<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<HeronApp>, &'a mut VisualTestContext) {
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, window, cx| {
        app.root_focus().focus(window, cx);
        app.open_document("papers/fixture.pdf", cx);
    });
    pump_visual_until(view, &app, |app| {
        page_loaded(app, 0)
            && app
                .document
                .as_ref()
                .and_then(|doc| doc.pdf.as_ref())
                .is_some_and(|pdf| pdf.texts.contains_key(&0))
            && !app.pdf_text.hint().starts_with("正在准备")
    });
    (app, view)
}

fn text_drag_ends(app: &HeronApp) -> (Point<Pixels>, Point<Pixels>) {
    let page = app.pdf_annotations.page_bounds.borrow().unwrap();
    let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
    let text = pdf.texts.get(&0).unwrap();
    let runs: Vec<_> = text
        .runs()
        .iter()
        .filter(|run| !run.text.trim().is_empty())
        .take(5)
        .collect();
    let center = |rect: heron_pdf::NormalizedRect| {
        page.origin
            + point(
                page.size.width * (rect.x + rect.width * 0.5),
                page.size.height * (rect.y + rect.height * 0.5),
            )
    };
    (center(runs.first().unwrap().rect), center(runs[4].rect))
}

fn selection_rects(view: &mut VisualTestContext, app: &Entity<HeronApp>) -> Vec<NormalizedRect> {
    let (start, end) = app.read_with(&*view, |app, _| text_drag_ends(app));
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        app.current_pdf_text_selection()
            .map(|(rects, _)| rects)
            .expect("drag selected text")
    })
}

#[gpui::test]
fn selection_bar_highlights_in_one_step_and_supports_undo_redo(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = open_pure_pdf(cx, &fixture);
    assert!(view.debug_bounds("pdf-annot-highlight").is_some());
    assert!(view.debug_bounds("pdf-annot-ink").is_some());
    assert!(view.debug_bounds("pdf-annot-note").is_some());

    let rects = selection_rects(view, &app);
    assert!(!rects.is_empty());
    assert!(view.debug_bounds("pdf-annot-apply-highlight").is_some());
    click(view, "pdf-annot-color-Green");
    pump_visual_until(view, &app, |app| {
        !app.pdf_annotations_busy()
            && app
                .session
                .as_ref()
                .is_some_and(|session| session.annotations().len() == 1)
    });
    app.read_with(&*view, |app, _| {
        let note = &app.session.as_ref().unwrap().annotations()[0];
        assert_eq!(note.color, AnnotationColor::Green);
        assert_eq!(app.page_annotations().len(), 1);
        assert!(app.current_pdf_text_selection().is_none());
    });
    view.run_until_parked();
    assert!(view.debug_bounds("pdf-annot-apply-highlight").is_none());

    click(view, "pdf-annot-highlight");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.pdf_annotation_tool(), Some(AnnotateTool::Highlight));
        assert_eq!(app.page_annotations().len(), 1);
    });
    view.simulate_keystrokes("escape");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.pdf_annotation_tool(), None);
        assert_eq!(app.page_annotations().len(), 1);
    });

    app.update_in(view, |app, _, cx| app.undo_action(cx));
    app.read_with(&*view, |app, _| {
        assert!(app.session.as_ref().unwrap().annotations().is_empty());
        assert_eq!(app.page_annotations().len(), 0);
    });
    app.update_in(view, |app, _, cx| app.redo_action(cx));
    app.read_with(&*view, |app, _| {
        assert_eq!(app.session.as_ref().unwrap().annotations().len(), 1);
    });
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn highlight_tool_drags_directly_and_right_menu_recolors_and_deletes(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = open_pure_pdf(cx, &fixture);
    click(view, "pdf-annot-highlight");
    let (start, end) = app.read_with(&*view, |app, _| text_drag_ends(app));
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    view.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    pump_visual_until(view, &app, |app| {
        !app.pdf_annotations_busy()
            && app
                .session
                .as_ref()
                .is_some_and(|session| session.annotations().len() == 1)
    });
    app.read_with(&*view, |app, _| {
        assert!(matches!(
            app.session.as_ref().unwrap().annotations()[0].shape,
            AnnotationShape::Highlight { .. }
        ));
        assert!(!app.paper_box_active());
        assert!(app.current_pdf_text_selection().is_none());
        // 高亮是一次性工具：提交后自动退出，不再粘住下一次文字拖选。
        assert_eq!(app.pdf_annotation_tool(), None);
        assert!(app.status.message.contains("已划高亮"));
    });

    let target = app.read_with(&*view, |app, _| {
        let page = app.pdf_annotations.page_bounds.borrow().unwrap();
        let list = app.page_annotations();
        let note = &list[0];
        let AnnotationShape::Highlight { rects } = &note.shape else {
            unreachable!()
        };
        geometry::screen_rect(page, rects[0]).center()
    });
    view.simulate_mouse_down(target, MouseButton::Right, Modifiers::none());
    view.simulate_mouse_up(target, MouseButton::Right, Modifiers::none());
    view.run_until_parked();
    assert!(app.read_with(&*view, |app, _| app.sidebar_context_menu_open()));
    view.simulate_keystrokes("down");
    view.simulate_keystrokes("enter");
    pump_visual_until(view, &app, |app| {
        !app.pdf_annotations_busy()
            && !app.sidebar_context_menu_open()
            && app.session.as_ref().is_some_and(|session| {
                session
                    .annotations()
                    .first()
                    .is_some_and(|note| note.color == AnnotationColor::Green)
            })
    });
    view.simulate_keystrokes("delete");
    pump_visual_until(view, &app, |app| {
        !app.pdf_annotations_busy()
            && app
                .session
                .as_ref()
                .is_some_and(|session| session.annotations().is_empty())
    });
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn ink_tool_draws_without_box_selection_and_esc_cancels_uncommitted_stroke(
    cx: &mut TestAppContext,
) {
    let fixture = setup_pdf_project(false);
    let (app, view) = open_pure_pdf(cx, &fixture);
    click(view, "pdf-annot-ink");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.pdf_annotation_tool(), Some(AnnotateTool::Ink));
    });
    let page = view.debug_bounds("pdf-page").unwrap();
    let a = page.origin + point(px(60.), px(320.));
    let b = page.origin + point(px(140.), px(320.));
    let c = page.origin + point(px(180.), px(355.));

    view.simulate_mouse_down(a, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(b, Some(MouseButton::Left), Modifiers::none());
    view.simulate_mouse_move(c, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.pdf_annotations.ink.is_some());
        assert!(!app.paper_box_active());
        assert!(app.session.as_ref().unwrap().annotations().is_empty());
    });
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.pdf_annotations.ink.is_none());
        assert_eq!(app.pdf_annotation_tool(), Some(AnnotateTool::Ink));
    });
    view.simulate_mouse_up(c, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.pdf_annotations.ink.is_none());
        assert_eq!(app.pdf_annotation_tool(), Some(AnnotateTool::Ink));
        assert!(app.session.as_ref().unwrap().annotations().is_empty());
    });

    view.simulate_mouse_down(a, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(b, Some(MouseButton::Left), Modifiers::none());
    view.simulate_mouse_up(b, MouseButton::Left, Modifiers::none());
    pump_visual_until(view, &app, |app| {
        !app.pdf_annotations_busy()
            && app
                .session
                .as_ref()
                .is_some_and(|session| session.annotations().len() == 1)
    });
    app.read_with(&*view, |app, _| {
        assert!(matches!(
            app.session.as_ref().unwrap().annotations()[0].shape,
            AnnotationShape::Ink { .. }
        ));
        assert!(!app.paper_box_active());
    });
    click(view, "pdf-annot-ink");
    app.read_with(&*view, |app, _| assert_eq!(app.pdf_annotation_tool(), None));

    let midpoint = point((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
    view.simulate_mouse_down(midpoint, MouseButton::Right, Modifiers::none());
    view.simulate_mouse_up(midpoint, MouseButton::Right, Modifiers::none());
    view.run_until_parked();
    assert!(app.read_with(&*view, |app, _| app.sidebar_context_menu_open()));
    view.simulate_keystrokes("down");
    view.simulate_keystrokes("enter");
    pump_visual_until(view, &app, |app| {
        !app.pdf_annotations_busy()
            && app.session.as_ref().is_some_and(|session| {
                session
                    .annotations()
                    .first()
                    .is_some_and(|note| note.color == AnnotationColor::Blue)
            })
    });
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap();
    });
}
