//! Real-paper regression. Build an isolated sample with scripts/e2e/ddpm-focus.py.
use super::*;
use crate::app::reading_pair::page_loaded;
use crate::app::tests::{canvas_region_point, click, pump_visual_until};
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use std::fs;

const PAPER: &str = "papers/ddpm.pdf";
const SOURCE: &str = "code/diffusion_tf/diffusion_utils.py";

fn link_at(app: &HeronApp, line: u32, child: bool) -> String {
    app.session
        .as_ref()
        .unwrap()
        .registry()
        .file
        .links
        .iter()
        .find(|link| link.code.start == line && app.reading_label(&link.id).is_some() == child)
        .unwrap_or_else(|| panic!("missing child={child} at L{line}"))
        .id
        .clone()
}

fn check_marks(app: &HeronApp, expected: usize) {
    let anchors = &app.reading_pair.as_ref().unwrap().anchors;
    let layout = anchors.layout.get().unwrap();
    let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
    let image = &pdf.pages[&pdf.current_page];
    let mut markers = Vec::new();
    for (_, link, _) in app.page_links() {
        if app.reading_label(&link.id).is_none() {
            continue;
        }
        assert!(
            app.drawn_wire(&link.id).is_empty(),
            "nested wire at L{}",
            link.code.start
        );
        let marker = app
            .drawn_marker(&link.id, true)
            .unwrap_or_else(|| panic!("missing paper marker at L{}", link.code.start));
        assert!(marker.is_contained_within(&layout.visible));
        assert!(layout::blank(image, layout.page, marker));
        assert!(markers.iter().all(|other| !marker.intersects(other)));
        markers.push(marker);
    }
    assert_eq!(markers.len(), expected);
}

fn follow(app: &Entity<HeronApp>, view: &mut VisualTestContext, id: &str, to_code: bool) {
    let badge = app.read_with(&*view, |app, _| app.drawn_marker(id, to_code).unwrap());
    view.simulate_click(badge.center(), Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.selected_link.as_deref(),
            Some(id),
            "{}",
            app.status.message
        );
        let anchors = &app.reading_pair.as_ref().unwrap().anchors;
        assert_eq!(
            anchors
                .cue
                .as_ref()
                .map(|(id, _, direction)| (id.as_str(), *direction)),
            Some((id, to_code))
        );
        assert!(
            app.drawn_marker(id, !to_code).is_some(),
            "destination is visible"
        );
        assert!(app.drawn_wire(id).is_empty());
    });
}

