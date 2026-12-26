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
    click(view, "region-reg_online_softmax");
    pump_visual_until(view, &app, |app| page_loaded(app, 4));
    app.read_with(&*view, |app, _| {
        check_pair(
            app,
            "lnk_10_softmaxh_136",
            paper,
            "code/csrc/flash_attn/src/softmax.h",
            136,
        )
    });
    click(view, "relation-lnk_08_flashattntritonpy_211");
    for (width, height) in [(1920., 1080.), (1440., 900.)] {
        view.simulate_resize(size(px(width), px(height)));
        view.run_until_parked();
        app.read_with(&*view, |app, _| {
            let id = "lnk_08_flashattntritonpy_211";
            check_pair(app, id, paper, "code/flash_attn/flash_attn_triton.py", 211);
            let (area, link, _) = app.page_links().find(|(_, l, _)| l.id == id).unwrap();
            let page = app.paper_page_bounds().unwrap();
            let from =
                page.top() + page.size.height * ((area.top + area.bottom) as f32 / 2_000_000.);
            let to =
                app.visible_code_bounds(&link.code).unwrap().top() + px(EDITOR_LINE_HEIGHT * 0.5);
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
    view.simulate_click(fusion, Modifiers::none());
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
        let (id, code, page) = targets
            .iter()
            .find(|(id, _, _)| selector.strip_prefix("relation-") == Some(id.as_str()))
            .unwrap();
        let row = view.debug_bounds(selector).expect(selector);
        view.simulate_click(row.center(), Modifiers::none());
        pump_visual_until(view, &app, |app| page_loaded(app, *page));
        app.read_with(&*view, |app, _| {
            check_pair(app, id, paper, &code.path, code.start as usize)
        });
    }
    assert_eq!(fs::read(fixture.project.join(LINKS_PATH)).unwrap(), before);
}
