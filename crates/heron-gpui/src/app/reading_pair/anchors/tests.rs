use std::fs;

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use heron_domain::{
    links::{LinksFile, LINKS_PATH},
    links_yaml,
};

use super::*;
use crate::app::tests::{click, pump_visual_until, setup_pdf_project};

mod navigation;
mod pending;

pub(in crate::app) fn drag_box(cx: &mut VisualTestContext) {
    let page = cx.debug_bounds("pdf-page").unwrap();
    let image_height = page.size.width * (792. / 612.);
    assert!(
        (page.size.height - image_height).abs() <= px(1.),
        "unexpected PDF letterbox: {page:?}, expected height {image_height:?}"
    );
    let start = point(
        page.left() + page.size.width * 0.55,
        page.top() + image_height * 0.24,
    );
    let end = point(
        page.left() + page.size.width * 0.35,
        page.top() + image_height * 0.19,
    );
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("desk-connect").is_some());
}

pub(in crate::app) fn page_loaded(app: &HeronApp, page: usize) -> bool {
    app.document
        .as_ref()
        .and_then(|document| document.pdf.as_ref())
        .is_some_and(|pdf| pdf.current_page == page && pdf.pages.contains_key(&page))
}

fn check_source_context(app: &HeronApp, code: &CodeAnchor) {
    let viewport = app.editor_scroll.bounds();
    let source = app
        .visible_code_bounds(code)
        .expect("visible associated code");
    let margin = viewport.size.height * 0.2;
    assert!(
        source.top() >= viewport.top() + margin && source.bottom() <= viewport.bottom() - margin,
        "insufficient reading context around {source:?}, viewport {viewport:?}"
    );
}

