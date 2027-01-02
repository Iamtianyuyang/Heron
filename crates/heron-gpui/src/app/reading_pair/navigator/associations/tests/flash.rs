use super::*;
use crate::app::reading_pair::page_loaded;

fn flash_project() -> Fixture {
    let fixture = setup_project();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/flash-attention");
    for relative in [
        LINKS_PATH,
        "papers/flash-attention.pdf",
        "code/csrc/flash_attn/src/flash_fwd_kernel.h",
        "code/csrc/flash_attn/src/flash.h",
        "code/csrc/flash_attn/src/softmax.h",
        "code/flash_attn/flash_attn_interface.py",
        "code/flash_attn/flash_attn_triton.py",
        "code/flash_attn/flash_blocksparse_attention.py",
        "code/flash_attn/flash_blocksparse_attn_interface.py",
        "code/hopper/mainloop_fwd_sm90_tma_gmma_ws.hpp",
    ] {
        let dest = fixture.project.join(relative);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::copy(example.join(relative), dest).unwrap();
    }
    fixture
}

#[gpui::test]
fn flash_first_use_opens_the_first_link_after_the_cover_but_honors_saved_pages(
    cx: &mut TestAppContext,
) {
    let fixture = flash_project();
    let path = fixture.project.join(LINKS_PATH);
    let mut registry = heron_domain::parse_links(&fs::read_to_string(&path).unwrap()).unwrap();
    // Reproduce a fresh export with an explicit code block. An inferred
    // unlinked pair must not take precedence over its real saved wire.
    registry
        .regions
        .retain(|region| region.id == "reg_hbm_bottleneck");
    registry
        .links
        .retain(|link| link.region_id.as_deref() == Some("reg_hbm_bottleneck"));
    registry.code_blocks.push(heron_domain::CodeBlock {
        id: "source-block".into(),
        color: 0,
        code: registry.links[0].code.clone(),
    });
    fs::write(&path, links_yaml(&registry).unwrap()).unwrap();
    let before = fs::read(&path).unwrap();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    let selected = app.read_with(&*view, |app, _| {
        let id = app.selected_link.as_deref().expect("verified association");
        assert!(app.located_wire(id));
        assert_eq!(app.drawn_wire(id).len(), 65);
        id.to_owned()
    });
    // Annotating the opening selection does not require clicking a different
    // association first. A saved page alone is not a request to unpair it.
    click(view, "desk-toggle-inspector");
    click(view, "pair-inspector-edit");
    view.simulate_keystrokes("ctrl-a");
    view.simulate_input("对照 HBM 访问成本");
    click(view, "desk-note-save");
    pump_visual_until(view, &app, |app| {
        !app.editing_paper_note()
            && !app.reading_write_pending()
            && !app.session.as_ref().unwrap().preferences_pending()
    });
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap()
    });

    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 3));
    app.update_in(view, |app, _, cx| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert!(file
            .links
            .iter()
            .any(|l| l.id == selected && l.note == "对照 HBM 访问成本"));
        assert_eq!(app.selected_link.as_ref(), Some(&selected));
        assert!(app.reading_pair.as_ref().unwrap().sidebar_visible());
        let id = selected.as_str();
        assert!(app.located_wire(id));
        assert_eq!(app.drawn_wire(id).len(), 65);
        assert!(app.go_to_pdf_page(0, cx));
    });
    pump_visual_until(view, &app, |app| {
        page_loaded(app, 0)
            && !app.reading_write_pending()
            && !app.session.as_ref().unwrap().preferences_pending()
    });
    app.update_in(view, |app, _, _| {
        app.session.take().unwrap().close().unwrap()
    });

    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    assert_eq!(fs::read(path).unwrap(), before);
}

