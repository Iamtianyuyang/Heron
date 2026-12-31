use super::*;
use crate::app::reading_pair::anchors::tests::{drag_box, page_loaded};
use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
use gpui::{Modifiers, TestAppContext};

mod first_frame;
mod grip;
mod writer;

fn open_link_note(view: &mut gpui::VisualTestContext) {
    if view.debug_bounds("pair-inspector-edit").is_some() {
        click(view, "pair-inspector-edit");
    } else {
        click(view, "desk-note-edit");
    }
}

fn disconnect_link(view: &mut gpui::VisualTestContext) {
    if view.debug_bounds("pair-inspector-disconnect").is_some() {
        click(view, "pair-inspector-disconnect");
    } else {
        click(view, "desk-disconnect");
    }
}

#[test]
fn margin_drag_clamps_and_preserves_page_coordinates() {
    let mut drag = Drag::new(
        "lnk_a",
        false,
        4,
        point(0.02, 0.01),
        point(px(100.), px(120.)),
    );
    drag.update(
        point(px(500.), px(250.)),
        Bounds::new(point(px(0.), px(0.)), size(px(500.), px(650.))),
    );
    let saved = drag.position("papers/article.pdf");
    assert_eq!(saved.note_key, "pdf-link-note:lnk_a");
    assert_eq!(saved.page, 4);
    assert_eq!(saved.x + saved.width, 1_000_000);
    assert_eq!(saved.y, 210_000);
    assert!(saved.inline);
}

#[gpui::test]
fn narrow_margin_shows_the_complete_note_before_editing(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1150.), px(696.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    click(view, "desk-connect");
    click(view, "desk-note-edit");
    let note = "第一行对照调用\n第二行检查参数\n第三行保留原文";
    view.simulate_input(note);
    click(view, "desk-note-save");
    let id = app.read_with(&*view, |app, _| {
        let layout = app.margin_layout().unwrap();
        assert_eq!(&*layout.cards[0].note, note);
        assert!(layout.cards[0].height >= layout.cards[0].line * 3.);
        layout.cards[0].id.clone()
    });
    let card = Box::leak(format!("paper-note-{id}").into_boxed_str());
    click(view, card);
    app.read_with(&*view, |app, _| {
        let edit = app.canvas.note_edit.as_ref().unwrap();
        assert_eq!(edit.text, note);
        assert_eq!(edit.original, note);
    });
}

#[gpui::test]
fn zoomed_margin_fits_without_rewriting_or_losing_an_offscreen_release(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    click(view, "desk-connect");
    open_link_note(view);
    view.simulate_input("对照第 10 行的调用");
    click(view, "desk-note-save");
    let id = app.read_with(&*view, |app, _| app.selected_link.clone().unwrap());
    let card: &'static str = Box::leak(format!("paper-note-{id}").into_boxed_str());
    let original = view.debug_bounds(card).unwrap();
    let sheet = view.debug_bounds("pdf-page").unwrap();
    let row = (original.top() - sheet.top()) / sheet.size.height;
    click(view, "pdf-zoom-in");
    app.update_in(view, |app, _, cx| {
        let scroll = app.paired_pdf_scroll().unwrap();
        scroll.set_offset(point(-scroll.max_offset().x, px(0.)));
        cx.notify();
    });
    view.run_until_parked();
    let viewport = view.debug_bounds("pdf-scroll").unwrap();
    let zoomed = view.debug_bounds("pdf-page").unwrap();
    let fitted = view.debug_bounds(card).unwrap();
    assert!((row - (fitted.top() - zoomed.top()) / zoomed.size.height).abs() < 0.002);
    assert!(fitted.size.height >= original.size.height);
    assert!(fitted.left() >= viewport.left() && fitted.right() <= viewport.right());
    assert!(fitted.size.width < zoomed.size.width * layout::WIDTH);
    click(view, "pdf-zoom-reset");
    assert_eq!(view.debug_bounds(card), Some(original));
    for _ in 0..10 {
        click(view, "pdf-zoom-in");
    }
    app.update_in(view, |app, _, cx| {
        app.paired_pdf_scroll()
            .unwrap()
            .set_offset(point(px(0.), px(0.)));
        cx.notify();
    });
    view.run_until_parked();
    let start = view.debug_bounds(card).unwrap().center();
    let outside = point(viewport.right() + px(610.), start.y);
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    view.simulate_mouse_move(outside, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    assert!(app.read_with(&*view, |app, _| app.paper_gesture_active()));
    assert!(view.debug_bounds(card).is_none());
    view.simulate_keystrokes("escape");
    view.simulate_mouse_up(outside, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(!app.paper_gesture_active());
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 3);
    });
    click(view, card);
    assert!(app.read_with(&*view, |app, _| app.editing_paper_note()));
    click(view, "desk-note-cancel");
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    view.simulate_mouse_move(outside, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    assert!(view.debug_bounds(card).is_none());
    view.simulate_mouse_up(outside, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(!app.paper_gesture_active());
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 4);
    });
}

