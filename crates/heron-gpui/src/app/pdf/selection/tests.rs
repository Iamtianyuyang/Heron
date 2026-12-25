use super::*;
use crate::app::reading_pair::{drag_box, page_loaded};
use crate::app::tests::{click, pump_visual_until, setup_pdf_project, Fixture};
use gpui::{ClipboardItem, Modifiers, TestAppContext, VisualTestContext};

const TITLE: &str = "FlashAttention: Fast and Memory-Efficient Exact Attention\nwith IO-Awareness";

/// 无模式：选字只由 Alt 拖动进入，键位与 S1 动词清单一致。
fn alt() -> Modifiers {
    Modifiers {
        alt: true,
        ..Modifiers::none()
    }
}

fn open<'a>(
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
    pump_visual_until(view, &app, ready);
    (app, view)
}

fn ready(app: &HeronApp) -> bool {
    page_loaded(app, 0) && matches!(app.pdf_text.layer, Layer::Ready(_))
}

fn select_title(view: &mut VisualTestContext, app: &Entity<HeronApp>, reverse: bool) {
    let page = view.debug_bounds("pdf-page").unwrap();
    let (mut start, mut end) = app.read_with(&*view, |app, _| {
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        let text = pdf.texts.get(&0).unwrap();
        assert_eq!(app.pdf_text.bounds.get(), Some(page));
        let mut glyphs = text.runs().iter().filter(|run| !run.text.trim().is_empty());
        let first = glyphs.next().unwrap();
        let mut count = first.text.len();
        let length = TITLE.split_whitespace().map(str::len).sum::<usize>();
        let last = glyphs
            .find(|run| {
                count += run.text.trim().len();
                count >= length
            })
            .unwrap();
        let center = |rect: NormalizedRect| {
            page.origin
                + point(
                    page.size.width * (rect.x + rect.width * 0.5),
                    page.size.height * (rect.y + rect.height * 0.5),
                )
        };
        (center(first.rect), center(last.rect))
    });
    if reverse {
        std::mem::swap(&mut start, &mut end);
    }
    view.simulate_mouse_down(start, MouseButton::Left, alt());
    view.simulate_mouse_move(end, MouseButton::Left, alt());
    view.simulate_mouse_up(end, MouseButton::Left, alt());
    app.update_in(view, |app, window, _| {
        assert!(app.pdf_text.focus.is_focused(window));
        assert!(app.active_input_target(window).is_none());
        let (_, selected) = app.pdf_text.selected.as_ref().unwrap();
        assert_eq!(
            selected.text, TITLE,
            "diag sel=[{}] start={start:?} end={end:?}",
            selected.text
        );
        assert!(selected.rects.len() >= 2);
        assert!(
            !app.paper_box_active(),
            "Alt 拖动选字不能顺手开一个框：{}",
            app.status.message
        );
    });
}

#[gpui::test]
fn pdf_text_alt_drag_copies_both_directions_and_clears_on_page_change(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = open(cx, &fixture);
    // 顶栏不再有模式按钮：三个 id 都不该存在。
    let top_bar = view.debug_bounds("desk-top-bar").unwrap();
    for id in ["pdf-mode-box", "pdf-mode-wire"] {
        if let Some(b) = view.debug_bounds(id) {
            assert!(!top_bar.contains(&b.center()), "{id} 仍在顶栏里: {b:?}");
        }
    }
    assert!(view.debug_bounds("pdf-mode-box").is_none());
    assert!(view.debug_bounds("pdf-mode-wire").is_none());
    assert!(view.debug_bounds("desk-mode-segment").is_none());
    select_title(view, &app, false);
    view.simulate_keystrokes("ctrl-c");
    assert_eq!(view.read_from_clipboard().unwrap().text().unwrap(), TITLE);
    click(view, "pdf-zoom-in");
    app.update_in(view, |app, _, cx| {
        assert_eq!(app.pdf_text.selected.as_ref().unwrap().1.text, TITLE);
        app.scroll_pdf_pages(42., cx);
    });
    view.run_until_parked();
    select_title(view, &app, true);
    view.simulate_keystrokes("escape");
    view.write_to_clipboard(ClipboardItem::new_string("untouched".into()));
    view.simulate_keystrokes("ctrl-c");
    assert_eq!(
        view.read_from_clipboard().unwrap().text().unwrap(),
        "untouched"
    );
    select_title(view, &app, false);
    click(view, "pdf-next");
    pump_visual_until(view, &app, |app| page_loaded(app, 1));
    app.update_in(view, |app, window, _| {
        assert!(app.pdf_text.selected.is_none());
        assert!(!app.pdf_text.focus.is_focused(window));
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 1);
    });
}

