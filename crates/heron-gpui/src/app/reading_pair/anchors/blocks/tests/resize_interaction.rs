use super::super::code_resize::{code_resize_band, ResizeEdge};
use super::locked::paired;
use super::*;
use heron_app::CodeFrameRange;

const SHARED_CODE: &str = "shared_resize_frame";
const SHARED_LINK_A: &str = "lnk_shared_resize_a";
const SHARED_LINK_B: &str = "lnk_shared_resize_b";

fn shared_records(app: &HeronApp) -> (CodeAnchor, Vec<CodeAnchor>) {
    let file = &app.session.as_ref().unwrap().registry().file;
    let block = file
        .code_blocks
        .iter()
        .find(|block| block.id == SHARED_CODE)
        .expect("shared code block");
    let links = file
        .links
        .iter()
        .filter(|link| link.id == SHARED_LINK_A || link.id == SHARED_LINK_B)
        .map(|link| link.code.clone())
        .collect::<Vec<_>>();
    assert_eq!(links.len(), 2);
    (block.code.clone(), links)
}

fn resize_bar(app: &HeronApp, anchor: &CodeAnchor, edge: ResizeEdge) -> Bounds<Pixels> {
    let (top, bottom) = app.code_frame_resize_edges(anchor);
    let edge_y = if edge.top() {
        top.expect("top resize edge")
    } else {
        bottom.expect("bottom resize edge")
    };
    code_resize_band(
        app.visible_code_bounds(anchor).unwrap(),
        edge_y,
        edge,
        app.editor_scroll.bounds(),
    )
    .unwrap()
    .0
}

fn pointer_for_range(
    app: &HeronApp,
    anchor: &CodeAnchor,
    edge: ResizeEdge,
    bar: Bounds<Pixels>,
    start: u32,
    end: u32,
) -> Point<Pixels> {
    let expected = CodeFrameRange::preserve_columns(anchor, start, end);
    let origin_y = bar.center().y;
    for step in 0..=160 {
        for direction in [1., -1.] {
            let y = origin_y + px(direction * step as f32 * 1.5);
            let position = point(bar.center().x, y);
            if app
                .code_frame_resize_range(anchor, edge.top(), position)
                .as_ref()
                == Some(&expected)
            {
                return position;
            }
        }
    }
    panic!("no pointer position maps to {start}..{end}");
}

fn drag_resize(
    view: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    edge: ResizeEdge,
    start_line: u32,
    end_line: u32,
    cancel: bool,
) {
    let (before_file, revision_before, anchor, start, target) = app.read_with(&*view, |app, _| {
        let (anchor, _) = shared_records(app);
        let bar = resize_bar(app, &anchor, edge);
        let target = pointer_for_range(app, &anchor, edge, bar, start_line, end_line);
        (
            app.session.as_ref().unwrap().registry().file.clone(),
            revision(app),
            anchor,
            bar.center(),
            target,
        )
    });
    assert_ne!((anchor.start, anchor.end), (start_line, end_line));
    view.simulate_mouse_move(start, None, Modifiers::none());
    view.run_until_parked();
    view.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    view.simulate_mouse_move(target, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let blocks = app
            .reading_pair
            .as_ref()
            .unwrap()
            .anchors
            .blocks
            .code_resize();
        let resize = blocks
            .unwrap_or_else(|| panic!("mouse drag enters code resize: {}", app.status.message));
        assert_eq!(
            resize.range,
            CodeFrameRange::preserve_columns(&anchor, start_line, end_line)
        );
        assert!(resize.error.is_none(), "{:?}", resize.error);
        let preview = resize.preview.as_ref().expect("live resize preview");
        assert_eq!(
            (preview.code.start, preview.code.end),
            (start_line, end_line)
        );
        assert_eq!(preview.code_blocks, vec![SHARED_CODE.to_owned()]);
        let mut links = preview.links.clone();
        links.sort();
        assert_eq!(
            links,
            vec![SHARED_LINK_A.to_owned(), SHARED_LINK_B.to_owned()]
        );
        assert_eq!(revision(app), revision_before);
        assert_eq!(app.session.as_ref().unwrap().registry().file, before_file);
    });

    if cancel {
        view.simulate_keystrokes("escape");
        view.run_until_parked();
        view.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            assert!(app
                .reading_pair
                .as_ref()
                .unwrap()
                .anchors
                .blocks
                .code_resize()
                .is_none());
            assert_eq!(revision(app), revision_before);
            assert_eq!(app.session.as_ref().unwrap().registry().file, before_file);
        });
        return;
    }

    view.simulate_mouse_up(target, MouseButton::Left, Modifiers::none());
    wait_saved(view, app);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), revision_before + 1, "{}", app.status.message);
        assert_eq!(app.status.message, "已调整代码框 · 可撤销");
        assert!(app
            .reading_pair
            .as_ref()
            .unwrap()
            .anchors
            .blocks
            .code_resize()
            .is_none());
        let (block, links) = shared_records(app);
        assert_eq!((block.start, block.end), (start_line, end_line));
        for link in links {
            assert_eq!(link, block);
        }
    });
}

