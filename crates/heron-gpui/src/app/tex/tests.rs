use super::*;
use crate::app::tests::{click, pump_visual_until, setup_pdf_project};
use gpui::TestAppContext;
use std::fs;

#[test]
fn plain_notes_are_not_interpreted_as_tex() {
    let mut note = StickyNote {
        id: "test".into(),
        body: "\\sqrt{a}".into(),
        anchor: StickyAnchor::Paper {
            path: "p.pdf".into(),
            digest: "a".repeat(64),
            page: 1,
            page_count: 2,
            x_ppm: 500000,
            y_ppm: 300000,
        },
    };
    assert!(!is_record(&note));
    note.body = format!("{PREFIX}malformed");
    assert!(!is_record(&note));
    note.body = Record::Formula {
        text: "x".into(),
        mode: Mode::Both,
        targets: vec![],
    }
    .body();
    assert!(is_record(&note));
}

#[gpui::test]
fn insert_and_manuscript_share_code_without_mutating_the_paper(cx: &mut TestAppContext) {
    let f = setup_pdf_project(false);
    let path = f.project.join("papers/fixture.pdf");
    let paper = fs::read(&path).unwrap();
    let (root, data) = (f.project.clone(), f.data.clone());
    let (app, v) = cx.add_window_view(move |_, cx| {
        let mut a = HeronApp::new(None, data, cx);
        a.initial_document = Some("papers/fixture.pdf".into());
        a.load_project(root, cx);
        a
    });
    v.simulate_resize(size(px(1440.), px(900.)));
    pump_visual_until(v, &app, |a| {
        a.document
            .as_ref()
            .and_then(|d| d.pdf.as_ref())
            .is_some_and(|p| p.pages.contains_key(&p.current_page))
    });
    app.update_in(v, |a, w, cx| {
        if a.reading_pair.is_none() {
            a.open_paired_source("src/train.py", Some(2), w, cx);
        }
        let anchor = a.page_anchor(320_000).unwrap();
        a.begin_insert(anchor, None, w, cx);
        a.tex.insert.as_mut().unwrap().field = Field::new("x^2 + y^2".into(), false, w, cx);
        a.tex.pair = Some(Binding::Formula);
        assert!(a.tex_gutter(1, 2, w, cx));
        a.save_insert(cx);
    });
    pump_visual_until(v, &app, |a| !a.tex.saving);
    app.read_with(&*v, |a, _| {
        assert!(a.tex.insert.is_none(), "{}", a.status.message);
        assert!(a.has_inserts());
        let hit = a.records().next().unwrap();
        let Record::Formula { targets, .. } = hit.record else {
            panic!()
        };
        assert_eq!(targets[0].label(), "L2–3");
    });
    app.update_in(v, |a, _, cx| {
        a.undo_action(cx);
        assert!(!a.has_inserts());
        a.redo_action(cx);
        assert!(a.has_inserts());
    });
    click(v, "tex-writing");
    click(v, "tex-save");
    let tex = f.project.join(MANUSCRIPT);
    assert_eq!(fs::read_to_string(&tex).unwrap(), TEMPLATE);
    app.update_in(v, |a, w, cx| {
        let d = a.tex.draft.as_ref().unwrap();
        let offset = d.original.find("Method").unwrap();
        d.field.state.update(cx, |s, cx| {
            s.set_selections(vec![(offset..offset + 6, false)], cx)
        });
        a.bind_passage(cx);
        assert!(a.tex_gutter(3, 4, w, cx));
    });
    pump_visual_until(v, &app, |a| !a.tex.saving);
    click(v, "tex-close");
    app.update_in(v, |a, w, cx| {
        assert!(!a.tex.open);
        assert_eq!(a.records().count(), 2, "{}", a.status.message);
        assert!(a.tex_gutter(4, 4, w, cx));
        assert!(a.tex.open);
        let d = a.tex.draft.as_ref().unwrap();
        assert_eq!(
            &d.original[d.field.state.read(cx).selected_range()],
            "Method"
        );
        a.tex.draft.as_mut().unwrap().field = Field::new("local edit".to_string(), true, w, cx);
        a.close_tex(w, cx);
        assert!(a.guard_tex(cx));
        a.open_tex(MANUSCRIPT.to_string(), w, cx);
        assert_eq!(a.tex.draft.as_ref().unwrap().field.text(cx), "local edit");
        fs::write(&tex, "external change").unwrap();
        a.save_tex(cx);
        assert_eq!(fs::read_to_string(&tex).unwrap(), "external change");
    });
    click(v, "tex-discard");
    click(v, "tex-keep");
    app.read_with(&*v, |a, cx| {
        assert_eq!(a.tex.draft.as_ref().unwrap().field.text(cx), "local edit")
    });
    click(v, "tex-discard");
    click(v, "tex-drop");
    app.update_in(v, |a, _, cx| {
        assert!(a.tex.draft.is_none());
        a.load_project(f.project.clone(), cx);
    });
    app.read_with(&*v, |a, _| assert_eq!(a.records().count(), 2));
    assert_eq!(fs::read(&path).unwrap(), paper);
}
