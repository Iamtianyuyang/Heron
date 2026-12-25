use super::super::density::Stroke;
use super::*;
use crate::app::tests::Fixture;
use heron_store::MarginPosition;

const PAPER: &str = "papers/fixture.pdf";
const SOURCE: &str = "src/train.py";
const STEP: &str = "    i_0 = tf.constant(self.num_timesteps - 1, dtype=tf.int32)";
const SUMMARY: &str = "逆扩散采样";
const NOTE: &str = "从最后一个时间步开始";

mod excerpt;

fn click_inspector(view: &mut VisualTestContext, selector: &'static str) {
    if view.debug_bounds("desk-pair-inspector").is_none() {
        click(view, "desk-toggle-inspector");
    }
    click(view, selector);
}

fn ddpm_pair(cx: &mut TestAppContext) -> (Fixture, String, u64) {
    let fixture = setup_pdf_project(false);
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let source = (1..=260)
        .map(|line| match line {
            193 | 217 => "    \"\"\"\n".to_owned(),
            194 | 218 => format!("{STEP}\n"),
            195 | 219 => "    assert isinstance(shape, (tuple, list))\n".to_owned(),
            _ => format!("# step {line}\n"),
        })
        .collect::<String>();
    fs::write(project.join(SOURCE), &source).unwrap();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, _, cx| app.open_document(PAPER, cx));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "desk-edit-source");
    app.update_in(view, |app, _, cx| {
        app.go_to_pdf_page(3, cx);
        app.jump_to_source_line(194, cx);
    });
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    drag_box(view);
    click(view, "desk-connect");
    wait_saved(view, &app);
    click_inspector(view, "pair-inspector-edit");
    view.simulate_input(NOTE);
    click(view, "desk-note-save");
    let saved = app.update_in(view, |app, _, _| {
        let (_, link, _) = app.page_links().next().unwrap();
        assert_eq!(link.code.start, 194);
        assert_eq!(link.code.snippet, STEP);
        assert_eq!(link.note, NOTE);
        let note_key = format!("pdf-link-note:{}", link.id);
        let region = link.region_id.clone().unwrap();
        let session = app.session.as_mut().unwrap();
        let mut record = session
            .registry()
            .file
            .regions
            .iter()
            .find(|item| item.id == region)
            .unwrap()
            .clone();
        record.summary = SUMMARY.into();
        session.upsert_region(record).unwrap();
        session
            .upsert_margin_position(MarginPosition {
                document_path: PAPER.into(),
                note_key,
                page: 4,
                x: 20_000,
                y: 20_000,
                width: 450_000,
                height: None,
                inline: true,
                updated_at: 0,
            })
            .unwrap();
        let saved = revision(app);
        app.session.take().unwrap().close().unwrap();
        saved
    });
    (fixture, source, saved)
}

fn open_paper<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    page: usize,
) -> (Entity<HeronApp>, &'a mut VisualTestContext) {
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |app| page_loaded(app, page));
    (app, view)
}

fn reopen<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    page: usize,
) -> (Entity<HeronApp>, &'a mut VisualTestContext) {
    let (app, view) = open_paper(cx, fixture, page);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, SOURCE)
    });
    (app, view)
}

fn reopen_changed_source<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<HeronApp>, &'a mut VisualTestContext) {
    let (app, view) = open_paper(cx, fixture, 3);
    app.read_with(&*view, |app, _| {
        assert!(app.reading_pair.is_none());
        assert!(app.selected_link.is_some());
    });
    assert!(view.debug_bounds("editor-scroll").is_none());
    click(view, "desk-edit-source");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.reading_pair.as_ref().unwrap().path, SOURCE)
    });
    (app, view)
}

fn check_pair(view: &mut VisualTestContext, app: &Entity<HeronApp>, saved: u64, verified: bool) {
    let id = app.read_with(&*view, |app, _| {
        let (_, link, _) = app.page_links().next().unwrap();
        let (region, _) = app.paper_summaries().next().unwrap();
        assert_eq!(app.selected_link.as_ref(), Some(&link.id));
        assert_eq!(app.selected_region.as_ref(), Some(&region.id));
        assert_eq!(link.region_id.as_ref(), Some(&region.id));
        assert_eq!(link.note, NOTE);
        assert_eq!(region.summary, SUMMARY);
        assert_eq!(link.code.start, 194);
        assert_eq!(link.code.snippet, STEP);
        assert_eq!(revision(app), saved);
        assert!(app.visible_code_bounds(&link.code).is_some());
        link.id.clone()
    });
    assert_eq!(view.debug_bounds("desk-route-review").is_some(), !verified);
    assert_eq!(view.debug_bounds("desk-route-lines").is_some(), verified);
    let heading = if verified { "L194" } else { "待核对" };
    let label = Box::leak(format!("paper-note-heading-{id}-{heading}").into_boxed_str());
    assert!(
        view.debug_bounds(label).is_some(),
        "expected {heading} on note {id}"
    );
    let entity = app.clone();
    let space = size(
        gpui::AvailableSpace::Definite(px(1920.)),
        gpui::AvailableSpace::Definite(px(1080.)),
    );
    view.draw(at(0., 0.), space, |_, _| {
        gpui::canvas(
            move |_, window, cx| {
                let app = entity.read(cx);
                let layout = app
                    .reading_pair
                    .as_ref()
                    .unwrap()
                    .anchors
                    .layout
                    .get()
                    .unwrap();
                let mut badges = parameters::Badges::new(app, layout);
                let overlay = Overlay::layout(app, layout, &mut badges, window).unwrap();
                assert_eq!(overlay.wires.len(), usize::from(verified));
                if verified {
                    assert_eq!(overlay.wires[0].id, id);
                    assert_ne!(overlay.wires[0].stroke, Stroke::Omitted);
                }
            },
            |_, _, _, _| {},
        )
    });
    view.run_until_parked();
}