#[gpui::test]
fn code_frame_top_and_bottom_mouse_resize_preview_escape_and_shared_commit(
    cx: &mut TestAppContext,
) {
    let fixture = setup_pdf_project(false);
    let source_path = fixture.project.join("src/train.py");
    let source_before = fs::read(&source_path).unwrap();
    let (app, view, _) = paired(cx, &fixture);
    app.update_in(view, |app, _, cx| app.jump_to_source_line(4, cx));
    view.run_until_parked();
    app.update_in(view, |app, _, cx| {
        let anchor = app
            .code_anchor_for_range(TextRange::cursor(Position { line: 3, column: 0 }))
            .unwrap();
        assert_eq!((anchor.start, anchor.end), (4, 4));
        let file_hash = app.editor.as_ref().unwrap().file_hash().to_owned();
        let mut session = app.session.take().unwrap();
        let mut block_edit = session
            .plan_code_block(
                CodeBlock {
                    id: SHARED_CODE.to_owned(),
                    color: 1,
                    code: anchor.clone(),
                },
                &file_hash,
            )
            .unwrap();
        block_edit.verify().unwrap();
        session.commit_block_edit(block_edit).unwrap();

        let second_region_id = "reg_shared_resize_b".to_owned();
        let mut second_region = session
            .registry()
            .file
            .regions
            .iter()
            .find(|region| region.id == "reg_noise")
            .unwrap()
            .clone();
        second_region.id = second_region_id.clone();
        session.upsert_region(second_region).unwrap();

        let base_link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap()
            .clone();
        for (id, region_id) in [
            (SHARED_LINK_A, "reg_noise".to_owned()),
            (SHARED_LINK_B, second_region_id),
        ] {
            let mut link = base_link.clone();
            link.id = id.to_owned();
            link.region_id = Some(region_id);
            link.code = anchor.clone();
            session.upsert_link(link).unwrap();
        }
        session.registry().file.validate().unwrap();
        app.session = Some(session);
        app.select_code_block(Some(SHARED_CODE.to_owned()));
        app.prepare_paper_anchors();
        cx.notify();
    });
    view.run_until_parked();

    drag_resize(view, &app, ResizeEdge::Top, 3, 4, true);
    drag_resize(view, &app, ResizeEdge::Top, 3, 4, false);
    drag_resize(view, &app, ResizeEdge::Bottom, 3, 5, false);
    assert_eq!(fs::read(&source_path).unwrap(), source_before);

    let (file_before_close, revision_before_close) = app.read_with(&*view, |app, _| {
        (
            app.session.as_ref().unwrap().registry().file.clone(),
            revision(app),
        )
    });
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap();
    });
    let (reopened, reopened_view) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    reopened.read_with(reopened_view, |app, _| {
        assert_eq!(revision(app), revision_before_close);
        assert_eq!(
            &app.session.as_ref().unwrap().registry().file,
            &file_before_close
        );
    });
    reopened.update_in(reopened_view, |app, _, _| {
        app.session.take().unwrap().close().unwrap();
    });
}