#[gpui::test]
fn alt_drag_keeps_boxes_and_respects_editor_copy(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = open(cx, &fixture);
    click(view, "desk-edit-source");
    drag_box(view);
    // 先把框关联保存：Alt 拖动只应选字，既不新建也不动已有的框。
    click(view, "desk-connect");
    pump_visual_until(view, &app, |app| {
        !app.paper_box_active() && app.page_links().next().is_some()
    });
    let saved_rev = app.read_with(&*view, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });
    select_title(view, &app, true);
    view.simulate_keystrokes("ctrl-c");
    assert_eq!(view.read_from_clipboard().unwrap().text().unwrap(), TITLE);
    app.update_in(view, |app, window, cx| {
        app.jump_to_source_line(10, cx);
        app.focus_source(window, cx);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            saved_rev
        );
    });
    view.simulate_keystrokes("shift-end ctrl-c");
    assert_eq!(
        view.read_from_clipboard().unwrap().text().unwrap(),
        "    return model(x, t)"
    );
    select_title(view, &app, false);
    view.simulate_keystrokes("escape");
    app.update_in(view, |app, window, _| {
        assert!(!app.pdf_text.focus.is_focused(window));
        assert!(app.pdf_text.selected.is_none());
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            saved_rev
        );
    });
    // 窄窗口顶栏：模式分段消失后，翻页控件仍在顶栏里。
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    let bar = view.debug_bounds("desk-top-bar").unwrap();
    let next = view.debug_bounds("pdf-next").unwrap();
    assert!(next.is_contained_within(&bar));
    assert!(view.debug_bounds("desk-paper-tools").is_none());
}

#[gpui::test]
fn text_selection_keeps_saved_frames_and_wires_visible_and_copyable(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = open(cx, &fixture);
    click(view, "desk-edit-source");
    drag_box(view);
    click(view, "desk-connect");
    pump_visual_until(view, &app, |app| {
        !app.paper_box_active() && app.page_links().next().is_some()
    });
    let (region, link, rev) = app.read_with(&*view, |app, _| {
        let (_, link, _) = app.page_links().next().unwrap();
        (
            link.region_id.clone().unwrap(),
            link.id.clone(),
            app.session.as_ref().unwrap().state().registry_revision,
        )
    });
    select_title(view, &app, false);
    view.simulate_keystrokes("ctrl-c");
    assert_eq!(view.read_from_clipboard().unwrap().text().unwrap(), TITLE);
    app.update_in(view, |app, _, cx| {
        assert!(app.render_pair_wires(cx).is_some());
        assert!(app.page_links().any(|(_, current, _)| current.id == link));
        assert!(app.page_frames().any(|(_, id, _)| id == region.as_str()));
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, rev);
    });
}

#[gpui::test]
fn pdf_text_deferred_drag_and_document_replacement(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let (app, view) = open(cx, &fixture);
    let layer = app.update_in(view, |app, _, _| {
        let reader = &mut app.pdf_text;
        reader.layer = Layer::Empty;
        assert!(reader.show_hint());
        assert_eq!(reader.hint(), "本页没有可选文字");
        reader.layer = Layer::Waiting;
        reader.loading = true;
        app.document.as_ref().unwrap().pdf.as_ref().unwrap().texts[&0].clone()
    });
    let page = view.debug_bounds("pdf-page").unwrap();
    let center = |index: usize| {
        let rect = layer.runs()[index].rect;
        page.origin
            + point(
                page.size.width * (rect.x + rect.width * 0.5),
                page.size.height * (rect.y + rect.height * 0.5),
            )
    };
    view.simulate_mouse_down(center(0), MouseButton::Left, alt());
    view.simulate_mouse_up(center(4), MouseButton::Left, alt());
    app.update_in(view, |app, _, cx| {
        let reader = &mut app.pdf_text;
        assert!(reader.drag.as_ref().unwrap().released);
        reader.layer = Layer::Ready(layer);
        reader.loading = false;
        assert!(reader.update_drag());
        assert_eq!(reader.selected.as_ref().unwrap().1.text, "Flash");
        app.open_document("theory/ddpm.md", cx);
    });
    view.run_until_parked();
    app.update_in(view, |app, window, _| {
        assert!(app.pdf_text.target.is_none() && app.pdf_text.selected.is_none());
        assert!(!app.pdf_text.focus.is_focused(window));
    });
}
