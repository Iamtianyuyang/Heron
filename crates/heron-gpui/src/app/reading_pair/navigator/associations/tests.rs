use super::*;
use crate::app::tests::{
    click, legacy_contract_file, pump_visual_until, setup_pdf_project, setup_project, Fixture,
};
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};
use heron_domain::{links::LINKS_PATH, links_yaml};
use std::fs;

mod flash;
mod guards;
mod pending;

const FIRST: &str = "theory/ddpm.md";
const OTHER: &str = "theory/z/ddpm.md";
const TRAIN: &str = "src/train.py";
const BRANCH: &str = "src/z/train.py";

fn matching_source(fixture: &Fixture) -> String {
    let path = fixture.project.join(TRAIN);
    let text = fs::read_to_string(&path)
        .unwrap()
        .replace("return model(x, t)", "model(x,t)");
    fs::write(path, &text).unwrap();
    text
}

fn two_papers() -> Fixture {
    let fixture = setup_project();
    let root = &fixture.project;
    fs::create_dir(root.join("theory/z")).unwrap();
    fs::create_dir(root.join("src/z")).unwrap();
    fs::write(root.join(OTHER), "# Other\n\n## B\n\npredict noise\n").unwrap();
    let text = matching_source(&fixture);
    fs::write(root.join(BRANCH), format!("{text}    model(x,t)\n")).unwrap();
    let mut file = legacy_contract_file();
    for n in 2..=68 {
        let mut region = file.regions[0].clone();
        region.id = format!("reg_noise_{n:02}");
        let mut link = file.links[0].clone();
        link.id = format!("lnk_noise_{n:02}");
        link.code.symbol = Some("model".into());
        link.note = format!("推导第{n}项");
        if n >= 65 {
            region.theory.path = OTHER.into();
            link.theory.path = OTHER.into();
            link.code.path = BRANCH.into();
        }
        if n == 65 {
            link.note.push_str(&"注🙂\n".repeat(400));
            link.note.push_str("尾端备注");
        }
        if n == 66 {
            link.region_id = Some("reg_noise_65".into());
            link.code.start = 13;
            link.code.end = 13;
        } else {
            link.region_id = Some(region.id.clone());
            region.muted = n == 67;
            file.regions.push(region);
        }
        link.muted = n == 68;
        file.links.push(link);
    }
    file.sort();
    fs::write(root.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    fixture
}

fn desk<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<HeronApp>, &'a mut VisualTestContext) {
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    view.simulate_resize(size(px(1920.), px(1080.)));
    app.update_in(view, |app, window, cx| {
        app.root_focus().focus(window, cx);
        app.open_document(FIRST, cx);
    });
    view.run_until_parked();
    (app, view)
}

fn results(view: &mut VisualTestContext, app: &Entity<HeronApp>, count: usize) {
    pump_visual_until(view, app, |app| !app.search_loading);
    app.read_with(&*view, |app, _| {
        assert!(app.search_open);
        assert_eq!(app.search_mode, SearchMode::Associations);
        assert_eq!(app.search_error, None);
        assert_eq!(
            app.search_results.len(),
            count,
            "query {:?}",
            app.search_query
        );
    });
}

fn open(view: &mut VisualTestContext, app: &Entity<HeronApp>, query: &str, count: usize) {
    view.simulate_keystrokes("ctrl-shift-f");
    view.run_until_parked();
    app.update_in(view, |app, window, _| {
        assert!(app.search_open);
        assert_eq!(app.search_mode, SearchMode::Content);
        assert!(app.search_focus.is_focused(window));
    });
    let overlay = view.debug_bounds("search-overlay").unwrap();
    let button = view.debug_bounds("search-mode-associations").unwrap();
    assert!(button.is_contained_within(&overlay));
    assert!(button.is_contained_within(&view.debug_bounds("heron-root").unwrap()));
    click(view, "search-mode-associations");
    app.update_in(view, |app, window, _| {
        assert_eq!(app.search_mode, SearchMode::Associations);
        assert!(app.search_focus.is_focused(window));
    });
    if !query.is_empty() {
        view.simulate_input(query);
    }
    results(view, app, count);
}

fn check_pair(app: &HeronApp, link: &str, paper: &str, source: &str, line: usize) {
    assert!(!app.search_open);
    assert_eq!(app.document.as_ref().unwrap().path, paper);
    assert_eq!(app.reading_pair.as_ref().unwrap().path, source);
    assert_eq!(app.selected_link.as_deref(), Some(link));
    assert!(app.located_wire(link));
    assert_eq!(app.editor_cursor_position().unwrap().line, line - 1);
}

#[gpui::test]
fn virtual_rows_select_the_real_branch_by_keyboard_and_mouse(cx: &mut TestAppContext) {
    let fixture = two_papers();
    let (app, view) = desk(cx, &fixture);
    view.simulate_keystrokes("ctrl-shift-f");
    view.simulate_keystrokes("tab");
    results(view, &app, 66);
    assert!(view.debug_bounds("association-lnk_noise_65").is_none());
    for _ in 0..64 {
        view.simulate_keystrokes("down");
    }
    view.run_until_parked();
    assert!(view.debug_bounds("association-lnk_noise_65").is_some());
    view.simulate_keystrokes("enter");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        check_pair(app, "lnk_noise_65", OTHER, BRANCH, 10);
        assert_eq!(app.status.message, "第 10 行");
        assert_eq!(app.highlight, Some((5, 5)));
    });
    open(view, &app, "MoDeL L13 推导第66项 theory/z src/z", 1);
    click(view, "association-lnk_noise_66");
    app.read_with(&*view, |app, _| {
        check_pair(app, "lnk_noise_66", OTHER, BRANCH, 13);
        assert_eq!(app.status.message, "第 13 行");
        assert_eq!(app.selected_region.as_deref(), Some("reg_noise_65"));
    });
    open(view, &app, "src/train.py 推导第31项", 1);
    click(view, "association-lnk_noise_31");
    app.read_with(&*view, |app, _| {
        check_pair(app, "lnk_noise_31", FIRST, TRAIN, 10);
        assert_eq!(app.highlight, Some((3, 3)));
    });
}

#[gpui::test]
fn fields_must_match_the_same_record_and_lines_are_one_based(cx: &mut TestAppContext) {
    let fixture = two_papers();
    let (app, view) = desk(cx, &fixture);
    view.simulate_resize(size(px(960.), px(640.)));
    open(view, &app, "MODEL", 66);
    for (query, count) in [
        ("model(x,t)", 1),
        ("L1", 0),
        ("13", 2),
        ("L13", 1),
        (r"src\z\train.py", 2),
        ("theory/z/ddpm.md", 2),
        ("推导第31项", 1),
        ("推导第31项 src/z", 0),
        ("推导第67项", 0),
        ("推导第68项", 0),
        ("预测噪声 实现 model L10", 65),
        ("尾端备注", 1),
    ] {
        app.update_in(view, |app, _, cx| app.set_search_query(query.into(), cx));
        results(view, &app, count);
        if count == 0 {
            view.simulate_keystrokes("enter");
            results(view, &app, 0);
        }
    }
    app.update_in(view, |app, _, cx| {
        app.set_search_query("长".repeat(201), cx)
    });
    pump_visual_until(view, &app, |app| !app.search_loading);
    app.read_with(&*view, |app, _| {
        assert!(app.search_error.is_some());
        assert!(app.search_results.is_empty());
    });
    app.update_in(view, |app, _, cx| app.set_search_query(String::new(), cx));
    results(view, &app, 66);
}
