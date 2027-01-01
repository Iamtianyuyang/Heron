use super::*;
use layout::RESTORE_WIDTH;

mod app;
mod paint;
mod paired_size;
mod state;

use paired_size::*;

#[cfg(test)]
mod paired_type_tests {
    use super::*;

    #[test]
    fn narrow_reference_keeps_the_default_size() {
        assert_eq!(paired_code_size_for(0., 2000.), tokens::CODE);
        assert_eq!(paired_code_size_for(799.9, 2000.), tokens::CODE);
        assert_eq!(paired_code_size_for(800., 2000.), tokens::CODE);
    }

    #[test]
    fn wide_reference_reaches_and_holds_the_cap() {
        assert_eq!(paired_code_size_for(1100., 5000.), PAIRED_MAX);
        assert_eq!(paired_code_size_for(1600., 5000.), PAIRED_MAX);
        assert_eq!(paired_code_size_for(f32::MAX, f32::MAX), PAIRED_MAX);
    }

    #[test]
    fn ramp_is_monotonic_and_quantized_to_half_points() {
        let mut previous = tokens::CODE;
        let mut width = 0.;
        while width <= 1600. {
            let size = paired_code_size_for(width, 4000.);
            assert!(size >= previous, "{width} regressed");
            assert!(
                (tokens::CODE..=PAIRED_MAX).contains(&size),
                "{size} escaped"
            );
            assert!(
                ((size - tokens::CODE) / PAIRED_STEP % 1.).abs() < f32::EPSILON,
                "{size} is off the half-point ramp"
            );
            previous = size;
            width += 7.;
        }
    }

    #[test]
    fn available_source_width_wins_over_the_reference() {
        assert_eq!(paired_code_size_for(1200., 650.), tokens::CODE);
        assert_eq!(paired_code_size_for(1200., 900.), 13.5);
        assert_eq!(
            paired_code_size_for(1200., 900.),
            paired_code_size_for(900., 2000.)
        );
    }
}

#[cfg(test)]
mod panel_tests {
    use super::*;
    use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
    use gpui::{TestAppContext, VisualTestContext};

    fn divider(view: &mut VisualTestContext) -> Pixels {
        view.run_until_parked();
        view.debug_bounds("desk-split").unwrap().center().x
    }

    #[gpui::test]
    fn panel_toggles_preserve_dirty_selection_and_align_viewports(cx: &mut TestAppContext) {
        let fixture = setup_pdf_project(false);
        let (app, view) =
            cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
        view.simulate_resize(size(px(1920.), px(1080.)));
        app.update_in(view, |app, _, cx| {
            app.open_document("papers/fixture.pdf", cx)
        });
        pump_visual_until(view, &app, |app| page_loaded(app, 0));
        click(view, "desk-edit-source");
        click(view, "desk-toggle-inspector");
        view.simulate_input("draft ");
        view.simulate_keystrokes("shift-left");
        let initial = app.read_with(&*view, |app, _| app.editor.as_ref().unwrap().selection());
        assert_ne!(initial.start, initial.end);
        let layout = app.read_with(&*view, |app, _| {
            app.session.as_ref().unwrap().split_layout()
        });
        assert_eq!(divider(view), px(928.));
        for (toggle, expected, inspector) in [
            ("desk-toggle-inspector", 1072., false),
            ("desk-toggle-sidebar", 960., false),
            ("desk-toggle-inspector", 816., true),
            ("desk-toggle-sidebar", 928., true),
        ] {
            click(view, toggle);
            assert_eq!(divider(view), px(expected));
            let top = view.debug_bounds("desk-top-bar").unwrap().bottom();
            let pdf = view.debug_bounds("pdf-scroll").unwrap();
            let editor = view.debug_bounds("editor-scroll").unwrap();
            assert_eq!(top, px(tokens::TOPBAR_HEIGHT + tokens::BAR));
            assert_eq!(pdf.top(), top);
            assert_eq!(editor.top(), top);
            let gap = view.debug_bounds("desk-pair-gap").unwrap();
            assert_eq!(gap.left(), pdf.right());
            assert_eq!(editor.left(), gap.right() + px(1.));
            let midpoint = gap.left() + gap.size.width * 0.5;
            assert!((divider(view) - midpoint - px(1.)).abs() <= px(1.));
            let panel = view.debug_bounds("desk-pair-inspector");
            assert_eq!(panel.is_some(), inspector);
            if let Some(panel) = panel {
                assert_eq!(panel.left(), editor.right());
                assert_eq!(panel.size.width, px(tokens::INSPECTOR_WIDTH));
            }
            app.update_in(view, |app, window, _| {
                let editor = app.editor.as_ref().unwrap();
                assert_eq!(app.session.as_ref().unwrap().split_layout(), layout);
                assert!(app.editor_focus.is_focused(window));
                assert!(editor.dirty() && editor.text().contains("draft "));
                assert_eq!(editor.selection(), initial);
            });
        }
        app.update_in(view, |app, _, _| app.editor_marked_range = Some(0..1));
        click(view, "desk-associations");
        click(view, "desk-toggle-sidebar");
        assert_eq!(divider(view), px(928.));
        app.update_in(view, |app, window, _| {
            assert_eq!(app.editor_marked_range.take(), Some(0..1));
            assert!(app.editor_focus.is_focused(window));
            assert_eq!(app.editor.as_ref().unwrap().selection(), initial);
        });
        view.simulate_resize(size(px(1366.), px(768.)));
        assert_eq!(divider(view), px(651.));
        assert!(view.debug_bounds("desk-pair-inspector").is_some());
        click(view, "desk-toggle-inspector");
        assert!(view.debug_bounds("desk-pair-inspector").is_none());
        click(view, "desk-toggle-inspector");
        let drawer = view.debug_bounds("desk-pair-inspector").unwrap();
        let under = view.debug_bounds("editor-scroll").unwrap();
        assert!(under.right() <= drawer.left());
        view.simulate_click(drawer.center(), gpui::Modifiers::none());
        view.run_until_parked();
        app.update_in(view, |app, window, _| {
            assert_eq!(app.editor.as_ref().unwrap().selection(), initial);
            let split = &app.reading_pair.as_ref().unwrap().split;
            assert_eq!(split.inspector, Inspector::Drawer);
            assert!(split.inspector_focus.is_focused(window));
        });
        view.simulate_keystrokes("escape");
        assert_eq!(divider(view), px(795.));
        assert!(view.debug_bounds("desk-pair-inspector").is_none());
        app.update_in(view, |app, window, _| {
            assert!(app.editor_focus.is_focused(window));
            assert_eq!(app.editor.as_ref().unwrap().selection(), initial);
        });
        view.simulate_resize(size(px(1920.), px(1080.)));
        assert_eq!(divider(view), px(1072.));
        click(view, "sidebar-width");
        app.update_in(view, |app, window, _| {
            assert!(app.sidebar.handle_focused(window));
        });
        click(view, "desk-toggle-sidebar");
        assert_eq!(divider(view), px(960.));
        assert!(view.debug_bounds("sidebar-width").is_none());
        app.update_in(view, |app, window, _| {
            assert!(!app.sidebar.handle_focused(window));
            assert!(app.editor_focus.is_focused(window));
            let editor = app.editor.as_ref().unwrap();
            assert!(editor.dirty() && editor.text().contains("draft "));
            assert_eq!(editor.selection(), initial);
        });
    }
}