#[gpui::test]
fn flash_navigation_resolves_each_implementation_and_keeps_the_selected_port_level(
    cx: &mut TestAppContext,
) {
    let fixture = flash_project();
    let before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let project = fixture.project.clone();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    let paper = "papers/flash-attention.pdf";
    app.read_with(&*view, |app, _| {
        check_pair(
            app,
            "lnk_03_flashattninterfacepy_98",
            paper,
            "code/flash_attn/flash_attn_interface.py",
            98,
        );
    });
    assert!(
        view.debug_bounds("region-reg_io_aware").unwrap().top()
            < view
                .debug_bounds("region-reg_online_softmax")
                .unwrap()
                .top()
    );
    let original = view.debug_bounds("region-reg_online_softmax").unwrap();
    assert!(view
        .debug_bounds("relation-lnk_08_flashattntritonpy_211")
        .is_none());
    assert!(view
        .debug_bounds("relation-lnk_03_flashattninterfacepy_98")
        .is_some());
    click(view, "region-reg_online_softmax");
    pump_visual_until(view, &app, |app| page_loaded(app, 4));
    assert_eq!(
        view.debug_bounds("region-reg_online_softmax").unwrap(),
        original
    );
    assert!(view
        .debug_bounds("relation-lnk_03_flashattninterfacepy_98")
        .is_none());
    assert!(view
        .debug_bounds("relation-note-lnk_10_softmaxh_136")
        .is_some());
    app.read_with(&*view, |app, _| {
        app.assert_source_styles("cpp");
        check_pair(
            app,
            "lnk_10_softmaxh_136",
            paper,
            "code/csrc/flash_attn/src/softmax.h",
            136,
        )
    });
    click(view, "relation-lnk_08_flashattntritonpy_211");
    assert!(view
        .debug_bounds("relation-note-lnk_08_flashattntritonpy_211")
        .is_some());
    for (width, height) in [(1920., 1080.), (1440., 900.)] {
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        let seam = view.debug_bounds("desk-relation-seam").unwrap();
        let split = view.debug_bounds("desk-split").unwrap();
        let navigation = view.debug_bounds("desk-navigation-heading").unwrap();
        let pdf = view.debug_bounds("pdf-scroll").unwrap();
        let source = view.debug_bounds("editor-scroll").unwrap();
        let gap = app.read_with(&*view, |app, _| {
            app.reading_pair.as_ref().unwrap().split.wire_gap
        });
        let lane = pdf.right() + px(1.);
        assert!(
            (split.center().x - (lane + gap * 0.5)).abs() <= px(1.),
            "{width} {seam:?} {split:?} gap {gap:?}"
        );
        assert!(
            (source.left() - lane - gap).abs() <= px(1.),
            "{width} {source:?} {pdf:?} gap {gap:?}"
        );
        assert!((seam.center().x - source.left()).abs() <= px(1.));
        assert_eq!(navigation.right(), pdf.left());
        app.read_with(&*view, |app, _| {
            app.assert_source_styles("python");
            let id = "lnk_08_flashattntritonpy_211";
            check_pair(app, id, paper, "code/flash_attn/flash_attn_triton.py", 211);
            assert_eq!(app.status.message, "第 211–226 行");
            let (area, link, _) = app.page_links().find(|(_, l, _)| l.id == id).unwrap();
            let page = app.paper_page_bounds().unwrap();
            let from =
                page.top() + page.size.height * ((area.top + area.bottom) as f32 / 2_000_000.);
            let code = app.visible_code_bounds(&link.code).unwrap();
            let to = app.drawn_wire(id).last().unwrap().y;
            assert!(to >= code.top() && to <= code.bottom());
            assert!(code.top() >= app.editor_scroll.bounds().top());
            assert!(
                (from - to).abs() <= px(2.),
                "paper {from:?} and code {to:?} at {width}"
            );
        });
    }
    let fusion = app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        let area = file
            .regions
            .iter()
            .find(|r| r.id == "reg_kernel_fusion")
            .unwrap()
            .theory
            .area
            .as_ref()
            .unwrap();
        let page = app.paper_page_bounds().unwrap();
        page.origin
            + point(
                page.size.width * 0.5,
                page.size.height * ((area.top + area.bottom) as f32 / 2_000_000.),
            )
    });
    let before_press = view.debug_bounds("pdf-page").unwrap();
    view.simulate_mouse_down(fusion, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    assert_eq!(view.debug_bounds("pdf-page"), Some(before_press));
    view.simulate_mouse_up(fusion, MouseButton::Left, Modifiers::none());
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        check_pair(
            app,
            "lnk_15_flashfwdkernelh_350",
            paper,
            "code/csrc/flash_attn/src/flash_fwd_kernel.h",
            350,
        )
    });
    for tab in [
        "btn-sidebar-files",
        "btn-sidebar-outline",
        "btn-sidebar-paper",
        "btn-sidebar-relations",
    ] {
        click(view, tab);
        app.read_with(&*view, |app, _| assert_eq!(app.paper_link_count(), 23));
    }
    view.simulate_resize(size(px(1920.), px(1360.)));
    view.run_until_parked();
    let targets = app.read_with(&*view, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        file.links
            .iter()
            .map(|l| {
                let region = file
                    .regions
                    .iter()
                    .find(|r| Some(&r.id) == l.region_id.as_ref())
                    .unwrap();
                (
                    l.id.clone(),
                    l.code.clone(),
                    region.id.clone(),
                    region.theory.area.as_ref().unwrap().page as usize - 1,
                )
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(targets.len(), 23);
    let selectors = [
        "relation-lnk_01_flashattntritonpy_139",
        "relation-lnk_02_flashattntritonpy_843",
        "relation-lnk_03_flashattninterfacepy_98",
        "relation-lnk_04_flashattntritonpy_1025",
        "relation-lnk_05_flashattninterfacepy_855",
        "relation-lnk_06_mainloopfwdsm90tmagmmawshpp_63",
        "relation-lnk_07_flashattntritonpy_159",
        "relation-lnk_08_flashattntritonpy_211",
        "relation-lnk_09_flashattntritonpy_246",
        "relation-lnk_10_softmaxh_136",
        "relation-lnk_11_flashattntritonpy_305",
        "relation-lnk_12_flashattninterfacepy_880",
        "relation-lnk_13_flashattntritonpy_480",
        "relation-lnk_14_softmaxh_169",
        "relation-lnk_15_flashfwdkernelh_350",
        "relation-lnk_16_flashattninterfacepy_1208",
        "relation-lnk_17_flashh_47",
        "relation-lnk_18_flashattninterfacepy_31",
        "relation-lnk_19_flashattntritonpy_49",
        "relation-lnk_20_flashblocksparseattninterfacepy_7",
        "relation-lnk_21_flashblocksparseattninterfacepy_42",
        "relation-lnk_22_flashblocksparseattentionpy_40",
        "relation-lnk_23_flashblocksparseattninterfacepy_86",
    ];
    for selector in selectors {
        let (id, code, region_id, page) = targets
            .iter()
            .find(|(id, _, _, _)| selector.strip_prefix("relation-") == Some(id.as_str()))
            .unwrap();
        if view.debug_bounds(selector).is_none() {
            let passage = [
                "region-reg_io_aware",
                "region-reg_hbm_bottleneck",
                "region-reg_tiling_blocks",
                "region-reg_online_softmax",
                "region-reg_recomputation",
                "region-reg_checkpoint_stats",
                "region-reg_kernel_fusion",
                "region-reg_theorem_exact",
                "region-reg_theorem_io",
                "region-reg_block_sparse",
            ]
            .into_iter()
            .find(|target| target.strip_prefix("region-") == Some(region_id.as_str()))
            .unwrap();
            let row = view.debug_bounds(passage).expect(passage);
            view.simulate_click(row.center(), Modifiers::none());
            pump_visual_until(view, &app, |app| page_loaded(app, *page));
        }
        let row = view.debug_bounds(selector).expect(selector);
        view.simulate_click(row.center(), Modifiers::none());
        pump_visual_until(view, &app, |app| page_loaded(app, *page));
        app.read_with(&*view, |app, _| {
            check_pair(app, id, paper, &code.path, code.start as usize);
            if id == "lnk_14_softmaxh_169" {
                assert_eq!(app.status.message, "对应 1 · 第 169–186 行");
            }
            check_visual_pair(app, id, 1920., 1360.);
        });
        // Reflow the same selection across drawer, docked and full-screen
        // layouts. Re-selecting between sizes would mask stale scroll offsets.
        for (width, height) in [
            (960., 640.),
            (1440., 900.),
            (1920., 1080.),
            (2560., 1440.),
            (1920., 1360.),
        ] {
            view.simulate_resize(size(px(width), px(height)));
            view.run_until_parked();
            app.read_with(&*view, |app, _| check_visual_pair(app, id, width, height));
        }
    }
    assert_eq!(fs::read(fixture.project.join(LINKS_PATH)).unwrap(), before);
}

#[track_caller]
fn check_visual_pair(app: &HeronApp, id: &str, width: f32, height: f32) {
    assert_eq!(app.selected_link.as_deref(), Some(id));
    // The checkpoint passage is nested inside recomputation. It has
    // two implementations in distinct files, each with a local ①.
    if matches!(id, "lnk_13_flashattntritonpy_480" | "lnk_14_softmaxh_169") {
        assert_eq!(app.selected_region.as_deref(), Some("reg_checkpoint_stats"));
        let (_, link, _) = app.page_links().find(|(_, l, _)| l.id == id).unwrap();
        assert_eq!(app.number_and_color(link).unwrap().0, 1);
        assert!(
            app.drawn_wire(id).is_empty(),
            "unexpected inner wire for {id}"
        );
        for (paper, view) in [
            (true, app.paired_pdf_scroll().unwrap().bounds()),
            (false, app.editor_scroll.bounds()),
        ] {
            let chip = app
                .drawn_marker(id, paper)
                .unwrap_or_else(|| panic!("missing {id} at {width}×{height}, paper={paper}"));
            assert!(
                chip.is_contained_within(&view),
                "{id} {chip:?} outside {view:?}"
            );
        }
        return;
    }
    check_wire(app, id, width, height);
}

#[track_caller]
fn check_wire(app: &HeronApp, id: &str, width: f32, height: f32) {
    assert_eq!(app.selected_link.as_deref(), Some(id));
    let points = app.drawn_wire(id);
    let delta = |p: gpui::Point<Pixels>| f32::from(p.x).hypot(f32::from(p.y));
    assert_eq!(points.len(), 65, "incomplete {id} at {width}×{height}");
    let length: f32 = points.windows(2).map(|p| delta(p[0] - p[1])).sum();
    let span = points[64] - points[0];
    assert!(span.x > px(10.), "zero or reversed route {id}");
    assert!(points.windows(2).all(|p| p[0].x <= p[1].x + px(0.01)));
    eprintln!(
        "wire {id} {width}x{height} n={} dx={:.1} dy={:.1} len={length:.1} distance={:.1}",
        points.len(),
        f32::from(span.x),
        f32::from(span.y),
        delta(span)
    );
    assert!(
        span.y.abs() <= px(2.) && length <= delta(span) + 0.5,
        "detour {id} at {width}×{height}: {span:?} length {length}, offset {:?} limit {:?}",
        app.editor_scroll.offset(),
        app.editor_scroll.max_offset(),
    );
}

#[track_caller]
fn check_headings(app: &gpui::Entity<HeronApp>, view: &mut VisualTestContext) {
    view.run_until_parked();
    let gap = app.read_with(&*view, |app, _| {
        app.reading_pair.as_ref().unwrap().split.wire_gap
    });
    let heading = view.debug_bounds("desk-navigation-heading");
    let mut bounds = |id| {
        view.debug_bounds(id)
            .unwrap_or_else(|| panic!("missing {id}"))
    };
    let seam = bounds("desk-relation-seam");
    let split = bounds("desk-split");
    let paper = bounds("pdf-scroll");
    let source = bounds("editor-scroll");
    let lines = bounds("desk-route-lines");
    let label = bounds("desk-route-file");
    let root = bounds("heron-root");
    let lane = paper.right() + px(1.);
    // The divider rides the middle of the wire gap between the two panes.
    assert!(
        (split.center().x - (lane + gap * 0.5)).abs() <= px(1.),
        "marker {seam:?} divider {split:?} gap {gap:?} in {root:?}"
    );
    assert!((seam.center().x - source.left()).abs() <= px(1.));
    assert!(
        (source.left() - lane - gap).abs() <= px(1.),
        "pane seam {paper:?} {source:?} gap {gap:?}"
    );
    if let Some(navigation) = heading {
        assert_eq!(navigation.right(), paper.left());
    }
    assert!(bounds("desk-page-tools").right() <= bounds("desk-route-paper").left());
    assert!(
        seam.right() <= label.left() && label.size.width > px(0.),
        "{label:?}"
    );
    assert!(
        label.right() <= lines.left(),
        "file {label:?} overlaps range {lines:?} at seam {seam:?} in {root:?}"
    );
    // Wide headers keep both identifiers; on the narrow tier the seam keeps
    // its reserved title width and the symbol truncates away instead.
    if source.size.width >= px(560.) {
        let function = bounds("desk-route-symbol");
        assert!(label.right() <= function.left());
        assert!(
            function.size.width >= px(40.),
            "missing identifier at {source:?}: {function:?}"
        );
        assert!(function.right() <= lines.left());
    }
    assert!(lines.is_contained_within(&bounds("desk-route-code")));
    assert!(lines.right() <= bounds("desk-associations").left());
    assert!(
        lines.right() <= source.right(),
        "range {lines:?} must stay in {source:?}"
    );
}

#[gpui::test]
fn flash_reopen_keeps_the_low_theorem_visible_across_reflow_until_manual_scroll(
    cx: &mut TestAppContext,
) {
    let fixture = flash_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "region-reg_theorem_exact");
    pump_visual_until(view, &app, |app| {
        page_loaded(app, 4)
            && !app.reading_write_pending()
            && !app.session.as_ref().unwrap().preferences_pending()
    });
    let id = app.update_in(view, |app, _, _| {
        let id = app.selected_link.clone().unwrap();
        app.session.take().unwrap().close().unwrap();
        id
    });

    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(1440.), px(900.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 4));
    for (w, h) in [(1440., 900.), (1920., 810.), (2560., 900.), (1920., 720.)] {
        view.simulate_resize(size(px(w), px(h)));
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            assert_eq!(app.selected_link.as_ref(), Some(&id));
            let page = app.paper_page_bounds().unwrap();
            let (area, _, _) = app.page_links().find(|(_, l, _)| l.id == id).unwrap();
            let view = app.paired_pdf_scroll().unwrap().bounds();
            let top = page.top() + page.size.height * (area.top as f32 / 1_000_000.);
            let bottom = page.top() + page.size.height * (area.bottom as f32 / 1_000_000.);
            assert!(
                top >= view.top() && bottom <= view.bottom(),
                "{w}×{h}: theorem {top:?}..{bottom:?} outside {view:?}"
            );
            let wire = app.drawn_wire(&id);
            assert_eq!(wire.len(), 65, "missing wire at {w}×{h}");
            assert!(
                (wire[0].y - wire[64].y).abs() <= px(2.),
                "{w}×{h}: {:?} to {:?}",
                wire[0],
                wire[64]
            );
        });
        assert!(view.debug_bounds("btn-sidebar-relations").is_some());
    }

    app.update_in(view, |app, _, cx| {
        app.paired_pdf_scroll()
            .unwrap()
            .set_offset(point(px(0.), px(0.)));
        cx.notify();
    });
    view.run_until_parked();
    view.simulate_resize(size(px(2160.), px(760.)));
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.paired_pdf_scroll().unwrap().offset().y, px(0.));
        assert!(app.drawn_wire(&id).is_empty());
    });
}

