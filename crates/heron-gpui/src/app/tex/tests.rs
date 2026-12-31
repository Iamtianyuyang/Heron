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
    });
    v.run_until_parked();
    let source = r"\[x^2 + y^2\]";
    for ch in source.chars() {
        v.simulate_input(&ch.to_string());
        if ch == '[' {
            v.run_until_parked();
            assert!(v.debug_bounds("tex-math-issue").is_some());
        }
    }
    v.run_until_parked();
    assert!(v.debug_bounds("tex-math-issue").is_none());
    app.update_in(v, |a, w, cx| {
        assert_eq!(a.tex.insert.as_ref().unwrap().field.text(cx), source);
        a.tex.pair = Some(Binding::Formula);
        assert!(a.tex_gutter(1, 2, w, cx));
        a.save_insert(cx);
    });
    pump_visual_until(v, &app, |a| !a.tex.saving);
    app.read_with(&*v, |a, _| {
        assert!(a.tex.insert.is_none(), "{}", a.status.message);
        assert!(a.has_inserts());
        let hit = a.records().next().unwrap();
        let Record::Formula { targets, text, .. } = hit.record else {
            panic!()
        };
        assert_eq!(text, source);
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

#[gpui::test]
fn three_columns_resize_and_preserve_reading_layout(cx: &mut TestAppContext) {
    let f = setup_pdf_project(false);
    let (app, v) = cx.add_window_view(move |_, cx| {
        let mut a = HeronApp::new(None, f.data, cx);
        a.initial_document = Some("papers/fixture.pdf".into());
        a.load_project(f.project, cx);
        a
    });
    v.simulate_resize(size(px(1600.), px(960.)));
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
    });
    v.run_until_parked();
    let old = v.debug_bounds("desk-split").unwrap();
    click(v, "tex-writing");
    let field = app.read_with(&*v, |a, _| {
        a.tex.draft.as_ref().unwrap().field.state.clone()
    });
    click(v, "tex-three");
    v.run_until_parked();
    let source = v.debug_bounds("tex-source-pane").unwrap();
    let pdf = v.debug_bounds("tex-pdf-pane").unwrap();
    assert!(source.right() <= pdf.left() + px(1.) && source.top() == pdf.top());
    for id in ["tex-divider", "tex-code-divider"] {
        let origin = v.debug_bounds(id).unwrap().center();
        let target = origin + point(px(42.), px(0.));
        v.simulate_mouse_down(origin, MouseButton::Left, gpui::Modifiers::none());
        v.simulate_mouse_move(target, MouseButton::Left, gpui::Modifiers::none());
        v.simulate_mouse_up(target, MouseButton::Left, gpui::Modifiers::none());
        v.run_until_parked();
        assert!(
            (v.debug_bounds(id).unwrap().center().x - target.x).abs() < px(2.),
            "{id}"
        );
    }
    let resized = v.debug_bounds("tex-source-pane").unwrap();
    v.simulate_resize(size(px(960.), px(640.)));
    v.run_until_parked();
    assert!(v.debug_bounds("tex-divider").is_none());
    let stacked = v.debug_bounds("tex-source-pane").unwrap();
    let below = v.debug_bounds("tex-pdf-pane").unwrap();
    assert!(stacked.bottom() <= below.top() + px(1.));
    assert!(v.debug_bounds("editor-scroll").is_some());
    v.simulate_resize(size(px(897.), px(680.)));
    v.run_until_parked();
    assert!(v.debug_bounds("tex-divider").is_none());
    v.simulate_resize(size(px(1600.), px(960.)));
    v.run_until_parked();
    assert_eq!(v.debug_bounds("tex-source-pane").unwrap(), resized);
    click(v, "tex-stack");
    assert!(v.debug_bounds("tex-divider").is_none());
    click(v, "tex-three");
    assert_eq!(v.debug_bounds("tex-source-pane").unwrap(), resized);
    app.read_with(&*v, |a, _| {
        assert_eq!(a.tex.draft.as_ref().unwrap().field.state, field)
    });
    click(v, "tex-close");
    v.run_until_parked();
    assert_eq!(v.debug_bounds("desk-split").unwrap(), old);
}

#[gpui::test]
fn oversized_atoms_fit_without_changing_the_insert(cx: &mut TestAppContext) {
    let f = setup_pdf_project(false);
    let (app, v) = cx.add_window_view(move |_, cx| {
        let mut a = HeronApp::new(None, f.data, cx);
        a.initial_document = Some("papers/fixture.pdf".into());
        a.load_project(f.project, cx);
        a
    });
    v.simulate_resize(size(px(960.), px(640.)));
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
        a.begin_insert(a.page_anchor(230_000).unwrap(), None, w, cx);
    });
    for formula in [
        format!(r"\frac{{{}z}}{{b}}", "a+b+".repeat(32)),
        format!(r"\sqrt{{{}z}}", "a+b+".repeat(32)),
        format!(
            r"\begin{{aligned}}x&={}z\\y&=\begin{{cases}}a&b\\c&d\end{{cases}}\end{{aligned}}",
            "a_i+".repeat(30)
        ),
        format!(
            r"\begin{{bmatrix}}{}x\\{}y\end{{bmatrix}}",
            "12345678&".repeat(14),
            "12345678&".repeat(14)
        ),
    ] {
        app.update_in(v, |a, w, cx| {
            a.tex.insert.as_mut().unwrap().field = Field::new(formula.clone(), false, w, cx);
            cx.notify();
        });
        v.run_until_parked();
        assert!(v.debug_bounds("tex-scale-").is_some(), "{formula}");
        let viewport = v.debug_bounds("tex-math-viewport").unwrap();
        let atom = v.debug_bounds("tex-wide-atom").unwrap();
        assert!(
            atom.left() >= viewport.left() - px(1.) && atom.right() <= viewport.right() + px(1.),
            "{atom:?} outside {viewport:?}"
        );
        click(v, "tex-scale-");
        let original = v.debug_bounds("tex-wide-atom").unwrap();
        assert!(
            original.size.width > viewport.size.width
                && original.left() >= viewport.left() - px(1.)
        );
        click(v, "tex-math-next-");
        app.read_with(&*v, |a, cx| {
            assert!(a.tex.actual_size[""].offset().x < px(0.));
            assert_eq!(a.tex.insert.as_ref().unwrap().field.text(cx), formula);
        });
        click(v, "tex-scale-");
    }
}