#[gpui::test]
fn long_margin_fallback_keeps_both_locations_visible_in_a_narrow_window(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    drag_box(view);
    click(view, "desk-connect");
    open_link_note(view);
    let note = concat!(
        "论文里的噪声项对应这里的采样步骤，系数和输入请对照第十行。",
        "先检查时间步的索引，再对比训练时使用的方差表，确认推理时没有重复乘以缩放系数。",
        "如果最后一步仍然出现偏差，请单独记录随机种子和初始张量，保留末尾的复核编号 DDPM-317。"
    );
    view.simulate_input(note);
    click(view, "desk-note-save");
    let tooltip = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let _observer = view.update(|_, cx| {
        let tooltip = tooltip.clone();
        cx.observe_new::<crate::app::sidebar::NavigationTip>(move |tip, _, _| {
            tooltip.borrow_mut().clone_from(&tip.0);
        })
    });
    for width in [960., 1120., 1280., 1440.] {
        view.simulate_resize(size(px(width), px(640.)));
        view.run_until_parked();
        // Resize requests a new raster. Replace it only after that request finishes.
        pump_visual_until(view, &app, |app| {
            let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
            pdf.rendering.is_none() && pdf.pages.contains_key(&0)
        });
        app.update_in(view, |app, _, cx| {
            let page = image::RgbaImage::from_pixel(100, 130, image::Rgba([0, 0, 0, 255]));
            let pdf = app.document.as_mut().unwrap().pdf.as_mut().unwrap();
            pdf.pages
                .insert(0, Arc::new(RenderImage::new([image::Frame::new(page)])));
            app.reading_pair.as_mut().unwrap().margins = MarginCards::default();
            cx.notify();
        });
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            assert_eq!(app.selected_margin_fallback().as_deref(), Some(note));
        });
        let direct = view
            .debug_bounds("paper-full-note")
            .expect("unplaced note is visible without hovering or clicking");
        assert!(
            direct.size.height > px(0.)
                && direct.bottom() <= view.debug_bounds("pdf-scroll").unwrap().top() + px(1.)
        );
        let page = view.debug_bounds("pdf-page").unwrap();
        assert!(
            (direct.left() - page.left()).abs() <= px(1.),
            "{width}: {direct:?} {page:?}"
        );
        assert!(
            (direct.right() - page.right()).abs() <= px(1.),
            "{width}: {direct:?} {page:?}"
        );
        let bar = crate::app::reading_pair::tests::assert_desk_rows(view);
        let route = view.debug_bounds("desk-route-chip").unwrap();
        let paper = view.debug_bounds("desk-route-paper").unwrap();
        let code = view.debug_bounds("desk-route-code").unwrap();
        let lines = view.debug_bounds("desk-route-lines").unwrap();
        let context = view.debug_bounds("desk-context-tools").unwrap();
        let hint = view.debug_bounds("desk-hint-chip").unwrap();
        let links = view.debug_bounds("desk-associations").unwrap();
        let more = view.debug_bounds("desk-more").unwrap();
        let mut edge = view.debug_bounds("desk-page-tools").unwrap().right();
        for item in [route, context, links, more] {
            assert_eq!(bar.intersect(&item), item, "{width}");
            assert!(
                item.left() >= edge && item.size.width > px(0.),
                "{width}: {item:?}"
            );
            edge = item.right();
        }
        for target in [paper, code] {
            assert_eq!(route.intersect(&target), target);
            assert!(
                target.size.width >= px(52.) && target.size.height > px(0.),
                "{width}: {target:?}"
            );
        }
        assert!(paper.right() <= code.left());
        assert_eq!(code.intersect(&lines), lines);
        assert!(lines.size.width >= px(28.));
        assert_eq!(context.intersect(&hint), hint);
        // 常驻行只给「批注」两个字留空间，悬停要能读到第 90 字之后的编号。
        assert!(
            hint.size.width > px(0.) && hint.size.width <= px(32.) && hint.size.height > px(0.),
            "{width}: {hint:?}"
        );
        tooltip.borrow_mut().clear();
        view.simulate_mouse_move(hint.center(), None, Modifiers::none());
        view.run_until_parked();
        view.executor()
            .advance_clock(std::time::Duration::from_millis(501));
        view.run_until_parked();
        assert_eq!(tooltip.borrow().as_str(), note, "{width}");
        view.simulate_mouse_move(bar.origin, None, Modifiers::none());
        view.run_until_parked();
    }
}

