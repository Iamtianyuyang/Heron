use super::*;
use heron_domain::links::parse_links;

#[gpui::test]
fn old_presses_expire_across_filter_revision_and_project_changes(cx: &mut TestAppContext) {
    let first = two_papers();
    let second = two_papers();
    let (app, view) = desk(cx, &first);
    let query = "推导第31项";
    open(view, &app, query, 1);
    for change in ["query", "revision", "project"] {
        let point = view
            .debug_bounds("association-lnk_noise_31")
            .unwrap()
            .center();
        view.simulate_mouse_down(point, MouseButton::Left, Modifiers::none());
        let generation = app.update_in(view, |app, window, cx| {
            let generation = app.search_generation;
            match change {
                "query" => {
                    app.set_search_query("推导第65项".into(), cx);
                    app.set_search_query(query.into(), cx);
                }
                "revision" => {
                    let session = app.session.as_mut().unwrap();
                    let mut link = session.registry().file.links[30].clone();
                    assert_eq!(link.id, "lnk_noise_31");
                    link.note.push_str(" 修订");
                    session.upsert_link(link).unwrap();
                    cx.notify();
                }
                "project" => {
                    let previous = app.session.as_ref().unwrap().generation();
                    app.set_search_query("修订".into(), cx);
                    app.load_project(second.project.clone(), cx);
                    assert_ne!(previous, app.session.as_ref().unwrap().generation());
                    assert!(app.open_search(SearchMode::Content));
                    app.set_search_mode(SearchMode::Associations, cx);
                    app.set_search_query(query.into(), cx);
                    app.focus_search(window, cx);
                }
                _ => unreachable!(),
            }
            generation
        });
        pump_visual_until(view, &app, |app| {
            app.search_generation != generation && !app.search_loading
        });
        assert_eq!(
            view.debug_bounds("association-lnk_noise_31")
                .unwrap()
                .center(),
            point
        );
        view.simulate_mouse_up(point, MouseButton::Left, Modifiers::none());
        results(view, &app, 1);
        app.read_with(&*view, |app, _| {
            assert_ne!(app.selected_link.as_deref(), Some("lnk_noise_31"));
            let SearchResult::Association(hit) = &app.search_results[0] else {
                panic!()
            };
            let (link, _) = hit.resolve(app.session.as_ref().unwrap()).unwrap();
            assert_eq!(link.note.contains("修订"), change == "revision");
        });
    }
    click(view, "association-lnk_noise_31");
    app.read_with(&*view, |app, _| {
        check_pair(app, "lnk_noise_31", FIRST, TRAIN, 10)
    });
}

const PDF: &str = "papers/fixture.pdf";

fn paper_with_area() -> Fixture {
    let fixture = setup_pdf_project(true);
    matching_source(&fixture);
    let registry = fixture.project.join(LINKS_PATH);
    let mut file = parse_links(&fs::read_to_string(&registry).unwrap()).unwrap();
    let area = file.regions[0].theory.area.as_mut().unwrap();
    area.page = 2;
    area.digest = heron_store::sha256_hex(&fs::read(fixture.project.join(PDF)).unwrap());
    file.links[0].note = "跨页推导".into();
    fs::write(registry, links_yaml(&file).unwrap()).unwrap();
    fixture
}

#[gpui::test]
fn verified_pdf_choice_overrides_saved_page_and_locates_both_ends(cx: &mut TestAppContext) {
    let fixture = paper_with_area();
    let (app, view) = desk(cx, &fixture);
    app.update_in(view, |app, _, cx| app.open_document(PDF, cx));
    pump_visual_until(view, &app, |app| {
        app.document.as_ref().is_some_and(|doc| doc.pdf.is_some())
    });
    app.update_in(view, |app, _, cx| assert!(app.go_to_pdf_page(3, cx)));
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    app.update_in(view, |app, _, cx| app.open_document(FIRST, cx));
    open(view, &app, "跨页推导", 1);
    view.simulate_keystrokes("enter");
    pump_visual_until(view, &app, |app| page_loaded(app, 1));
    app.read_with(&*view, |app, _| {
        check_pair(app, "lnk_noise", PDF, TRAIN, 10);
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        assert_eq!(pdf.highlights.len(), 1);
    });
}

#[gpui::test]
fn stale_pdf_digest_cannot_fall_back_to_an_unverified_highlight(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(true);
    let (app, view) = desk(cx, &fixture);
    app.update_in(view, |app, _, cx| app.select_region("reg_noise", cx));
    open(view, &app, "fixture.pdf", 1);
    view.simulate_keystrokes("enter");
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    app.read_with(&*view, |app, _| {
        assert!(app.reading_pair.is_none());
        assert!(app.selected_link.is_none());
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        assert!(pdf.highlights.is_empty());
    });
}

#[gpui::test]
fn a_late_pdf_cannot_take_over_a_new_search(cx: &mut TestAppContext) {
    let fixture = paper_with_area();
    let (app, view) = desk(cx, &fixture);
    open(view, &app, "跨页推导", 1);
    app.update_in(view, |app, window, cx| {
        app.activate_search_selected(Some(window), cx);
        assert!(app.desk.associations.pending.is_some());
        assert!(app.open_search(SearchMode::Content));
        app.focus_search(window, cx);
    });
    pump_visual_until(view, &app, |app| {
        app.document.as_ref().is_some_and(|doc| doc.pdf.is_some())
    });
    app.read_with(&*view, |app, _| {
        assert!(app.reading_pair.is_none());
        assert!(app.search_open);
        assert_eq!(app.search_mode, SearchMode::Content);
        assert!(app.desk.associations.pending.is_none());
    });
}