#[gpui::test]
fn flash_writing_round_trip_realigns_on_resize_and_keeps_manual_scroll(cx: &mut TestAppContext) {
    let fixture = flash_project();
    let project = fixture.project.clone();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    let id = "lnk_03_flashattninterfacepy_98";
    app.read_with(&*view, |app, _| check_wire(app, id, 1920., 1080.));
    for (width, height) in [(960., 640.), (1920., 1080.)] {
        click(view, "btn-view-writing");
        click(view, "btn-view-settings");
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        click(view, "btn-view-document");
        view.run_until_parked();
        app.read_with(&*view, |app, _| check_wire(app, id, width, height));
    }
    let manual = app.update_in(view, |app, _, cx| {
        let offset = app.editor_scroll.offset() - point(px(0.), px(140.));
        app.editor_scroll.set_offset(offset);
        cx.notify();
        offset
    });
    view.run_until_parked();
    click(view, "btn-view-writing");
    click(view, "btn-view-document");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        assert_eq!(app.editor_scroll.offset(), manual)
    });
}

#[gpui::test]
fn flash_drag_handles_leave_the_abstract_readable(cx: &mut TestAppContext) {
    let fixture = flash_project();
    let project = fixture.project.clone();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    for (w, h) in [(1920., 1080.), (1440., 900.), (960., 640.), (2560., 1440.)] {
        view.simulate_resize(size(px(w), px(h)));
        view.run_until_parked();
        let grip = app.read_with(&*view, |app, _| app.check_flash_controls());
        view.simulate_mouse_move(grip, None, Modifiers::none());
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            assert_eq!(grip, app.check_flash_controls())
        });
    }
}

