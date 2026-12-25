use super::*;

#[gpui::test]
fn unpaired_inspector_rejects_replaced_line_and_rechecks_before_jump(cx: &mut TestAppContext) {
    let (fixture, source, saved) = ddpm_pair(cx);
    let path = fixture.project.join(SOURCE);
    let shifted = format!("# inserted\n{source}");
    fs::write(&path, &shifted).unwrap();
    let (app, view) = reopen_changed_source(cx, &fixture);
    click(view, "desk-return");
    click(view, "desk-toggle-inspector");
    let (link, region) = app.read_with(&*view, |app, _| {
        assert!(app.reading_pair.is_none());
        let excerpt = app.excerpt.as_ref().unwrap();
        assert!(excerpt.lines.is_empty());
        assert!(excerpt.error.as_ref().unwrap().contains("待核对"));
        assert_eq!(excerpt.path, SOURCE);
        (
            app.selected_link.clone().unwrap(),
            app.selected_region.clone().unwrap(),
        )
    });
    assert!(view.debug_bounds("excerpt-review").is_some());
    assert!(view.debug_bounds("excerpt-lines").is_none());
    click(view, "desk-edit-source");
    assert!(view.debug_bounds("desk-route-review").is_some());
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 0);
    });
    fs::write(&path, format!("\u{feff}{}", source.replace('\n', "\r\n"))).unwrap();
    click(view, "desk-return");
    assert!(view.debug_bounds("excerpt-lines").is_some());
    app.update_in(view, |app, _, cx| {
        let excerpt = app.excerpt.as_ref().unwrap();
        assert_eq!(excerpt.lines, vec![(194, STEP.to_owned())]);
        assert!(excerpt.error.is_none());
        app.select_region(&region, cx);
        assert!(app.selected_link.is_none());
    });
    fs::write(&path, shifted).unwrap();
    click(view, "desk-edit-source");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 0);
        assert_eq!(revision(app), saved);
    });
    click(view, "desk-return");
    assert!(view.debug_bounds("excerpt-review").is_some());
    fs::write(&path, source).unwrap();
    click(view, Box::leak(format!("link-{link}").into_boxed_str()));
    click(view, "desk-edit-source");
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_cursor_position().unwrap().line, 193);
        assert_eq!(revision(app), saved);
    });
}

#[gpui::test]
fn same_area_excerpts_only_trust_their_own_link(cx: &mut TestAppContext) {
    let (fixture, _, _) = ddpm_pair(cx);
    let (app, view) = reopen(cx, &fixture, 3);
    let first = app.update_in(view, |app, _, _| {
        let mut other = app.page_links().next().unwrap().1.clone();
        let first = other.id.clone();
        other.id = "lnk_shifted".into();
        other.code.start = 195;
        other.code.end = 195;
        app.session.as_mut().unwrap().upsert_link(other).unwrap();
        first
    });
    click(view, "desk-return");
    click(view, "desk-toggle-inspector");
    assert!(view.debug_bounds("excerpt-lines").is_some());
    click(view, "link-lnk_shifted");
    app.read_with(&*view, |app, _| {
        let excerpt = app.excerpt.as_ref().unwrap();
        assert!(excerpt.lines.is_empty());
        assert!(excerpt.error.as_ref().unwrap().contains("待核对"));
    });
    click(view, Box::leak(format!("link-{first}").into_boxed_str()));
    app.read_with(&*view, |app, _| {
        assert_eq!(
            app.excerpt.as_ref().unwrap().lines,
            vec![(194, STEP.to_owned())]
        );
    });
}