#[gpui::test]
fn connects_real_pdf_and_source_then_reopens_from_sqlite(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let source = project.join("code/mha.py");
    let paper = project.join("papers/fixture.pdf");
    let yaml = project.join(LINKS_PATH);
    fs::write(&yaml, links_yaml(&LinksFile::default()).unwrap()).unwrap();
    fs::create_dir(project.join("code")).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/flash-attention/code/flash_attn/modules/mha.py"),
        &source,
    )
    .unwrap();
    let source_before = fs::read(&source).unwrap();
    let digest = heron_store::sha256_hex(&fs::read(&paper).unwrap());
    let snapshot = fs::read(&yaml).unwrap();
    let (app, view) = cx.add_window_view(move |_, cx| {
        let mut app = HeronApp::new(None, data, cx);
        app.initial_document = Some("papers/fixture.pdf".to_string());
        app.load_project(project, cx);
        app
    });
    view.simulate_resize(size(px(1440.), px(900.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    for _ in 0..3 {
        click(view, "pdf-next");
    }
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    drag_box(view);
    view.simulate_keystrokes("escape");
    view.run_until_parked();
    assert!(view.debug_bounds("desk-connect").is_none());
    app.update_in(view, |app, _, cx| {
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .regions
            .is_empty());
        app.jump_to_source_line(276, cx);
    });
    view.run_until_parked();
    drag_box(view);
    click(view, "desk-connect");
    let stored = app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(file.links.len(), 1, "{}", app.status.message);
        let link = &file.links[0];
        assert_eq!(link.code.start, 276);
        assert!(link.code.snippet.contains("torch.softmax"));
        let (area, _, _) = app.page_links().next().unwrap();
        assert_eq!(area.digest, digest);
        assert_eq!(area.page, 4);
        assert!(area.left.abs_diff(350_000) <= 1 && area.right.abs_diff(550_000) <= 1);
        assert!(area.top.abs_diff(190_000) <= 500 && area.bottom.abs_diff(240_000) <= 500);
        check_source_context(app, &link.code);
        link.clone()
    });
    click(view, "btn-undo");
    app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert!(file.links.is_empty() && file.regions.is_empty());
        assert!(app.page_links().next().is_none());
    });
    click(view, "btn-redo");
    for (width, height) in [(960., 640.), (1440., 900.)] {
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        let page = view.debug_bounds("pdf-page").unwrap();
        let softmax = point(
            page.left() + page.size.width * (298. / 612.),
            page.top() + page.size.width * (172. / 612.),
        );
        app.read_with(&*view, |app, _| {
            let target = app
                .visible_code_bounds(&stored.code)
                .expect("visible source");
            let line = stored.code.start as usize - 1;
            let first = app.editor_wrap.row_for(Position { line, column: 0 });
            let after = app.editor_wrap.row_for(Position {
                line: line + 1,
                column: 0,
            });
            assert_eq!(
                target.size.height,
                px((after - first) as f32 * EDITOR_LINE_HEIGHT)
            );
            let layout = app
                .reading_pair
                .as_ref()
                .unwrap()
                .anchors
                .layout
                .get()
                .unwrap();
            assert!(layout
                .area(app.page_links().next().unwrap().0)
                .contains(&softmax));
            check_source_context(app, &stored.code);
            assert!((target.center().y - softmax.y).abs() <= px(EDITOR_LINE_HEIGHT));
        });
    }
    app.update_in(view, |app, _, cx| {
        app.editor_scroll.set_offset(point(px(0.), px(-420.)));
        cx.notify();
    });
    view.run_until_parked();
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert!(app.visible_code_bounds(&stored.code).is_none());
        assert_eq!(app.editor_cursor_position().unwrap().line, 275);
    });
    app.update_in(view, |app, _, cx| {
        assert_eq!(app.page_links().next().unwrap().1, &stored);
        app.jump_to_source_line(1, cx);
    });
    view.run_until_parked();
    let center = app.read_with(&*view, |app, _| {
        assert!(app.visible_code_bounds(&stored.code).is_none());
        let layout = app
            .reading_pair
            .as_ref()
            .unwrap()
            .anchors
            .layout
            .get()
            .unwrap();
        layout.area(app.page_links().next().unwrap().0).center()
    });
    view.simulate_click(center, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| check_source_context(app, &stored.code));
    let manual = app.update_in(view, |app, _, cx| {
        let offset = app.editor_scroll.offset() + point(px(0.), px(EDITOR_LINE_HEIGHT * 3.));
        app.editor_scroll.set_offset(offset);
        cx.notify();
        offset
    });
    view.run_until_parked();
    view.simulate_resize(size(px(960.), px(720.)));
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_scroll.offset(), manual);
        assert!(app.visible_code_bounds(&stored.code).is_some());
    });
    click(view, "pdf-prev");
    click(view, "pdf-prev");
    pump_visual_until(view, &app, |app| page_loaded(app, 1));
    app.update_in(view, |app, _, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 275);
        app.session.take().unwrap().close().unwrap();
    });
    let (app, view) = cx.add_window_view(move |_, cx| {
        HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx)
    });
    view.simulate_resize(size(px(960.), px(640.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 1));
    app.read_with(&*view, |app, _| {
        assert!(app.page_links().next().is_none());
        assert_eq!(app.reading_pair.as_ref().unwrap().path, "code/mha.py");
        check_source_context(app, &stored.code);
    });
    view.simulate_resize(size(px(1920.), px(1080.)));
    view.run_until_parked();
    let returns: Vec<_> = ["desk-route-return", "desk-revisit"]
        .into_iter()
        .filter(|id| view.debug_bounds(id).is_some())
        .collect();
    assert_eq!(returns.len(), 1, "exactly one return to the linked page");
    click(view, returns[0]);
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    app.read_with(&*view, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, "code/mha.py");
        let (area, link, _) = app.page_links().next().unwrap();
        assert_eq!(link, &stored);
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        let paper = anchors.layout.get().unwrap().area(area).center();
        let source = app.visible_code_bounds(&stored.code).unwrap().center();
        assert!((paper.y - source.y).abs() <= px(EDITOR_LINE_HEIGHT));
        check_source_context(app, &stored.code);
    });
    let manual = app.update_in(view, |app, _, cx| {
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        let layout = anchors.layout.take().unwrap();
        app.request_source_alignment();
        assert!(app.align_source_after_layout(app.editor_cursor_position().unwrap(), true));
        let offset = app.editor_scroll.offset() + point(px(0.), px(EDITOR_LINE_HEIGHT));
        app.editor_scroll.set_offset(offset);
        anchors.layout.set(Some(layout));
        cx.notify();
        offset
    });
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_scroll.offset(), manual);
    });
    assert_eq!(fs::read(source).unwrap(), source_before);
    assert_eq!(heron_store::sha256_hex(&fs::read(paper).unwrap()), digest);
    assert_eq!(fs::read(yaml).unwrap(), snapshot);
}

#[gpui::test]
fn rejects_dirty_anchor_without_dropping_box_or_source(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(960.), px(640.)));
    app.update_in(view, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx)
    });
    pump_visual_until(view, &app, |app| {
        page_loaded(app, 0)
            && app
                .document
                .as_ref()
                .unwrap()
                .pdf
                .as_ref()
                .is_some_and(|pdf| !pdf.highlights.is_empty())
    });
    click(view, "desk-edit-source");
    assert!(view.debug_bounds("pdf-highlight-0").is_some());
    view.simulate_input("# draft");
    drag_box(view);
    click(view, "desk-connect");
    assert!(view.debug_bounds("desk-cancel").is_some());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 1);
        assert!(app.editor.as_ref().unwrap().text().contains("# draft"));
        assert!(app.status.message.contains("保存源码"));
    });
    click(view, "pdf-next");
    assert!(view.debug_bounds("desk-connect").is_some());
    app.read_with(&*view, |app, _| {
        assert!(page_loaded(app, 0));
        assert!(app.status.message.contains("Esc"));
    });
    click(view, "desk-cancel");
    click(view, "pdf-next");
    pump_visual_until(view, &app, |app| page_loaded(app, 1));
    app.read_with(&*view, |app, _| {
        assert!(app.editor.as_ref().unwrap().text().contains("# draft"));
    });
    assert!(view.debug_bounds("desk-connect").is_none());
}
