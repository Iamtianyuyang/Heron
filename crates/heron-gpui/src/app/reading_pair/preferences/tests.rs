use super::*;
use crate::app::reading_pair::page_loaded;
use crate::app::tests::{pump_visual_until, setup_pdf_project, Fixture};
use gpui::TestAppContext;
use heron_domain::links::{parse_links, LINKS_PATH};
use std::fs;

const FIRST: &str = "papers/fixture.pdf";
const SECOND: &str = "papers/second.pdf";

fn linked_papers() -> Fixture {
    let fixture = setup_pdf_project(true);
    let project = &fixture.project;
    fs::copy(project.join(FIRST), project.join(SECOND)).unwrap();
    let source = project.join("src/train.py");
    let text = fs::read_to_string(&source).unwrap();
    fs::write(source, text.replace("return model(x, t)", "model(x,t)")).unwrap();
    let registry = project.join(LINKS_PATH);
    let mut file = parse_links(&fs::read_to_string(&registry).unwrap()).unwrap();
    let area = file.regions[0].theory.area.as_mut().unwrap();
    area.digest = heron_store::sha256_hex(&fs::read(project.join(FIRST)).unwrap());
    area.page = 2;
    let mut region = file.regions[0].clone();
    region.id = "reg_second".into();
    region.theory.path = SECOND.into();
    region.theory.area.as_mut().unwrap().page = 4;
    let mut link = file.links[0].clone();
    link.id = "lnk_second".into();
    link.region_id = Some(region.id.clone());
    link.theory.path = SECOND.into();
    file.regions.push(region);
    file.links.push(link);
    file.sort();
    fs::write(registry, heron_domain::links_yaml(&file).unwrap()).unwrap();
    fixture
}

fn hold_preference(app: &mut HeronApp) -> PreferenceWrite {
    app.session
        .as_mut()
        .unwrap()
        .request_stroke_mode(StrokeMode::Focus)
        .unwrap()
        .unwrap()
}

#[gpui::test]
fn latest_cross_paper_association_survives_held_preferences_and_restart(cx: &mut TestAppContext) {
    let fixture = linked_papers();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    let (held, previous) = app.update_in(view, |app, _, cx| {
        app.open_document("theory/ddpm.md", cx);
        let previous = app
            .session
            .as_ref()
            .unwrap()
            .reading_state()
            .unwrap()
            .selection;
        (hold_preference(app), previous)
    });
    for (path, link, page) in [(FIRST, "lnk_noise", 1), (SECOND, "lnk_second", 3)] {
        app.update_in(view, |app, _, cx| {
            assert!(app.open_search(SearchMode::Associations));
            app.set_search_query(path.into(), cx);
        });
        pump_visual_until(view, &app, |app| !app.search_loading);
        app.update_in(view, |app, window, cx| {
            assert_eq!(app.search_results.len(), 1);
            app.activate_search_selected(Some(window), cx);
        });
        pump_visual_until(view, &app, |app| {
            page_loaded(app, page) && !app.session.as_ref().unwrap().reading_position_pending()
        });
        app.read_with(&*view, |app, _| {
            assert_eq!(app.document.as_ref().unwrap().path, path);
            assert_eq!(app.selected_link.as_deref(), Some(link));
            assert!(app.reading_write_pending());
            let session = app.session.as_ref().unwrap();
            assert!(session.preferences_pending());
            assert_eq!(session.reading_state().unwrap().selection, previous);
        });
    }
    app.update_in(view, |app, window, cx| {
        assert!(!app.on_window_should_close(window, cx));
        app.dispatch_preference(Ok(Some(held)), cx);
    });
    pump_visual_until(view, &app, |app| {
        !app.reading_write_pending() && !app.session.as_ref().unwrap().preferences_pending()
    });
    app.update_in(view, |app, _, cx| {
        assert!(!app.guard_preference_write(cx));
        let mut session = app.session.take().unwrap();
        let state = session.reading_state().unwrap();
        let selection = state.selection.unwrap();
        assert_eq!(selection.document_path.as_deref(), Some(SECOND));
        assert_eq!(selection.region_id.as_deref(), Some("reg_second"));
        assert_eq!(selection.link_id.as_deref(), Some("lnk_second"));
        for (path, page) in [(FIRST, 2), (SECOND, 4)] {
            assert!(state.positions.iter().any(|position| {
                position.document_path == path && position.pdf_page == Some(page)
            }));
        }
        session.close().unwrap();
    });
    let (reopened, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    pump_visual_until(view, &reopened, |app| page_loaded(app, 3));
    reopened.read_with(&*view, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().path, SECOND);
        assert_eq!(app.selected_region.as_deref(), Some("reg_second"));
        assert_eq!(app.selected_link.as_deref(), Some("lnk_second"));
    });
}

