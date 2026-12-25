use super::*;
use heron_domain::links::{CodeAnchor, LinksFile, Region};
use route::Route;

mod actions;
mod selection;
mod view;

pub(super) use selection::Cache;

#[cfg(test)]
mod tests {
    mod commands;
    mod motion;

    use super::actions::Action;
    use super::*;
    use crate::app::reading_pair::{drag_box, page_loaded};
    use crate::app::tests::{
        click, legacy_contract_file, pump_visual_until, setup_pdf_project, setup_project,
    };
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};
    use heron_domain::{links::LINKS_PATH, links_yaml};

    fn show(view: &mut VisualTestContext, app: &Entity<HeronApp>) {
        view.run_until_parked();
        if view.debug_bounds("desk-pair-inspector").is_none() {
            app.update_in(view, |app, window, cx| {
                app.toggle_pair_inspector(window, cx)
            });
            view.run_until_parked();
        }
        let panel = view.debug_bounds("desk-pair-inspector").unwrap();
        assert_eq!(panel.size.width, px(288.));
    }

    fn connect(view: &mut VisualTestContext, app: &Entity<HeronApp>) {
        view.simulate_resize(size(px(1920.), px(1080.)));
        app.update_in(view, |app, _, cx| {
            app.open_document("papers/fixture.pdf", cx)
        });
        pump_visual_until(view, app, |app| page_loaded(app, 0));
        click(view, "desk-edit-source");
        drag_box(view);
        click(view, "desk-connect");
        pump_visual_until(view, app, |app| {
            !app.paper_box_active() && matches!(app.inspector_route(), Some(Route::Located { .. }))
        });
        show(view, app);
        pump_visual_until(view, app, |app| page_loaded(app, 0) && !app.pdf_render_busy);
    }

    #[gpui::test]
    fn selected_links_beyond_the_old_limit_keep_their_own_notes(cx: &mut TestAppContext) {
        let fixture = setup_project();
        let mut file = legacy_contract_file();
        for number in 2..=65 {
            let mut paper = file.regions[0].clone();
            paper.id = format!("reg_noise_{number:02}");
            paper.label = format!("推导第 {number} 项 · {}", "中文原文".repeat(12));
            let mut edge = file.links[0].clone();
            edge.id = format!("lnk_noise_{number:02}");
            edge.region_id = Some(paper.id.clone());
            edge.note = format!("第 {number} 项 · {}", "对照推导".repeat(64));
            file.regions.push(paper);
            file.links.push(edge);
        }
        file.sort();
        assert_eq!(file.links[30].id, "lnk_noise_31");
        assert_eq!(file.links[64].id, "lnk_noise_65");
        std::fs::write(fixture.project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
        let (app, view) =
            cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
        view.simulate_resize(size(px(1920.), px(1080.)));
        app.update_in(view, |app, _, cx| {
            app.open_document("theory/ddpm.md", cx);
            assert!(app.load_paired_source("src/train.py", None, cx));
        });
        show(view, &app);
        app.read_with(&*view, |app, _| {
            assert!(app.inspector_visible_keys(0..0).is_empty());
            let visible = app.inspector_visible_keys(30..45);
            assert_eq!(visible.len(), 8);
            assert_eq!(visible[0], ElementId::from("lnk_noise_31"));
            assert_eq!(visible[7], ElementId::from("lnk_noise_38"));
            assert_eq!(
                app.inspector_visible_keys(64..65),
                [ElementId::from("lnk_noise_65")]
            );
        });
        let mut previous = None;
        for (number, selector) in [
            (31, "pair-inspector-link-lnk_noise_31"),
            (65, "pair-inspector-link-lnk_noise_65"),
            (31, "pair-inspector-link-lnk_noise_31"),
        ] {
            let id = format!("lnk_noise_{number}");
            app.update_in(view, |app, _, cx| {
                let cache = &app.reading_pair.as_ref().unwrap().navigator.inspector;
                cache
                    .scroll
                    .scroll_to_item_strict(number - 1, gpui::ScrollStrategy::Center);
                cx.notify();
            });
            view.run_until_parked();
            click(view, selector);
            previous = Some(app.update_in(view, |app, window, cx| {
                if let Some(old) = &previous {
                    assert!(!app.inspector_event_current(old));
                    let other = if number == 31 { 65 } else { 31 };
                    app.choose_inspector_link(old, other - 1, &format!("lnk_noise_{other}"), cx);
                    app.run_inspector_action(old, Action::Note, window, cx);
                }
                let details = app.inspector_details().unwrap();
                assert_eq!(details.id, id);
                assert_eq!(details.note, file.links[number - 1].note);
                assert_eq!(details.count, 1);
                assert!(!app.editing_paper_note());
                app.inspector_event().unwrap()
            }));
            let panel = view.debug_bounds("desk-pair-inspector").unwrap();
            let note = view.debug_bounds("pair-inspector-note").unwrap();
            assert!(panel.left() <= note.left() && note.right() <= panel.right());
        }
        let before_press = previous.unwrap();
        let next = view
            .debug_bounds("pair-inspector-link-lnk_noise_32")
            .unwrap()
            .center();
        view.simulate_mouse_down(next, MouseButton::Left, Modifiers::none());
        app.update_in(view, |app, _, cx| {
            app.select_link("lnk_noise_30", cx);
            cx.notify();
        });
        view.run_until_parked();
        view.simulate_mouse_up(next, MouseButton::Left, Modifiers::none());
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            assert_eq!(app.inspector_details().unwrap().id, "lnk_noise_30");
            assert!(!app.inspector_event_current(&before_press));
        });
        click(view, "pair-inspector-link-lnk_noise_31");
        let before_filter = app.read_with(&*view, |app, _| app.inspector_event().unwrap());
        click(view, "pair-inspector-filter");
        click(view, "pair-inspector-filter");
        let before_switch = app.update_in(view, |app, _, cx| {
            assert!(!app.inspector_event_current(&before_filter));
            app.choose_inspector_link(&before_filter, 64, "lnk_noise_65", cx);
            assert_eq!(app.inspector_details().unwrap().id, "lnk_noise_31");
            let current = app.inspector_event().unwrap();
            app.editor_marked_range = Some(0..1);
            app.choose_inspector_link(&current, 64, "lnk_noise_65", cx);
            assert_eq!(app.inspector_details().unwrap().id, "lnk_noise_31");
            app.editor_marked_range = None;
            app.open_document("src/train.py", cx);
            assert!(app.reading_pair.is_none());
            app.open_document("theory/ddpm.md", cx);
            assert!(app.load_paired_source("src/train.py", None, cx));
            current
        });
        show(view, &app);
        app.update_in(view, |app, _, cx| {
            let selection = app.selected_link.clone();
            assert!(!app.inspector_event_current(&before_switch));
            app.choose_inspector_link(&before_switch, 64, "lnk_noise_65", cx);
            assert_eq!(app.selected_link, selection);
        });
    }

    #[gpui::test]
    fn same_path_dirty_editor_keeps_selection_and_history(cx: &mut TestAppContext) {
        let fixture = setup_pdf_project(false);
        let path = fixture.project.join("src/train.py");
        let original = std::fs::read(&path).unwrap();
        let (app, view) =
            cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
        connect(view, &app);
        click(view, "pair-inspector-source");
        let before = app.read_with(&*view, |app, _| app.inspector_event().unwrap());
        view.simulate_input("# 中文草稿 ");
        view.simulate_keystrokes("shift-left shift-left");
        view.run_until_parked();
        let text = app.update_in(view, |app, window, cx| {
            let editor = app.editor.as_ref().unwrap();
            let text = editor.text();
            let selection = editor.selection();
            assert!(text.contains("中文草稿"));
            assert!(app.open_tree_source("src/%74rain.py", window, cx));
            let dirty = app.inspector_event().unwrap();
            for event in [&before, &dirty] {
                for action in [
                    Action::Source,
                    Action::Replace,
                    Action::Disconnect,
                    Action::Note,
                ] {
                    app.run_inspector_action(event, action, window, cx);
                    if action.is_command() {
                        app.run_toolbar_action(event, action, window, cx);
                    }
                }
            }
            assert_eq!(app.editor.as_ref().unwrap().text(), text);
            assert_eq!(app.editor.as_ref().unwrap().selection(), selection);
            assert!(!app.has_parked_source_draft("src/train.py"));
            assert!(!app.canvas.active && !app.editing_paper_note() && !app.paper_box_active());
            text
        });
        view.simulate_keystrokes("ctrl-z");
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            assert_ne!(app.editor.as_ref().unwrap().text(), text)
        });
        assert_eq!(std::fs::read(path).unwrap(), original);
    }

    #[gpui::test]
    fn retry_is_bound_to_the_failed_highlight_and_respects_composition(cx: &mut TestAppContext) {
        let fixture = setup_pdf_project(false);
        let (app, view) =
            cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
        connect(view, &app);
        app.update_in(view, |app, window, cx| {
            let pdf = app.document.as_mut().unwrap().pdf.as_mut().unwrap();
            pdf.highlight_error = Some("选区读取失败".into());
            let event = app.inspector_event().unwrap();
            let request = app.pdf_highlight_request;
            let selection = app.editor.as_ref().unwrap().selection();
            app.editor_marked_range = Some(0..1);
            app.run_inspector_action(&event, Action::Retry, window, cx);
            assert_eq!(app.pdf_highlight_request, request);
            assert_eq!(app.editor_marked_range, Some(0..1));
            app.editor_marked_range = None;
            app.run_inspector_action(&event, Action::Retry, window, cx);
            let retried = app.pdf_highlight_request;
            assert_ne!(retried, request);
            assert!(app.inspector_failure().is_none());
            app.run_inspector_action(&event, Action::Retry, window, cx);
            assert_eq!(app.pdf_highlight_request, retried);
            assert_eq!(app.editor.as_ref().unwrap().selection(), selection);
        });
    }

    #[gpui::test]
    fn old_buttons_cannot_edit_a_new_selection_or_a_new_revision(cx: &mut TestAppContext) {
        let fixture = setup_pdf_project(false);
        let (app, view) =
            cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
        connect(view, &app);
        let id = app.update_in(view, |app, window, cx| {
            let old = app.inspector_event().unwrap();
            let id = app.selected_link.clone().unwrap();
            let region = app.selected_region.clone().unwrap();
            app.select_region(&region, cx);
            app.run_inspector_action(&old, Action::Note, window, cx);
            assert!(app.selected_link.is_none() && !app.editing_paper_note());
            app.select_link(&id, cx);
            cx.notify();
            id
        });
        view.run_until_parked();
        let before = app.read_with(&*view, |app, _| app.inspector_event().unwrap());
        let revision = app.read_with(&*view, |app, _| {
            app.session.as_ref().unwrap().state().registry_revision
        });
        click(view, "pair-inspector-edit");
        assert!(view.debug_bounds("desk-note-editor").is_some());
        view.simulate_input("复核此处");
        click(view, "desk-note-save");
        app.update_in(view, |app, window, cx| {
            assert_eq!(app.selected_link.as_ref(), Some(&id));
            assert_ne!(
                app.session.as_ref().unwrap().state().registry_revision,
                revision
            );
            for action in [Action::Note, Action::Replace, Action::Disconnect] {
                app.run_inspector_action(&before, action, window, cx);
            }
            assert!(app.inspector_details().unwrap().note.contains("复核此处"));
            assert!(!app.editing_paper_note() && !app.paper_box_active() && !app.canvas.active);
        });
        click(view, "pair-inspector-replace");
        app.read_with(&*view, |app, _| assert!(!app.paper_box_active()));
        click(view, "pair-inspector-disconnect");
        assert!(view.debug_bounds("desk-wire-transfer").is_some());
        click(view, "desk-wire-cancel");
        app.read_with(&*view, |app, _| {
            let details = app.inspector_details().unwrap();
            assert_eq!(details.id, id);
            assert!(details.note.contains("复核此处"));
        });
    }
}