#[gpui::test]
#[ignore = "set HERON_DDPM_FOCUS to a new sample created with scripts/e2e/ddpm-focus.py"]
fn ddpm_numbered_steps_and_outer_wires_survive_real_paper_reflow(cx: &mut TestAppContext) {
    let input = PathBuf::from(std::env::var_os("HERON_DDPM_FOCUS").unwrap());
    let tmp = crate::app::tests::fixtures::tempdir().unwrap();
    let project = tmp.path().join("ddpm");
    let data = tmp.path().join("data");
    for file in ["project.yaml", "theory/links.yaml", PAPER, SOURCE] {
        let dest = project.join(file);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::copy(input.join(file), dest).unwrap();
    }
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |a| {
        page_loaded(a, 1) && a.page_links().count() == 4
    });
    let (x, train, sample) = app.read_with(&*view, |app, _| {
        check_marks(app, 3);
        let formula = link_at(app, 106, false);
        let wire = app.drawn_wire(&formula);
        assert!(wire.len() > 1);
        assert!((wire[0].y - wire.last().unwrap().y).abs() < px(1.));
        // The outer port occupies the gutter on the signature line.
        // The free baseline above x_start identifies the exact argument.
        let id = link_at(app, 106, true);
        let (_, link, _) = app.page_links().find(|(_, link, _)| link.id == id).unwrap();
        let word = app.visible_code_bounds(&link.code).unwrap();
        let marker = app.drawn_marker(&id, false).unwrap();
        assert!(
            (marker.center().x - word.center().x).abs() < px(1.),
            "x_start {word:?}, number {marker:?}"
        );
        assert!(marker.bottom() <= word.top());
        for (i, line) in [106, 114, 115].into_iter().enumerate() {
            let id = link_at(app, line, true);
            assert_eq!(app.parameter_mark(&id).unwrap().number, i + 1);
        }
        (
            link_at(app, 106, true),
            link_at(app, 140, false),
            link_at(app, 190, false),
        )
    });
    follow(&app, view, &x, true);
    follow(&app, view, &x, false);
    let posterior = app.read_with(&*view, |app, _| link_at(app, 125, false));
    let moments = app.read_with(&*view, |app, _| link_at(app, 130, false));
    app.update_in(view, |app, _, cx| {
        app.select_link(&posterior, cx);
        app.focus_pdf_target(&posterior, None, cx);
    });
    pump_visual_until(view, &app, |a| {
        page_loaded(a, 2) && !a.drawn_wire(&posterior).is_empty()
    });
    let same_line = app.read_with(&*view, |app, _| {
        check_marks(app, 5);
        assert!(!app.drawn_wire(&moments).is_empty());
        let mut ids: Vec<_> = app
            .page_links()
            .filter(|(_, link, _)| app.reading_label(&link.id).is_some() && link.code.start == 125)
            .map(|(_, link, _)| link.id.clone())
            .collect();
        ids.sort_by_key(|id| app.reading_label(id).unwrap().number);
        assert_eq!(ids.len(), 2);
        let paper = |index: usize| app.drawn_marker(&ids[index], true).unwrap();
        assert!(paper(0).right() < paper(1).left());
        let code = |index: usize| app.drawn_marker(&ids[index], false).unwrap();
        assert!(!code(0).intersects(&code(1)));
        let adjacent = link_at(app, 114, true);
        assert!(app.drawn_marker(&adjacent, false).is_none());
        ids
    });
    for id in &same_line {
        follow(&app, view, id, true);
        app.read_with(&*view, |app, _| {
            assert_eq!(
                app.editor.as_ref().unwrap().selection(),
                app.parameter_mark(id).unwrap().range
            );
        });
        follow(&app, view, id, false);
    }
    app.update_in(view, |app, _, cx| {
        app.select_link(&moments, cx);
        app.focus_pdf_target(&moments, None, cx);
    });
    for (width, height) in [(960., 640.), (1440., 900.), (1920., 1080.)] {
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            check_marks(app, 5);
            let first = app.drawn_marker(&same_line[0], true).unwrap();
            let second = app.drawn_marker(&same_line[1], true).unwrap();
            assert!(
                first.right() < second.left(),
                "order at {width}: {first:?} vs {second:?}"
            );
            assert_eq!(first.top(), second.top());
            let anchors = &app.reading_pair.as_ref().unwrap().anchors;
            let mut controls = Vec::new();
            app.reserve_frame_controls(anchors.layout.get().unwrap(), &mut controls);
            assert!(
                !anchors.blocks.crosses_wire(controls[0]),
                "wire under grip at {width}"
            );
        });
    }
    app.update_in(view, |app, _, cx| {
        app.select_link(&sample, cx);
        app.focus_pdf_target(&sample, None, cx);
    });
    pump_visual_until(view, &app, |a| {
        page_loaded(a, 3) && !a.drawn_wire(&sample).is_empty()
    });
    let (initial, step, loss) = app.read_with(&*view, |app, _| {
        check_marks(app, 8);
        let a = link_at(app, 140, true);
        let b = link_at(app, 196, true);
        let first = app.reading_label(&a).unwrap();
        let second = app.reading_label(&b).unwrap();
        assert_eq!((first.number, second.number), (1, 1));
        assert_ne!(first.key, second.key);
        assert_ne!(first.tone, second.tone);
        (b, link_at(app, 201, true), link_at(app, 155, true))
    });
    follow(&app, view, &initial, true);
    follow(&app, view, &step, true);
    let original = app.read_with(&*view, |app, _| {
        (
            app.editor.as_ref().unwrap().selection(),
            app.editor_scroll.offset(),
            app.session.as_ref().unwrap().state().registry_revision,
        )
    });
    if view.debug_bounds("btn-sidebar-relations").is_none() {
        click(view, "desk-toggle-sidebar");
    }
    click(view, "btn-sidebar-relations");
    click(view, "btn-canvas-mode");
    click(view, "btn-view-document");
    app.read_with(&*view, |app, _| {
        assert!(page_loaded(app, 3));
        assert_eq!(app.selected_link.as_deref(), Some(step.as_str()));
        assert_eq!(app.reading_pair.as_ref().unwrap().path, SOURCE);
        assert_eq!(app.editor.as_ref().unwrap().selection(), original.0);
        assert_eq!(app.editor_scroll.offset(), original.1);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            original.2
        );
        check_marks(app, 8);
    });
    follow(&app, view, &step, false);
    follow(&app, view, &loss, true);
    follow(&app, view, &loss, false);
    let training_card = app.read_with(&*view, |app, _| {
        app.session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == train)
            .and_then(|link| link.region_id.clone())
            .unwrap()
    });
    click(view, "btn-canvas-mode");
    let card = canvas_region_point(&app, view, &training_card);
    view.simulate_click(card, Modifiers::none());
    view.run_until_parked();
    click(view, "btn-view-document");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_link.as_deref(), Some(train.as_str()));
        assert_eq!(app.editor_cursor_position().unwrap().line, 139);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            original.2
        );
    });
    for (width, height) in [(960., 640.), (1440., 900.), (1920., 1080.), (2560., 1440.)] {
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            check_marks(app, 8);
            assert!(!app.drawn_wire(&train).is_empty());
            if width == 2560. {
                assert!(
                    !app.drawn_wire(&sample).is_empty(),
                    "both outer ranges are on-screen"
                );
            }
        });
    }
}