fn click_box(view: &mut VisualTestContext, app: &Entity<HeronApp>, expected_line: usize) {
    app.update_in(view, |app, _, cx| app.jump_to_source_line(197, cx));
    view.run_until_parked();
    let center = app.read_with(&*view, |app, _| paper_frame(app).center());
    view.simulate_click(center, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.editor_cursor_position().unwrap().line + 1,
            expected_line
        );
    });
}

#[gpui::test]
fn ordinary_reopen_and_click_never_guess_between_repeated_ddpm_steps(cx: &mut TestAppContext) {
    let (fixture, source, saved) = ddpm_pair(cx);
    let path = fixture.project.join(SOURCE);
    fs::write(&path, format!("# inserted\n{source}")).unwrap();
    let (app, view) = reopen_changed_source(cx, &fixture);
    app.read_with(&*view, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.selection().start.line, 0);
        assert_eq!(editor.line_text(194).as_deref(), Some(STEP));
        assert_eq!(editor.line_text(218).as_deref(), Some(STEP));
    });
    click_box(view, &app, 197);
    check_pair(view, &app, saved, false);
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap()
    });
    fs::write(&path, source).unwrap();
    let (app, view) = reopen_changed_source(cx, &fixture);
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 193)
    });
    click_box(view, &app, 194);
    check_pair(view, &app, saved, true);
    click(view, "pdf-prev");
    pump_visual_until(view, &app, |app| page_loaded(app, 2));
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap()
    });
    let (app, view) = reopen(cx, &fixture, 2);
    assert!(view.debug_bounds("desk-route-return").is_some());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 193)
    });
    click(view, "desk-route-return");
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    check_pair(view, &app, saved, true);
}

#[gpui::test]
fn changed_ddpm_step_never_follows_the_other_unchanged_occurrence(cx: &mut TestAppContext) {
    let (fixture, source, saved) = ddpm_pair(cx);
    let changed = source.replacen("timesteps - 1", "timesteps - 2", 1);
    fs::write(fixture.project.join(SOURCE), changed).unwrap();
    let (app, view) = reopen_changed_source(cx, &fixture);
    app.read_with(&*view, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert!(editor.line_text(193).unwrap().contains("timesteps - 2"));
        assert_eq!(editor.line_text(217).as_deref(), Some(STEP));
        assert_eq!(editor.selection().start.line, 0);
    });
    click_box(view, &app, 197);
    check_pair(view, &app, saved, false);
    click(view, "desk-return");
    click(view, "desk-edit-source");
    assert!(view.debug_bounds("desk-route-review").is_some());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 0);
        assert_eq!(revision(app), saved);
    });
}

#[gpui::test]
fn ordinary_draft_line_edits_and_undo_refresh_the_same_margin_card(cx: &mut TestAppContext) {
    let (fixture, source, saved) = ddpm_pair(cx);
    let (app, view) = reopen(cx, &fixture, 3);
    for key in ["enter", "backspace"] {
        app.update_in(view, |app, window, cx| {
            app.jump_to_source_line(193, cx);
            window.focus(&app.editor_focus, cx);
        });
        view.simulate_keystrokes(key);
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            assert!(app.editor.as_ref().unwrap().dirty())
        });
        click_box(view, &app, 197);
        check_pair(view, &app, saved, false);
        app.update_in(view, |app, window, cx| window.focus(&app.editor_focus, cx));
        view.simulate_keystrokes("ctrl-z");
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            assert!(!app.editor.as_ref().unwrap().dirty());
            assert_eq!(app.editor.as_ref().unwrap().text(), source);
        });
        click_box(view, &app, 194);
        check_pair(view, &app, saved, true);
    }
    assert_eq!(
        fs::read_to_string(fixture.project.join(SOURCE)).unwrap(),
        source
    );
}
