use super::super::*;

pub(crate) fn legacy_contract_file() -> LinksFile {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/theory-links.contract.json");
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    serde_json::from_value(value["file"].clone()).unwrap()
}

pub(crate) fn setup_project() -> Fixture {
    let temp = tempdir().unwrap();
    let project = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(project.join("theory")).unwrap();
    fs::create_dir_all(project.join("src")).unwrap();
    fs::write(project.join("theory/ddpm.md"), "# DDPM\n\npredict noise\n").unwrap();
    let source = (1..=12)
        .map(|line| {
            if line == 10 {
                "    return model(x, t)".to_string()
            } else {
                format!("# source line {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(project.join("src/train.py"), format!("{source}\n")).unwrap();
    fs::write(
        project.join(LINKS_PATH),
        links_yaml(&legacy_contract_file()).unwrap(),
    )
    .unwrap();
    Fixture {
        _temp: temp,
        project,
        data,
    }
}

pub(crate) fn setup_pdf_project(with_area: bool) -> Fixture {
    let fixture = setup_project();
    fs::create_dir_all(fixture.project.join("papers")).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/flash-attention/papers/flash-attention.pdf");
    fs::copy(source, fixture.project.join("papers/fixture.pdf")).unwrap();
    let mut file = legacy_contract_file();
    file.regions[0].theory.path = "papers/fixture.pdf".to_string();
    file.regions[0].theory.start.text = "FlashAttention".to_string();
    file.regions[0].theory.end.text = "FlashAttention".to_string();
    file.regions[0].theory.area = with_area.then(|| PageArea {
        page: 1,
        left: 100_000,
        top: 100_000,
        right: 400_000,
        bottom: 200_000,
        digest: "ab".repeat(32),
    });
    file.links[0].theory.path = "papers/fixture.pdf".to_string();
    file.schema = file.canonical_schema();
    fs::write(fixture.project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    fixture
}

pub(crate) fn pump_until(
    cx: &mut TestAppContext,
    app: &Entity<HeronApp>,
    predicate: impl Fn(&HeronApp) -> bool,
) {
    // 15 秒：并行跑整个工作区时后台任务可能超过 5 秒才落地。
    for _ in 0..600 {
        cx.run_until_parked();
        if app.read_with(cx, |app, _| predicate(app)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("timed out waiting for PDF background work");
}

#[track_caller]
pub(crate) fn pump_visual_until(
    cx: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    predicate: impl Fn(&HeronApp) -> bool,
) {
    // 15 秒：并行跑整个工作区时后台任务可能超过 5 秒才落地。
    for _ in 0..600 {
        cx.run_until_parked();
        if app.read_with(&*cx, |app, _| predicate(app)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("timed out waiting for background search");
}

pub(crate) fn open_project_window<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<HeronApp>, &'a mut VisualTestContext) {
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, cx) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    (app, cx)
}

pub(crate) fn pump_writing_until(
    cx: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    mut predicate: impl FnMut(&HeronApp) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        cx.run_until_parked();
        if app.read_with(&*cx, |app, _| predicate(app)) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for writing background work"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub(crate) fn enter_writing_view(cx: &mut VisualTestContext, app: &Entity<HeronApp>) {
    click(cx, "btn-view-writing");
    pump_writing_until(cx, app, |app| {
        app.center_view == CenterView::Writing
            && app.writing_ui.drafts_loaded
            && !app.writing_ui.drafts_loading
    });
}

pub(crate) fn open_writing_draft_row(
    cx: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    index: usize,
    expected_path: &str,
) {
    let selector: &'static str = Box::leak(format!("writing-draft-{index}").into_boxed_str());
    click(cx, selector);
    pump_writing_until(cx, app, |app| {
        app.writing_ui.opening_path.is_none()
            && app
                .writing_ui
                .document
                .as_ref()
                .is_some_and(|document| document.path == expected_path)
            && app.editor.is_some()
            && app.editing
    });
}

pub(crate) fn close_project_session(cx: &mut VisualTestContext, app: &Entity<HeronApp>) {
    app.update(cx, |app, _| {
        if let Some(mut session) = app.session.take() {
            session.close().expect("close project session");
        }
    });
}

pub(crate) fn select_source_line(
    cx: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    start: (usize, usize),
    end: (usize, usize),
) {
    app.update_in(cx, |app, _, cx| {
        let editor = app.editor.as_mut().expect("an open source file");
        let _ = editor.set_selection(TextRange {
            start: Position {
                line: start.0,
                column: start.1,
            },
            end: Position {
                line: end.0,
                column: end.1,
            },
        });
        cx.notify();
    });
    cx.run_until_parked();
}