#[test]
fn paper_preview_recomputes_references_when_content_or_order_changes() {
    use heron_markdown::MathNode;
    let mut cache = formula::PaperMath::default();
    let first = r"\newcommand{\X}{x}\begin{equation}\X\label{a}\end{equation}";
    let second = r"\begin{equation}y=\X+\eqref{a}\end{equation}";
    let rendered = cache.parse(&[first, second]);
    assert_eq!(rendered[1].fallback_text, "y=x+(1)");
    assert!(
        matches!(&rendered[1].layout.nodes[0], MathNode::Matrix{numbers,..} if numbers[0].as_deref()==Some("(2)"))
    );
    let changed = first.replace("{x}", "{z}");
    assert_eq!(cache.parse(&[&changed, second])[1].fallback_text, "y=z+(1)");
    assert!(!cache.parse(&[second, first])[0].is_valid());
    assert!(!cache.parse(&[second])[0].is_valid());
}

#[gpui::test]
fn zoomed_insert_keeps_actions_and_source_in_view(cx: &mut TestAppContext) {
    let f = setup_pdf_project(false);
    let (app, v) = cx.add_window_view(move |_, cx| HeronApp::new(Some(f.project), f.data, cx));
    v.simulate_resize(size(px(960.), px(640.)));
    app.update_in(v, |a, _, cx| a.open_document("papers/fixture.pdf", cx));
    pump_visual_until(v, &app, |a| {
        a.document
            .as_ref()
            .and_then(|d| d.pdf.as_ref())
            .is_some_and(|p| p.pages.contains_key(&p.current_page))
    });
    for _ in 0..3 {
        click(v, "pdf-zoom-in");
    }
    let left = v.debug_bounds("pdf-page").unwrap().left();
    click(v, "tex-cut");
    assert!((v.debug_bounds("tex-page-stack").unwrap().left() - left).abs() < px(1.25));
    app.update_in(v, |a, w, cx| {
        let anchor = a.page_anchor(160_000).unwrap();
        a.begin_insert(anchor, None, w, cx);
    });
    v.run_until_parked();
    v.simulate_input("x");
    v.run_until_parked();
    let viewport = v.debug_bounds("tex-paper").unwrap();
    let check = |v: &mut gpui::VisualTestContext, id: &'static str| {
        let b = v.debug_bounds(id).unwrap();
        assert!(
            b.left() >= viewport.left() && b.right() <= viewport.right() && b.size.width > px(0.),
            "{id} {b:?} outside {viewport:?}"
        );
    };
    for id in ["tex-store", "tex-cancel", "tex-source-editor"] {
        check(v, id);
    }
    click(v, "tex-store");
    pump_visual_until(v, &app, |a| !a.tex.saving && a.has_inserts());
    let id = app.read_with(&*v, |a, _| a.records().next().unwrap().id);
    // One atom keeps one paper row: the math child's tighter leading must not
    // make a single-row formula shorter than the saved source row beside it.
    v.run_until_parked();
    let math = v.debug_bounds("tex-math-viewport").unwrap();
    let source_row = v.debug_bounds("tex-source-text").unwrap();
    assert!(
        (math.size.height - source_row.size.height).abs() <= px(1.1),
        "math row {:?} does not match source row {:?}",
        math.size.height,
        source_row.size.height
    );
    let controls: [&'static str; 3] = ["move", "fold", "edit"]
        .map(|action| &*Box::leak(format!("tex-{action}-{id}").into_boxed_str()));
    let options: &'static str = Box::leak(format!("tex-options-{id}").into_boxed_str());
    let edit = controls[2];
    let source_mode: &'static str = Box::leak(format!("tex-mode-{id}-Source").into_boxed_str());
    // A saved insert reads quietly: the way back into editing plus one More.
    // Move and fold stay inside the opened controls, not on the reading paper.
    check(v, edit);
    check(v, options);
    for action in [controls[0], controls[1]] {
        assert!(
            v.debug_bounds(action).is_none(),
            "{action} showed while reading"
        );
    }
    assert!(
        v.debug_bounds(source_mode).is_none(),
        "mode switches showed while reading"
    );
    click(v, options);
    v.run_until_parked();
    for x in [0., -1000.] {
        app.update_in(v, |a, _, cx| {
            let scroll = &a.tex.scroll;
            scroll.set_offset(point(px(x).max(-scroll.max_offset().x), scroll.offset().y));
            cx.notify()
        });
        v.run_until_parked();
        check(v, "tex-source-text");
        check(v, source_mode);
        for action in controls {
            check(v, action);
        }
        check(v, options);
    }
    click(v, controls[1]);
    assert!(v.debug_bounds("tex-source-text").is_none());
    click(v, controls[1]);
    check(v, "tex-source-text");
    // 完成 closes the controls again, and More reopens them.
    click(v, options);
    v.run_until_parked();
    for action in [controls[0], controls[1], source_mode] {
        assert!(v.debug_bounds(action).is_none(), "{action} stayed open");
    }
    check(v, edit);
    check(v, options);
    click(v, options);
    v.run_until_parked();
    for action in controls {
        check(v, action);
    }
}