#[gpui::test]
fn flash_simultaneous_targets_share_the_viewport_without_hiding_the_first_line(
    cx: &mut TestAppContext,
) {
    let fixture = flash_project();
    let project = fixture.project.clone();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    click(view, "region-reg_online_softmax");
    pump_visual_until(view, &app, |app| page_loaded(app, 4));
    click(view, "relation-lnk_08_flashattntritonpy_211");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let id = "lnk_08_flashattntritonpy_211";
        check_wire(app, id, 1920., 1080.);
        let (_, active, _) = app.page_links().find(|(_, l, _)| l.id == id).unwrap();
        let first = app.visible_code_bounds(&active.code).unwrap().top();
        let origin = app.editor_scroll.bounds().top();
        let points = app.drawn_wire("lnk_09_flashattntritonpy_246");
        assert_eq!(points.len(), 65);
        let length = points
            .windows(2)
            .map(|p| {
                let d = p[1] - p[0];
                f32::from(d.x).hypot(f32::from(d.y))
            })
            .sum::<f32>();
        eprintln!("sibling length={length:.1} first={first:?} viewport={origin:?}");
        assert!(first >= origin + px(EDITOR_LINE_HEIGHT - 1.));
        let direct = {
            let d = points[64] - points[0];
            f32::from(d.x).hypot(f32::from(d.y))
        };
        // The sibling branch leaves room for the selected one by staying a
        // direct path, so it may not be much longer than its own endpoints.
        assert!(
            length <= direct * 1.1,
            "sibling branch detours: {length:.1} over {direct:.1}"
        );
    });
}