#[gpui::test]
fn preference_completion_waits_for_the_active_position_and_keeps_the_last_selection(
    cx: &mut TestAppContext,
) {
    let fixture = setup_pdf_project(false);
    let other = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    app.update_in(view, |app, _, cx| {
        app.open_document("src/train.py", cx);
        let previous = app.pending_reading_selection.clone();
        let held = hold_preference(app);
        app.select_link("lnk_noise", cx);
        assert!(app.reading_write_pending());
        app.go_to_document_line(3, cx);
        app.select_region("reg_noise", cx);
        app.select_link("lnk_noise", cx);
        let session = app.session.as_mut().unwrap();
        let generation = session.generation();
        let completed = session.finish_preferences(held.run());
        assert!(matches!(completed, Ok(None)));
        app.dispatch_preference(completed, cx);
        let session = app.session.as_ref().unwrap();
        assert!(session.reading_position_pending());
        assert_eq!(session.reading_state().unwrap().selection, previous);
        app.load_project(other.project.clone(), cx);
        assert_eq!(app.session.as_ref().unwrap().generation(), generation);
    });
    pump_visual_until(view, &app, |app| !app.reading_write_pending());
    app.update_in(view, |app, _, cx| {
        let session = app.session.as_ref().unwrap();
        let generation = session.generation();
        let saved = session.reading_state().unwrap().selection.unwrap();
        assert_eq!(saved.link_id.as_deref(), Some("lnk_noise"));
        app.load_project(other.project.clone(), cx);
        let next = app.session.as_ref().unwrap();
        assert_ne!(next.generation(), generation);
        assert!(next.reading_state().unwrap().selection.is_none());
    });
}

#[gpui::test]
fn rejected_preference_drain_releases_the_selection_and_preserves_the_error(
    cx: &mut TestAppContext,
) {
    let fixture = setup_pdf_project(false);
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    let held = app.update_in(view, |app, _, cx| {
        app.open_document("src/train.py", cx);
        let held = hold_preference(app);
        app.go_to_document_line(3, cx);
        assert!(app.session.as_ref().unwrap().reading_position_pending());
        app.select_link("lnk_noise", cx);
        held
    });
    pump_visual_until(view, &app, |app| {
        !app.session.as_ref().unwrap().reading_position_pending()
    });
    app.update_in(view, |app, _, cx| {
        assert!(app.reading_write_pending());
        let session = app.session.as_mut().unwrap();
        assert!(session.finish_preferences(held.run()).unwrap().is_none());
        let rejected = session.request_sidebar_layout(heron_app::SidebarLayout {
            width: Some(1),
            ..Default::default()
        });
        assert!(rejected.is_err());
        app.dispatch_preference(rejected, cx);
        assert!(app.reading_write_pending());
        assert!(app.guard_preference_write(cx));
        assert!(app.status.message.contains("阅读显示设置未保存"));
    });
    pump_visual_until(view, &app, |app| !app.reading_write_pending());
    app.update_in(view, |app, _, cx| {
        assert!(!app.guard_preference_write(cx));
        assert!(app.status.tone == Tone::Error);
        assert!(app.status.message.contains("阅读显示设置未保存"));
        let state = app.session.as_ref().unwrap().reading_state().unwrap();
        assert_eq!(
            state.selection.unwrap().link_id.as_deref(),
            Some("lnk_noise")
        );
        assert!(state
            .positions
            .iter()
            .any(|position| { position.document_path == "src/train.py" && position.line == 3 }));
    });
}
