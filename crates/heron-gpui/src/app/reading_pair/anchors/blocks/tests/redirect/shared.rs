use super::*;

fn paper_count(app: &HeronApp, link: &Link) -> usize {
    let blocks = &app.reading_pair.as_ref().unwrap().anchors.blocks;
    blocks.shared_count(link.region_id.as_deref().unwrap(), true)
}

#[gpui::test]
fn shared_paper_keeps_the_noted_wire_selectable_but_not_rewirable(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let source = (1..=260)
        .map(|line| format!("step_{line} = {line}\n"))
        .collect::<String>();
    fs::write(fixture.project.join("src/train.py"), source).unwrap();
    let (app, view, _) = paired(cx, &fixture);
    app.update_in(view, |app, _, cx| app.jump_to_source_line(218, cx));
    view.run_until_parked();
    if view.debug_bounds("desk-pair-inspector").is_none() {
        click(view, "desk-toggle-inspector");
    }
    view.run_until_parked();
    let origin = view.debug_bounds("pdf-page").unwrap().origin;
    for (line, start, end) in [
        (194, at(120., 115.), at(390., 290.)),
        // Redirect remains available on the two outer wires. A contained
        // child would have a numbered marker and no curve to drag.
        (199, at(150., 328.), at(330., 388.)),
    ] {
        app.update_in(view, |app, _, cx| app.jump_to_source_line(line, cx));
        view.run_until_parked();
        let modifiers = if line == 194 {
            Modifiers::none()
        } else {
            Modifiers {
                shift: true,
                ..Modifiers::none()
            }
        };
        view.simulate_mouse_down(origin + start, MouseButton::Left, modifiers);
        view.simulate_mouse_move(origin + end, Some(MouseButton::Left), modifiers);
        view.simulate_mouse_up(origin + end, MouseButton::Left, modifiers);
        view.run_until_parked();
        click(view, "desk-connect");
        wait_saved(view, &app);
        if line == 194 {
            click_inspector(view, "pair-inspector-edit");
            view.simulate_input("保留在 L194");
            click(view, "desk-note-save");
        }
    }
    let (noted, moved, before, initial) = app.read_with(&*view, |app, _| {
        let link = |line: u32| {
            app.page_links()
                .find(|(_, link, _)| link.code.start == line)
                .unwrap()
                .1
                .clone()
        };
        let noted = link(194);
        let moved = link(199);
        assert_eq!(noted.note, "保留在 L194");
        assert_ne!(noted.region_id, moved.region_id);
        assert_eq!(paper_count(app, &noted), 0);
        let file = &app.session.as_ref().unwrap().registry().file;
        assert!(file.regions.iter().any(|region| {
            Some(&region.id) == moved.region_id.as_ref() && region.parent_id.is_none()
        }));
        (noted, moved, revision(app), file.clone())
    });
    let parent = origin + at(185., 160.);
    preview(view, &app, &moved.id, parent, "松开改接论文端");
    release(view, &app, parent);
    let (hit, shared) = app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before + 1, "{}", app.status.message);
        assert_eq!(app.selected_link.as_ref(), Some(&moved.id));
        assert_eq!(app.selected_region, noted.region_id);
        assert_eq!(app.page_frames().count(), 2);
        assert_eq!(app.page_links().count(), 2);
        assert_eq!(paper_count(app, &noted), 2);
        assert_eq!(paper_count(app, &moved), 0);
        assert!(app
            .page_links()
            .all(|(_, link, _)| link.region_id == noted.region_id));
        let file = &app.session.as_ref().unwrap().registry().file;
        assert!(file.links.contains(&noted));
        (curve(app, &noted.id), file.clone())
    });
    view.simulate_click(hit, Modifiers::none());
    view.run_until_parked();
    let editable_hit = app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_link.as_ref(), Some(&noted.id));
        assert!(app.located_wire(&noted.id));
        assert!(app.status.tone == Tone::Warn);
        curve(app, &moved.id)
    });
    view.simulate_click(editable_hit, Modifiers::none());
    view.run_until_parked();
    let protected_hit = app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_link.as_ref(), Some(&moved.id));
        assert!(app.located_wire(&moved.id));
        curve(app, &noted.id)
    });
    view.simulate_mouse_down(protected_hit, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.selected_link.as_ref(), Some(&noted.id));
        assert!(app.located_wire(&noted.id));
        assert!(app.status.tone == Tone::Warn);
        assert!(app.wire_drag().is_none());
    });
    let child = view.debug_bounds("pdf-page").unwrap().origin + at(225., 350.);
    view.simulate_mouse_move(child, Some(MouseButton::Left), Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| assert!(app.wire_drag().is_none()));
    release(view, &app, child);
    app.read_with(&*view, |app, _| {
        assert_eq!(revision(app), before + 1);
        assert_eq!(app.selected_link.as_ref(), Some(&noted.id));
        assert_eq!(app.session.as_ref().unwrap().registry().file, shared);
    });
    for (action, delta, region, count, expected) in [
        ("btn-undo", 2, &moved.region_id, 0, &initial),
        ("btn-redo", 3, &noted.region_id, 2, &shared),
    ] {
        click(view, action);
        app.read_with(&*view, |app, _| {
            assert_eq!(revision(app), before + delta);
            assert_eq!(app.selected_link.as_ref(), Some(&moved.id));
            assert_eq!(&app.selected_region, region);
            assert_eq!(paper_count(app, &noted), count);
            assert_eq!(&app.session.as_ref().unwrap().registry().file, expected);
        });
    }
    app.update_in(view, |app, window, cx| {
        let prior_page_hit = curve(app, &noted.id);
        assert!(app.go_to_pdf_page(1, cx));
        app.start_redirect(&noted.id, prior_page_hit, window, cx);
        assert_eq!(app.selected_link.as_ref(), Some(&moved.id));
        let document = app.document.as_ref().unwrap();
        assert_eq!(document.pdf.as_ref().unwrap().current_page, 1);
        assert!(app.wire_drag().is_none());
        assert_eq!(revision(app), before + 3);
    });
}