#[gpui::test]
fn flash_headers_track_both_drags_panels_and_window_sizes(cx: &mut TestAppContext) {
    let fixture = flash_project();
    let project = fixture.project.clone();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    for (width, height) in [
        (960., 640.),
        (1152., 720.),
        (1366., 768.),
        (1440., 900.),
        (2560., 1440.),
        (1920., 1080.),
    ] {
        view.simulate_resize(size(px(width), px(height)));
        check_headings(&app, view);
        if width == 960. {
            let file = view.debug_bounds("desk-route-file").unwrap();
            let range = view.debug_bounds("desk-route-lines").unwrap();
            // The narrow header keeps the file and the line range readable; the
            // symbol needs width the seam does not hand back at this tier.
            assert!(file.size.width >= px(68.), "{file:?}");
            assert!(range.size.width >= px(48.), "{range:?} {file:?}");
        }
    }
    app.update_in(view, |app, window, cx| {
        app.activate_outline_symbol(211, window, cx)
    });
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let cursor = app.editor_cursor_position().unwrap();
        assert_eq!(cursor.line, 210);
        let row = app.editor_wrap.row_for(cursor);
        let y =
            px(EDITOR_TOP_PADDING + row as f32 * EDITOR_LINE_HEIGHT) + app.editor_scroll.offset().y;
        let height = app.editor_scroll.bounds().size.height;
        assert!(
            y >= px(0.) && y < height * 0.48,
            "the function body is below the fold {y:?}"
        );
    });
    click(view, "desk-route-code");
    for x in [1225., 1440., 820., 624., 1072.] {
        let from = view.debug_bounds("desk-split-core").unwrap().center();
        let to = point(px(x), from.y);
        view.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        view.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        view.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        check_headings(&app, view);
        assert!((view.debug_bounds("desk-split").unwrap().center().x - to.x).abs() <= px(2.));
    }
    for button in [
        "desk-associations",
        "desk-toggle-sidebar",
        "desk-toggle-sidebar",
        "desk-associations",
    ] {
        click(view, button);
        check_headings(&app, view);
    }
}