#[gpui::test]
fn dragging_a_margin_note_writes_once_and_survives_reopen(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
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
    open_link_note(view);
    view.simulate_input("对照第 10 行的调用");
    click(view, "desk-note-save");
    let id = app.read_with(&*view, |app, _| app.selected_link.clone().unwrap());
    app.update_in(view, |app, _, _| {
        assert_eq!(app.selected_margin_fallback(), None);
        let full_page = image::RgbaImage::from_pixel(100, 130, image::Rgba([0, 0, 0, 255]));
        let full_page = Arc::new(RenderImage::new([image::Frame::new(full_page)]));
        let pdf = app.document.as_mut().unwrap().pdf.as_mut().unwrap();
        let original = pdf.pages.insert(0, full_page).unwrap();
        app.reading_pair.as_mut().unwrap().margins = MarginCards::default();
        assert_eq!(
            app.selected_margin_fallback().as_deref(),
            Some("对照第 10 行的调用")
        );
        assert!(app.margin_layout().unwrap().cards.is_empty());
        let pdf = app.document.as_mut().unwrap().pdf.as_mut().unwrap();
        pdf.pages.insert(0, original);
        app.reading_pair.as_mut().unwrap().margins = MarginCards::default();
    });
    let card: &'static str = Box::leak(format!("paper-note-{id}").into_boxed_str());
    let initial = view.debug_bounds(card).unwrap();
    let from = initial.center();
    let to = from + point(px(175.), px(32.));
    view.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    view.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    let preview = view.debug_bounds(card).unwrap();
    assert!((preview.center().x - to.x).abs() <= px(1.));
    app.read_with(&*view, |app, _| {
        assert!(!app.paper_box_active());
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 3);
    });
    view.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    let saved = app.read_with(&*view, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, 4);
        assert!(session
            .margin_position("papers/fixture.pdf", &format!("link-note:{id}"))
            .is_none());
        assert!(!app.editing_paper_note());
        session
            .margin_position("papers/fixture.pdf", &position_key(&id))
            .unwrap()
            .clone()
    });
    click(view, "btn-undo");
    assert_eq!(view.debug_bounds(card), Some(initial));
    click(view, "btn-redo");
    assert!((view.debug_bounds(card).unwrap().center().x - to.x).abs() <= px(1.));
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap()
    });
    let (app, view) = cx.add_window_view(move |_, cx| {
        HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx)
    });
    view.simulate_resize(size(px(1280.), px(800.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    let page = view.debug_bounds("pdf-page").unwrap();
    let restored = view.debug_bounds(card).unwrap();
    assert!(
        (restored.left() - page.left() - page.size.width * (saved.x as f32 / layout::SCALE)).abs()
            <= px(1.)
    );
    assert!(
        (restored.top() - page.top() - page.size.height * (saved.y as f32 / layout::SCALE)).abs()
            <= px(1.)
    );
    click(view, card);
    app.read_with(&*view, |app, _| {
        assert!(app.editing_paper_note());
        assert!(!app.paper_box_active());
        assert_eq!(
            app.page_links().next().unwrap().1.note,
            "对照第 10 行的调用"
        );
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 6);
    });
}