#[gpui::test]
fn flash_relation_follows_keyboard_search_and_compact_drawer(cx: &mut TestAppContext) {
    let fixture = flash_project();
    let project = fixture.project.clone();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(project), fixture.data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    pump_visual_until(view, &app, |app| page_loaded(app, 0));
    let paper = "papers/flash-attention.pdf";
    let triton = "code/flash_attn/flash_attn_triton.py";
    click(view, "btn-sidebar-relations");
    app.update_in(view, |app, window, _| {
        assert!(app.sidebar.relation_focus.is_focused(window))
    });
    view.simulate_keystrokes("down down down");
    view.run_until_parked();
    app.read_with(&*view, |app, _| assert!(page_loaded(app, 0)));
    view.simulate_keystrokes("enter");
    pump_visual_until(view, &app, |app| page_loaded(app, 4));
    app.update_in(view, |app, window, _| {
        check_pair(
            app,
            "lnk_10_softmaxh_136",
            paper,
            "code/csrc/flash_attn/src/softmax.h",
            136,
        );
        assert!(app.sidebar.relation_focus.is_focused(window));
    });
    let prior = view
        .debug_bounds("relation-lnk_08_flashattntritonpy_211")
        .unwrap();
    view.simulate_keystrokes("right down space");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        check_pair(app, "lnk_08_flashattntritonpy_211", paper, triton, 211)
    });
    assert_eq!(
        prior,
        view.debug_bounds("relation-lnk_08_flashattntritonpy_211")
            .unwrap()
    );
    click(view, "relation-search");
    view.simulate_input("triton L246");
    results(view, &app, 1);
    view.simulate_keystrokes("enter");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        check_pair(app, "lnk_09_flashattntritonpy_246", paper, triton, 246)
    });
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    click(view, "desk-toggle-sidebar");
    let panel = view.debug_bounds("relation-details").unwrap();
    let region = view
        .debug_bounds("region-reg_online_softmax")
        .expect("active passage in drawer");
    assert!(region.bottom() <= panel.top());
    for (selector, identifier, range_selector) in [
        (
            "relation-lnk_08_flashattntritonpy_211",
            "relation-lnk_08_flashattntritonpy_211-symbol",
            "relation-lnk_08_flashattntritonpy_211-range",
        ),
        (
            "relation-lnk_09_flashattntritonpy_246",
            "relation-lnk_09_flashattntritonpy_246-symbol",
            "relation-lnk_09_flashattntritonpy_246-range",
        ),
        (
            "relation-lnk_10_softmaxh_136",
            "relation-lnk_10_softmaxh_136-symbol",
            "relation-lnk_10_softmaxh_136-range",
        ),
    ] {
        let item = view.debug_bounds(selector).expect(selector);
        assert!(item.is_contained_within(&panel));
        let symbol = view
            .debug_bounds(identifier)
            .expect("an implementation needs a visible function even in the short drawer");
        assert!(symbol.is_contained_within(&item));
        assert!(symbol.size.width >= px(96.));
        let range = view.debug_bounds(range_selector).expect(range_selector);
        assert!(range.is_contained_within(&item));
        assert!(range.bottom() <= symbol.top() + px(1.));
        assert!(symbol.size.width >= item.size.width - px(24.));
        assert!(
            item.bottom()
                <= view
                    .debug_bounds("relation-note-lnk_09_flashattntritonpy_246")
                    .unwrap()
                    .top()
        );
    }
    click(view, "relation-lnk_10_softmaxh_136");
    assert!(view.debug_bounds("relation-details").is_none());
    app.update_in(view, |app, window, _| {
        check_pair(
            app,
            "lnk_10_softmaxh_136",
            paper,
            "code/csrc/flash_attn/src/softmax.h",
            136,
        );
        assert!(app.editor_focus.is_focused(window));
    });
}
