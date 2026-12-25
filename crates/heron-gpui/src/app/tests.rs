use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{size, Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};
use heron_app::{
    clean_markdown, code_language_label, code_symbol_kind_label, AlgorithmStatusFilter,
    CodeSymbolKind, CodeSymbolLanguage, ExperimentArtifactView, ExperimentMetricView,
    ExperimentRunView, ModuleStatus, Outline, OutlineSymbol, DRAFT_CONFLICT_MESSAGE,
    DRAFT_EXISTS_MESSAGE, INVALID_DRAFT_TITLE_MESSAGE,
};
use heron_domain::links::{CodeBlock, Evidence, LinksFile, PageArea, RegionKind, Role, LINKS_PATH};
use heron_domain::links_yaml;
use heron_exec::EnvironmentState;
use heron_markdown::BlockKind;
use tempfile::{tempdir, TempDir};

use super::algorithms::{CandidateLookupResult, CandidateSource};
use super::code_outline::OutlineProvider;
use super::*;

mod tab_navigation;

pub(super) struct Fixture {
    _temp: TempDir,
    pub(super) project: PathBuf,
    pub(super) data: PathBuf,
}

pub(super) fn legacy_contract_file() -> LinksFile {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../frontend/src/lib/__tests__/fixtures/theory-links.contract.json");
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    serde_json::from_value(value["file"].clone()).unwrap()
}

pub(super) fn setup_project() -> Fixture {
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

pub(super) fn setup_pdf_project(with_area: bool) -> Fixture {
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

fn pump_until(
    cx: &mut TestAppContext,
    app: &Entity<HeronApp>,
    predicate: impl Fn(&HeronApp) -> bool,
) {
    for _ in 0..200 {
        cx.run_until_parked();
        if app.read_with(cx, |app, _| predicate(app)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("timed out waiting for PDF background work");
}

#[track_caller]
pub(super) fn pump_visual_until(
    cx: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    predicate: impl Fn(&HeronApp) -> bool,
) {
    for _ in 0..200 {
        cx.run_until_parked();
        if app.read_with(&*cx, |app, _| predicate(app)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("timed out waiting for background search");
}

#[gpui::test]
fn pdf_area_navigation_highlights_and_bounds_page_cache(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(true);
    let app = cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));
    app.update(cx, |app, cx| app.open_document("papers/fixture.pdf", cx));
    pump_until(cx, &app, |app| {
        app.document.as_ref().is_some_and(|document| {
            document
                .pdf
                .as_ref()
                .is_some_and(|pdf| pdf.pages.contains_key(&0))
        })
    });
    app.read_with(cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        let pdf = document.pdf.as_ref().unwrap();
        assert!(document.bytes > 1_000_000);
        assert!(pdf.document.page_count() >= 7);
        assert_eq!(pdf.current_page, 0);
        assert_eq!(pdf.highlights.len(), 1);
        assert_eq!(pdf.highlights[0].x, 0.1);
        assert!(pdf.pages.len() <= PDF_CACHE_LIMIT);
        assert!(pdf.rendering.is_none());
    });

    for page in 1..=3 {
        app.update(cx, |app, cx| app.next_pdf_page(cx));
        pump_until(cx, &app, |app| {
            app.document.as_ref().is_some_and(|document| {
                document
                    .pdf
                    .as_ref()
                    .is_some_and(|pdf| pdf.current_page == page && pdf.pages.contains_key(&page))
            })
        });
    }
    app.read_with(cx, |app, _| {
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        assert_eq!(pdf.current_page, 3);
        assert!(pdf.highlights.is_empty());
        assert_eq!(pdf.pages.len(), PDF_CACHE_LIMIT);
        assert!(!pdf.pages.contains_key(&0));
    });

    app.update(cx, |app, cx| app.select_region("reg_noise", cx));
    pump_until(cx, &app, |app| {
        app.document.as_ref().is_some_and(|document| {
            document.pdf.as_ref().is_some_and(|pdf| {
                pdf.current_page == 0 && pdf.pages.contains_key(&0) && !pdf.highlights.is_empty()
            })
        })
    });
    app.read_with(cx, |app, _| {
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        assert_eq!(pdf.current_page, 0);
        assert_eq!(pdf.highlights.len(), 1);
        assert!(pdf.pages.len() <= PDF_CACHE_LIMIT);
    });

    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn pdf_quote_locating_uses_background_page_text(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(false);
    let app = cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));
    app.update(cx, |app, cx| app.open_document("papers/fixture.pdf", cx));
    pump_until(cx, &app, |app| {
        app.document.as_ref().is_some_and(|document| {
            document.pdf.as_ref().is_some_and(|pdf| {
                pdf.pages.contains_key(&0) && !pdf.highlight_loading && pdf.texts.contains_key(&0)
            })
        })
    });
    app.read_with(cx, |app, _| {
        let pdf = app.document.as_ref().unwrap().pdf.as_ref().unwrap();
        assert_eq!(pdf.current_page, 0);
        assert!(!pdf.highlights.is_empty());
        assert!(pdf.highlight_error.is_none());
        assert!(pdf.texts.len() <= PDF_CACHE_LIMIT);
        assert!(pdf
            .highlights
            .iter()
            .all(|rect| rect.x >= 0. && rect.y >= 0. && rect.right() <= 1. && rect.bottom() <= 1.));
    });

    app.update(cx, |app, cx| app.open_document("theory/ddpm.md", cx));
    cx.run_until_parked();
    app.read_with(cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert!(!document.is_pdf);
        assert!(document.pdf.is_none());
        assert_eq!(document.path, "theory/ddpm.md");
    });

    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn project_picker_switches_projects_and_restores_locks(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let second_project = fixture.project.parent().unwrap().join("second-project");
    fs::create_dir_all(second_project.join("theory")).unwrap();
    fs::write(second_project.join("theory/other.md"), "# Second\n").unwrap();
    let second_root = fs::canonicalize(&second_project).unwrap();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, cx) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    cx.run_until_parked();

    click(cx, "btn-open-project");
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(!options.files);
        assert!(options.directories);
        assert!(!options.multiple);
        None
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(!app.project_prompt_open);
        assert_eq!(
            app.session.as_ref().unwrap().root(),
            fs::canonicalize(&fixture.project).unwrap()
        );
        assert!(app.status.message.contains("已取消选择项目目录"));
    });
    app.update(cx, |app, cx| {
        app.open_document("src/train.py", cx);
        app.go_to_document_line(4, cx);
    });

    click(cx, "btn-open-project");
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response({
        let second_project = second_project.clone();
        move |_| Some(vec![second_project])
    });
    pump_until(cx, &app, |app| {
        app.session
            .as_ref()
            .is_some_and(|session| session.root() == second_root)
    });
    app.read_with(&*cx, |app, _| {
        assert!(!app.project_prompt_open);
        assert_eq!(
            app.document.as_ref().map(|document| document.path.as_str()),
            Some("theory/other.md")
        );
        assert!(app.status.message.contains("已打开 second-project"));
    });
    assert!(!fixture.project.join(".heron.lock").exists());
    assert!(second_project.join(".heron.lock").exists());

    click(cx, "btn-open-project");
    cx.simulate_path_prompt_response({
        let project = fixture.project.clone();
        move |_| Some(vec![project])
    });
    pump_until(cx, &app, |app| {
        app.document
            .as_ref()
            .is_some_and(|document| document.path == "src/train.py")
    });
    app.read_with(&*cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert_eq!(document.path, "src/train.py");
        assert_eq!(document.line, 4);
        assert_eq!(
            app.session.as_ref().unwrap().root(),
            fs::canonicalize(&fixture.project).unwrap()
        );
    });
    assert!(fixture.project.join(".heron.lock").exists());
    assert!(!second_project.join(".heron.lock").exists());
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
    assert!(!fixture.project.join(".heron.lock").exists());
}

#[gpui::test]
fn project_picker_lock_failure_preserves_current_project(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let second_project = fixture.project.parent().unwrap().join("locked-project");
    fs::create_dir_all(second_project.join("theory")).unwrap();
    fs::write(second_project.join("theory/locked.md"), "# Locked\n").unwrap();
    let mut competing = open_project(&second_project, &fixture.data).unwrap();
    let first_root = fs::canonicalize(&fixture.project).unwrap();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, cx) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    cx.run_until_parked();

    click(cx, "btn-open-project");
    cx.simulate_path_prompt_response({
        let second_project = second_project.clone();
        move |_| Some(vec![second_project])
    });
    pump_until(cx, &app, |app| app.open_error.is_some());
    app.read_with(&*cx, |app, _| {
        assert!(!app.project_prompt_open);
        assert_eq!(app.session.as_ref().unwrap().root(), first_root);
        assert_eq!(
            app.document.as_ref().map(|document| document.path.as_str()),
            Some("theory/ddpm.md")
        );
        assert!(app.status.message.contains("项目已被锁定"));
    });
    assert!(fixture.project.join(".heron.lock").exists());
    assert!(second_project.join(".heron.lock").exists());
    competing.close().unwrap();
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn project_selection_highlight_and_source_excerpt(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let app = cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));

    pump_until(cx, &app, |app| app.tree.index_of("theory").is_some());
    app.read_with(cx, |app, _| {
        assert!(app.open_error.is_none());
        assert_eq!(app.selected_region.as_deref(), Some("reg_noise"));
        assert_eq!(app.highlight, Some((3, 3)));
        assert!(app.tree.index_of("theory").is_some());
        assert_eq!(
            app.document.as_ref().map(|document| document.path.as_str()),
            Some("theory/ddpm.md")
        );
        assert!(fixture.project.join(".heron.lock").exists());
    });

    app.update(cx, |app, cx| {
        app.select_link("lnk_noise", cx);
        cx.notify();
    });
    app.read_with(cx, |app, _| {
        assert_eq!(app.selected_region.as_deref(), Some("reg_noise"));
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        let excerpt = app.excerpt.as_ref().unwrap();
        assert_eq!(excerpt.path, "src/train.py");
        assert_eq!((excerpt.start, excerpt.end), (10, 10));
        assert!(excerpt
            .lines
            .iter()
            .any(|(line, text)| *line == 10 && text.contains("model(x, t)")));
    });

    app.update(cx, |app, cx| {
        app.select_region("reg_noise", cx);
        cx.notify();
    });
    app.read_with(cx, |app, _| {
        assert_eq!(app.selected_link, None);
        assert_eq!(app.highlight, Some((3, 3)));
        assert!(app.excerpt.is_some());
    });

    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
    assert!(!fixture.project.join(".heron.lock").exists());
}

#[gpui::test]
fn disconnect_delete_undo_and_redo_keep_registry_consistent(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let app = cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));

    app.update(cx, |app, cx| {
        app.select_link("lnk_noise", cx);
        app.disconnect_link_action("lnk_noise".to_string(), cx);
    });
    app.read_with(cx, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert!(file.links.is_empty());
        assert_eq!(file.evidence[0].link_id, None);
        assert_eq!(app.selected_link, None);
        assert!(app.status.message.contains("已断开关联"));
    });

    app.update(cx, |app, cx| app.undo_action(cx));
    app.read_with(cx, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(file.links.len(), 1);
        assert_eq!(file.evidence[0].link_id.as_deref(), Some("lnk_noise"));
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert_eq!(app.selected_region.as_deref(), Some("reg_noise"));
    });
    app.update(cx, |app, cx| app.redo_action(cx));
    app.read_with(cx, |app, _| {
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .links
            .is_empty());
        assert!(app.selected_link.is_none());
    });
    app.update(cx, |app, cx| app.undo_action(cx));

    app.update(cx, |app, cx| {
        app.select_region("reg_noise", cx);
        app.delete_region_action(cx);
    });
    app.read_with(cx, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert!(file.regions.is_empty());
        assert_eq!(file.links[0].region_id, None);
        assert_eq!(app.selected_region, None);
        assert!(app.status.message.contains("已删除区域"));
    });

    app.update(cx, |app, cx| app.undo_action(cx));
    app.read_with(cx, |app, _| {
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(file.regions.len(), 1);
        assert_eq!(file.links[0].region_id.as_deref(), Some("reg_noise"));
        assert_eq!(app.selected_region.as_deref(), Some("reg_noise"));
        assert!(app.selected_link.is_none());
    });
    app.update(cx, |app, cx| app.redo_action(cx));
    app.read_with(cx, |app, _| {
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .regions
            .is_empty());
        assert!(app.selected_region.is_none());
        assert!(app.selected_link.is_none());
    });
    app.update(cx, |app, cx| app.undo_action(cx));
    app.read_with(cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions.len(),
            1
        );
        assert!(app.status.message.contains("已撤销"));
    });

    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn external_yaml_conflict_is_visible_then_import_allows_export(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let app = cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));
    let mut external = legacy_contract_file();
    external.regions[0].label = "外部程序修改".to_string();
    let external_yaml = links_yaml(&external).unwrap();
    fs::write(fixture.project.join(LINKS_PATH), &external_yaml).unwrap();

    app.update(cx, |app, cx| app.export_action(cx));
    app.read_with(cx, |app, _| {
        assert!(app.status.tone == Tone::Error);
        assert!(app.status.message.contains("changed outside Heron"));
    });
    assert_eq!(
        fs::read_to_string(fixture.project.join(LINKS_PATH)).unwrap(),
        external_yaml
    );

    app.update(cx, |app, cx| app.import_action(cx));
    app.read_with(cx, |app, _| {
        assert!(app.status.tone == Tone::Success);
        assert!(app.status.message.contains("已从 theory/links.yaml 导入"));
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions[0].label,
            "外部程序修改"
        );
    });

    app.update(cx, |app, cx| app.export_action(cx));
    app.read_with(cx, |app, _| {
        assert!(app.status.tone == Tone::Success);
        assert!(app.status.message.contains("已导出 theory/links.yaml"));
    });
    assert!(fs::read_to_string(fixture.project.join(LINKS_PATH))
        .unwrap()
        .contains("外部程序修改"));

    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn visual_click_flow_and_both_window_sizes(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, cx) = cx.add_window_view(move |_, cx| HeronApp::new(Some(project), data, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    assert_layout(cx, 1440., 900.);

    click(cx, "link-lnk_noise");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
    });

    click(cx, "link-disconnect-lnk_noise");
    app.read_with(&*cx, |app, _| {
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .links
            .is_empty());
        assert_eq!(app.selected_link, None);
    });

    click(cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 1);
    });

    click(cx, "region-delete");
    app.read_with(&*cx, |app, _| {
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .regions
            .is_empty());
    });

    click(cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions.len(),
            1
        );
    });

    click(cx, "region-reg_noise");
    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    assert_layout(cx, 960., 640.);
    click(cx, "region-edit");
    let root = cx.debug_bounds("heron-root").expect("root bounds");
    for selector in [
        "region-edit-label",
        "region-edit-summary",
        "region-edit-save",
        "region-edit-cancel",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector} at 960x640"));
        assert!(bounds.size.width > px(0.), "{selector} has zero width");
        assert!(bounds.size.height > px(0.), "{selector} has zero height");
        assert!(bounds.origin.y >= root.origin.y, "{selector} escapes top");
        assert!(
            bounds.bottom() <= root.bottom(),
            "{selector} escapes bottom"
        );
    }
    click(cx, "region-edit-cancel");

    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
    assert!(!fixture.project.join(".heron.lock").exists());
}

#[gpui::test]
fn reading_position_and_selection_resume_across_restart_without_registry_writes(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let revision_before = {
        let app =
            cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));
        app.update(cx, |app, cx| {
            app.go_to_document_line(3, cx);
            app.select_link("lnk_noise", cx);
        });
        let revision = app.read_with(cx, |app, _| {
            let document = app.document.as_ref().unwrap();
            assert_eq!(document.path, "theory/ddpm.md");
            assert_eq!(document.line, 3);
            assert_eq!(app.selected_region.as_deref(), Some("reg_noise"));
            assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
            app.session.as_ref().unwrap().state().registry_revision
        });
        app.update(cx, |app, _| {
            app.session.take().unwrap().close().unwrap();
        });
        revision
    };

    let reopened =
        cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));
    reopened.read_with(cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert_eq!(document.path, "theory/ddpm.md");
        assert_eq!(document.line, 3);
        assert_eq!(app.selected_region.as_deref(), Some("reg_noise"));
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert_eq!(app.highlight, Some((3, 3)));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    reopened.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn quick_open_content_search_and_stale_results(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let app = cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));
    app.update(cx, |app, cx| {
        app.open_search(SearchMode::QuickOpen);
        app.set_search_query("train".to_string(), cx);
    });
    pump_until(cx, &app, |app| {
        app.search_open && !app.search_loading && !app.search_results.is_empty()
    });
    app.update(cx, |app, cx| app.activate_search_selected(None, cx));
    app.read_with(cx, |app, _| {
        assert!(!app.search_open);
        assert_eq!(
            app.document.as_ref().map(|document| document.path.as_str()),
            Some("src/train.py")
        );
    });

    app.update(cx, |app, cx| {
        app.open_search(SearchMode::Content);
        app.set_search_query("predict".to_string(), cx);
        app.set_search_query("predict noise".to_string(), cx);
    });
    pump_until(cx, &app, |app| {
        app.search_open && !app.search_loading && !app.search_results.is_empty()
    });
    let content_index = app.read_with(cx, |app, _| {
        assert!(app.search_results.iter().all(|result| match result {
            SearchResult::Content(hit) => {
                hit.path == "theory/ddpm.md" && hit.line == 3 && hit.text.contains("predict noise")
            }
            _ => false,
        }));
        app.search_results
            .iter()
            .position(|result| matches!(result, SearchResult::Content(_)))
            .expect("content result missing")
    });
    app.update(cx, |app, cx| {
        app.search_selected = content_index;
        app.activate_search_selected(None, cx);
    });
    app.read_with(cx, |app, _| {
        assert!(!app.search_open);
        let document = app.document.as_ref().unwrap();
        assert_eq!(document.path, "theory/ddpm.md");
        assert_eq!(document.line, 3);
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 1);
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn symbol_search_ctrl_t_only_searches_current_file(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::write(
        fixture.project.join("src/model.py"),
        "class Model:\n    def forward(self, x):\n        return x\n",
    )
    .unwrap();
    fs::write(
        fixture.project.join("src/kernel.cu"),
        concat!(
            "struct Kernel {\n",
            "    void launch(float *x) {\n",
            "        x[0] = 1.0f;\n",
            "    }\n",
            "};\n\n",
            "__global__ void softmax_kernel(float *x) {\n",
            "    x[0] = 0.0f;\n",
            "}\n",
        ),
    )
    .unwrap();
    let model_before = fs::read(fixture.project.join("src/model.py")).unwrap();
    let kernel_before = fs::read(fixture.project.join("src/kernel.cu")).unwrap();
    let links_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();

    app.update(cx, |app, cx| app.open_document("src/model.py", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.error.is_some() && !app.code_outline.loading
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.code_outline.provider(), OutlineProvider::Unavailable);
        assert_eq!(
            app.code_outline.provider_text(),
            "本地解析 · 未找到 codebase-memory-mcp"
        );
        let report = app
            .code_outline
            .effective_report()
            .expect("local outline for Python");
        let symbols: Vec<_> = report
            .symbols
            .iter()
            .map(|symbol| (symbol.name.as_str(), symbol.line, symbol.depth))
            .collect();
        assert_eq!(symbols, vec![("Model", 1, 0), ("forward", 2, 1)]);
    });
    click(cx, "btn-sidebar-outline");
    assert!(cx.debug_bounds("outline-panel").is_some());
    assert!(cx.debug_bounds("outline-row-0").is_some());
    assert!(cx.debug_bounds("outline-row-1").is_some());

    cx.simulate_keystrokes("ctrl-t");
    app.read_with(&*cx, |app, _| {
        assert!(app.search_open);
        assert_eq!(app.search_mode, SearchMode::Symbols);
        assert_eq!(app.search_results.len(), 2);
        assert!(app.search_results.iter().all(|result| matches!(
            result,
            SearchResult::Symbol(hit) if hit.path == "src/model.py"
        )));
    });
    for selector in [
        "search-mode-open",
        "search-mode-content",
        "search-mode-symbols",
    ] {
        assert!(
            cx.debug_bounds(selector).is_some(),
            "missing search mode {selector}"
        );
    }

    app.update(cx, |app, cx| {
        app.set_search_query("forward".to_string(), cx);
    });
    pump_visual_until(cx, &app, |app| {
        !app.search_loading
            && app.search_results.len() == 1
            && app.search_results.iter().any(|result| {
                matches!(
                    result,
                    SearchResult::Symbol(hit)
                        if hit.qualified_name == "Model.forward"
                            && hit.path == "src/model.py"
                            && hit.line == 2
                            && hit.language == "Python"
                )
            })
    });
    click(cx, "search-result-0");
    app.read_with(&*cx, |app, _| {
        assert!(!app.search_open);
        let document = app.document.as_ref().unwrap();
        assert_eq!(document.path, "src/model.py");
        assert_eq!(document.line, 2);
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 1);
        assert_eq!(
            app.code_outline.active_symbol_id(2),
            Some("2:method:forward")
        );
    });

    app.update(cx, |app, cx| app.open_document("src/kernel.cu", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.error.is_some() && !app.code_outline.loading
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.code_outline.provider(), OutlineProvider::Unavailable);
        assert_eq!(
            app.code_outline.provider_text(),
            "本地解析 · 未找到 codebase-memory-mcp"
        );
        assert!(app
            .code_outline
            .effective_report()
            .is_some_and(|report| report.symbols.is_empty()));
        assert_eq!(
            app.code_outline
                .local_report
                .as_ref()
                .map(|report| report.language),
            Some(CodeSymbolLanguage::Plain)
        );
        assert_eq!(
            app.document.as_ref().map(|document| document.path.as_str()),
            Some("src/kernel.cu")
        );
    });
    assert!(cx.debug_bounds("outline-empty").is_some());
    cx.simulate_keystrokes("ctrl-t");
    app.read_with(&*cx, |app, _| {
        assert!(app.search_open);
        assert_eq!(app.search_mode, SearchMode::Symbols);
        assert!(app.search_results.is_empty());
        assert!(app.search_error.is_none());
    });
    assert!(cx.debug_bounds("search-empty").is_some());
    cx.simulate_keystrokes("escape");

    assert_eq!(
        fs::read(fixture.project.join("src/model.py")).unwrap(),
        model_before
    );
    assert_eq!(
        fs::read(fixture.project.join("src/kernel.cu")).unwrap(),
        kernel_before
    );
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        links_before
    );
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn code_outline_uses_memory_mcp_for_nested_cuda_symbols_and_jumps(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::write(
        fixture.project.join("src/kernel.cu"),
        concat!(
            "struct Kernel {\n",
            "    void launch(float *x) {\n",
            "        x[0] = 1.0f;\n",
            "    }\n",
            "};\n\n",
            "__global__ void softmax_kernel(float *x) {\n",
            "    x[0] = 0.0f;\n",
            "}\n",
        ),
    )
    .unwrap();
    fs::write(
        fixture.project.join("src/model.py"),
        "class Model:\n    def forward(self, x):\n        return x\n",
    )
    .unwrap();
    let Some((memory, log)) = code_memory_fixture(fixture._temp.path(), &[]) else {
        eprintln!("skipping GPUI code-memory outline test: node is required");
        return;
    };
    let (app, cx) = open_code_memory_window(cx, &fixture, memory);
    app.update(cx, |app, cx| app.open_document("src/kernel.cu", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.memory_report.is_some() && !app.code_outline.loading
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.code_outline.provider(), OutlineProvider::Memory);
        assert_eq!(
            app.code_outline.provider_text(),
            "结构来自 codebase-memory-mcp"
        );
        let report = app
            .code_outline
            .effective_report()
            .expect("remote CUDA outline");
        assert_eq!(report.language, CodeSymbolLanguage::Plain);
        assert_eq!(
            code_language_label("src/kernel.cu", report.language),
            "CUDA"
        );
        let symbols: Vec<_> = report
            .symbols
            .iter()
            .map(|symbol| {
                (
                    symbol.name.as_str(),
                    symbol.kind,
                    symbol.line,
                    symbol.end_line,
                    symbol.depth,
                    symbol.parent.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            symbols,
            vec![
                ("Kernel", CodeSymbolKind::Struct, 1, 5, 0, None),
                ("launch", CodeSymbolKind::Method, 2, 4, 1, Some("Kernel")),
                ("softmax_kernel", CodeSymbolKind::Function, 7, 9, 0, None),
            ]
        );
        assert!(report.symbols[0].detail.contains("struct Kernel"));
    });
    click(cx, "btn-sidebar-outline");
    for selector in ["outline-row-0", "outline-row-1", "outline-row-2"] {
        assert!(
            cx.debug_bounds(selector).is_some(),
            "missing outline row {selector}"
        );
    }
    click(cx, "outline-row-1");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().line, 2);
        assert_eq!(
            app.code_outline.active_symbol_id(2),
            Some("2:method:launch")
        );
    });

    click(cx, "outline-filter");
    cx.simulate_input("softmax");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.code_outline.filter, "softmax");
        let visible: Vec<_> = app
            .code_outline
            .visible_symbols
            .iter()
            .map(|symbol| symbol.name.as_str())
            .collect();
        assert_eq!(visible, vec!["softmax_kernel"]);
    });
    click(cx, "outline-row-0");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().line, 7);
        assert_eq!(
            app.code_outline.active_symbol_id(7),
            Some("7:function:softmax_kernel")
        );
    });
    click(cx, "outline-filter");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_keystrokes("backspace");
    cx.simulate_keystrokes("escape");
    app.read_with(&*cx, |app, _| {
        assert!(app.code_outline.filter.is_empty());
        assert_eq!(app.code_outline.visible_symbols.len(), 3);
    });

    cx.simulate_keystrokes("ctrl-t");
    app.read_with(&*cx, |app, _| {
        assert!(app.search_open);
        assert_eq!(app.search_mode, SearchMode::Symbols);
        assert_eq!(app.search_results.len(), 3);
        assert!(app.search_results.iter().all(|result| matches!(
            result,
            SearchResult::Symbol(hit) if hit.path == "src/kernel.cu" && hit.language == "CUDA"
        )));
    });
    app.update(cx, |app, cx| {
        app.set_search_query("launch".to_string(), cx);
    });
    pump_visual_until(cx, &app, |app| {
        app.search_results.len() == 1
            && app.search_results.iter().all(|result| {
                matches!(
                    result,
                    SearchResult::Symbol(hit)
                        if hit.qualified_name == "Kernel.launch"
                            && hit.line == 2
                            && hit.kind == CodeSymbolKind::Method
                            && code_symbol_kind_label(hit.kind) == "方法"
                )
            })
    });
    click(cx, "search-result-0");
    app.read_with(&*cx, |app, _| {
        assert!(!app.search_open);
        assert_eq!(app.document.as_ref().unwrap().line, 2);
    });

    let entries = read_code_memory_log(&log);
    assert!(entries.iter().any(|entry| {
        entry["event"] == "tool"
            && entry["name"] == "check_index_coverage"
            && entry["paths"] == serde_json::json!(["src/kernel.cu"])
    }));
    assert!(entries.iter().any(|entry| {
        entry["event"] == "tool"
            && entry["name"] == "get_file_outline"
            && entry["file_path"] == "src/kernel.cu"
    }));

    app.update(cx, |app, cx| app.open_document("src/model.py", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.source_path.as_deref() == Some("src/model.py")
            && app.code_outline.memory_report.is_some()
            && !app.code_outline.loading
    });
    app.read_with(&*cx, |app, _| {
        let names: Vec<_> = app
            .code_outline
            .visible_symbols
            .iter()
            .map(|symbol| symbol.name.as_str())
            .collect();
        assert_eq!(names, vec!["Model", "forward"]);
        assert!(app
            .code_outline
            .visible_symbols
            .iter()
            .all(|symbol| symbol.name != "softmax_kernel"));
    });
    close_code_memory_app(cx, &app, &log);
}

#[gpui::test]
fn code_outline_empty_remote_falls_back_only_for_local_or_unsupported_files(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    fs::write(
        fixture.project.join("src/model.py"),
        "class Model:\n    def forward(self, x):\n        return x\n",
    )
    .unwrap();
    fs::write(
        fixture.project.join("src/kernel.cu"),
        "__global__ void softmax_kernel(float *x) {\n    x[0] = 0.0f;\n}\n",
    )
    .unwrap();
    fs::write(fixture.project.join("src/notes.txt"), "notes\n").unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();

    app.update(cx, |app, cx| app.open_document("src/model.py", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.error.is_some() && !app.code_outline.loading
    });
    let (generation, request) = app.read_with(&*cx, |app, _| {
        (app.code_outline.generation, app.code_outline.request)
    });
    app.update(cx, |app, _| {
        assert!(app.apply_code_outline_result(
            generation,
            request,
            "src/model.py",
            Ok(Outline::default())
        ));
    });
    app.read_with(&*cx, |app, _| {
        assert!(app.code_outline.memory_report.is_none());
        assert_eq!(app.code_outline.provider(), OutlineProvider::Local);
        assert_eq!(app.code_outline.provider_text(), "本地解析");
        let names: Vec<_> = app
            .code_outline
            .visible_symbols
            .iter()
            .map(|symbol| symbol.name.as_str())
            .collect();
        assert_eq!(names, vec!["Model", "forward"]);
    });

    app.update(cx, |app, cx| app.open_document("src/kernel.cu", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.error.is_some() && !app.code_outline.loading
    });
    let (generation, request) = app.read_with(&*cx, |app, _| {
        (app.code_outline.generation, app.code_outline.request)
    });
    app.update(cx, |app, _| {
        assert!(app.apply_code_outline_result(
            generation,
            request,
            "src/kernel.cu",
            Ok(Outline::default())
        ));
    });
    app.read_with(&*cx, |app, _| {
        assert!(app.code_outline.memory_report.is_some());
        assert!(app.code_outline.visible_symbols.is_empty());
        assert_eq!(app.code_outline.provider(), OutlineProvider::Memory);
    });

    app.update(cx, |app, cx| app.open_document("src/notes.txt", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.error.is_some() && !app.code_outline.loading
    });
    let (generation, request) = app.read_with(&*cx, |app, _| {
        (app.code_outline.generation, app.code_outline.request)
    });
    app.update(cx, |app, _| {
        assert!(app.apply_code_outline_result(
            generation,
            request,
            "src/notes.txt",
            Ok(Outline::default())
        ));
        assert!(app.apply_code_outline_result(
            generation,
            request,
            "src/notes.txt",
            Err("codebase-memory-mcp 建立索引失败".to_string())
        ));
    });
    app.read_with(&*cx, |app, _| {
        assert!(app.code_outline.memory_report.is_none());
        assert_eq!(app.code_outline.provider(), OutlineProvider::Error);
        assert_eq!(
            app.code_outline.provider_text(),
            "本地解析 · codebase-memory-mcp 暂不可用"
        );
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn code_outline_unsaved_edit_uses_local_symbols_and_save_refreshes_remote(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::write(
        fixture.project.join("src/model.py"),
        "class Model:\n    def forward(self, x):\n        return x\n",
    )
    .unwrap();
    let Some((memory, log)) = code_memory_fixture(fixture._temp.path(), &[]) else {
        eprintln!("skipping GPUI code-memory draft outline test: node is required");
        return;
    };
    let (app, cx) = open_code_memory_window(cx, &fixture, memory);
    app.update(cx, |app, cx| app.open_document("src/model.py", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.memory_report.is_some() && !app.code_outline.loading
    });
    click(cx, "btn-sidebar-outline");
    click(cx, "btn-edit");
    clear_code_memory_log(&log);
    let insert_at = app.read_with(&*cx, |app, _| {
        app.editor.as_ref().expect("editor").len_utf16()
    });
    app.update_in(cx, |app, window, cx| {
        app.replace_editor_utf16(
            insert_at..insert_at,
            "\ndef draft_helper():\n    return 1\n",
            window,
            cx,
        );
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(app.editor.as_ref().unwrap().dirty());
        assert!(app.code_outline.dirty);
        assert!(app.code_outline.memory_report.is_none());
        assert_eq!(app.code_outline.provider(), OutlineProvider::Local);
        assert_eq!(app.code_outline.provider_text(), "本地解析");
        let names: Vec<_> = app
            .code_outline
            .visible_symbols
            .iter()
            .map(|symbol| symbol.name.as_str())
            .collect();
        assert_eq!(names, vec!["Model", "forward", "draft_helper"]);
    });
    assert!(cx.debug_bounds("outline-row-2").is_some());
    std::thread::sleep(Duration::from_millis(150));
    cx.run_until_parked();
    assert!(!read_code_memory_log(&log)
        .iter()
        .any(|entry| { entry["event"] == "tool" && entry["name"] == "get_file_outline" }));

    cx.simulate_keystrokes("ctrl-t");
    app.read_with(&*cx, |app, _| {
        assert!(app.search_open);
        assert_eq!(app.search_mode, SearchMode::Symbols);
        assert!(app.search_results.iter().any(|result| matches!(
            result,
            SearchResult::Symbol(hit) if hit.qualified_name == "draft_helper"
        )));
    });
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("ctrl-s");
    wait_code_memory_log(&log, |entries| {
        entries.iter().any(|entry| {
            entry["event"] == "tool"
                && entry["name"] == "get_file_outline"
                && entry["file_path"] == "src/model.py"
        })
    });
    pump_visual_until(cx, &app, |app| {
        app.code_outline.memory_report.is_some() && !app.code_outline.loading
    });
    app.read_with(&*cx, |app, _| {
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert!(!app.code_outline.dirty);
        assert_eq!(app.code_outline.provider(), OutlineProvider::Memory);
        assert_eq!(
            app.code_outline.provider_text(),
            "结构来自 codebase-memory-mcp"
        );
        let names: Vec<_> = app
            .code_outline
            .visible_symbols
            .iter()
            .map(|symbol| symbol.name.as_str())
            .collect();
        assert_eq!(names, vec!["Model", "forward"]);
    });
    assert!(fs::read_to_string(fixture.project.join("src/model.py"))
        .unwrap()
        .contains("def draft_helper"));
    close_code_memory_app(cx, &app, &log);
}

#[gpui::test]
fn code_outline_rejects_stale_result_tickets_and_dirty_state(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::write(
        fixture.project.join("src/model.py"),
        "class Model:\n    def forward(self, x):\n        return x\n",
    )
    .unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    app.update(cx, |app, cx| app.open_document("src/model.py", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.error.is_some() && !app.code_outline.loading
    });
    let (generation, request) = app.read_with(&*cx, |app, _| {
        (app.code_outline.generation, app.code_outline.request)
    });
    let stale = Outline {
        symbols: vec![OutlineSymbol {
            name: "remote_only".to_string(),
            kind: "function".to_string(),
            line: 1,
            end_line: 1,
            depth: 0,
            parent: None,
        }],
        truncated: false,
    };
    app.update(cx, |app, _| {
        assert!(!app.apply_code_outline_result(
            generation.wrapping_sub(1),
            request,
            "src/model.py",
            Ok(stale.clone())
        ));
        assert!(!app.apply_code_outline_result(
            generation,
            request.wrapping_add(1),
            "src/model.py",
            Ok(stale.clone())
        ));
        assert!(!app.apply_code_outline_result(
            generation,
            request,
            "src/other.py",
            Ok(stale.clone())
        ));
        app.code_outline.dirty = true;
        assert!(!app.apply_code_outline_result(
            generation,
            request,
            "src/model.py",
            Ok(stale.clone())
        ));
        app.code_outline.dirty = false;
        app.code_outline.stale = true;
        assert!(!app.apply_code_outline_result(
            generation,
            request,
            "src/model.py",
            Ok(stale.clone())
        ));
        app.code_outline.stale = false;
        assert!(app.code_outline.memory_report.is_none());
        assert_eq!(app.code_outline.provider(), OutlineProvider::Unavailable);
        assert!(app.apply_code_outline_result(generation, request, "src/model.py", Ok(stale)));
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.code_outline.provider(), OutlineProvider::Memory);
        assert!(app.code_outline.error.is_none());
        let names: Vec<_> = app
            .code_outline
            .visible_symbols
            .iter()
            .map(|symbol| symbol.name.as_str())
            .collect();
        assert_eq!(names, vec!["remote_only"]);
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn code_outline_ignores_late_response_after_file_switch_and_project_reset(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::write(
        fixture.project.join("src/model.py"),
        "class Model:\n    def forward(self, x):\n        return x\n",
    )
    .unwrap();
    fs::write(
        fixture.project.join("src/other.py"),
        "class Other:\n    pass\n",
    )
    .unwrap();
    let Some((memory, log)) = code_memory_fixture(
        fixture._temp.path(),
        &[("HERON_GPUI_MCP_OUTLINE_DELAY_MS", "250")],
    ) else {
        eprintln!("skipping GPUI code-memory outline race test: node is required");
        return;
    };
    let (app, cx) = open_code_memory_window(cx, &fixture, memory);
    app.update(cx, |app, cx| {
        app.open_document("src/model.py", cx);
        app.open_document("src/other.py", cx);
    });
    pump_visual_until(cx, &app, |app| {
        app.code_outline.source_path.as_deref() == Some("src/other.py")
            && app.code_outline.memory_report.is_some()
            && !app.code_outline.loading
    });
    app.read_with(&*cx, |app, _| {
        let names: Vec<_> = app
            .code_outline
            .visible_symbols
            .iter()
            .map(|symbol| symbol.name.as_str())
            .collect();
        assert_eq!(names, vec!["Other"]);
    });

    clear_code_memory_log(&log);
    app.update(cx, |app, cx| app.open_document("src/model.py", cx));
    cx.run_until_parked();
    wait_code_memory_log(&log, |entries| {
        entries.iter().any(|entry| {
            entry["event"] == "tool"
                && entry["name"] == "get_file_outline"
                && entry["file_path"] == "src/model.py"
        })
    });
    app.update(cx, |app, _| app.reset_algorithms_for_project());
    app.read_with(&*cx, |app, _| {
        assert!(app.code_outline.source_path.is_none());
        assert!(app.code_outline.memory_report.is_none());
        assert!(app.code_outline.visible_symbols.is_empty());
        assert_eq!(app.code_outline.provider(), OutlineProvider::Local);
    });
    let stopped = wait_code_memory_log(&log, |entries| {
        entries.iter().any(|entry| entry["event"] == "exit")
    });
    assert!(!stopped.iter().any(|entry| entry["event"] == "start"));
    std::thread::sleep(Duration::from_millis(350));
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(app.code_outline.source_path.is_none());
        assert!(app.code_outline.memory_report.is_none());
        assert!(app.code_outline.visible_symbols.is_empty());
        assert_eq!(app.code_outline.provider(), OutlineProvider::Local);
    });
    app.update(cx, |app, _| {
        if let Some(mut session) = app.session.take() {
            session.close().expect("close outline session");
        }
    });
}

#[gpui::test]
fn code_outline_sidebar_fits_desktop_and_compact_layouts(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::write(
        fixture.project.join("src/kernel.cu"),
        concat!(
            "struct Kernel {\n",
            "    void launch(float *x) {\n",
            "        x[0] = 1.0f;\n",
            "    }\n",
            "};\n\n",
            "__global__ void softmax_kernel(float *x) {\n",
            "    x[0] = 0.0f;\n",
            "}\n",
        ),
    )
    .unwrap();
    let Some((memory, log)) = code_memory_fixture(fixture._temp.path(), &[]) else {
        eprintln!("skipping GPUI code-memory outline layout test: node is required");
        return;
    };
    let (app, cx) = open_code_memory_window(cx, &fixture, memory);
    app.update(cx, |app, cx| app.open_document("src/kernel.cu", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.memory_report.is_some() && !app.code_outline.loading
    });
    click(cx, "btn-sidebar-outline");
    assert_outline_bounds(cx, 1440., 900.);
    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    assert_outline_bounds(cx, 960., 640.);
    click(cx, "outline-row-2");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.document.as_ref().unwrap().line, 7);
    });
    close_code_memory_app(cx, &app, &log);
}

#[gpui::test]
fn code_outline_local_parser_truncates_large_files_and_shows_note(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let many = (0..3001)
        .map(|index| format!("def function_{index}():\n    return {index}\n"))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(fixture.project.join("src/many.py"), many).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    app.update(cx, |app, cx| app.open_document("src/many.py", cx));
    pump_visual_until(cx, &app, |app| {
        app.code_outline.error.is_some() && !app.code_outline.loading
    });
    app.read_with(&*cx, |app, _| {
        let report = app
            .code_outline
            .effective_report()
            .expect("local outline for large Python file");
        assert!(report.truncated);
        assert_eq!(report.symbols.len(), 3000);
        assert_eq!(app.code_outline.visible_symbols.len(), 3000);
    });
    click(cx, "btn-sidebar-outline");
    let root = cx.debug_bounds("heron-root").expect("root bounds");
    let note = cx.debug_bounds("outline-note").expect("truncation note");
    assert!(note.size.width > px(0.));
    assert!(note.size.height > px(0.));
    assert!(note.origin.x >= root.origin.x);
    assert!(note.right() <= root.right());
    assert!(note.bottom() <= root.bottom());
    assert!(cx.debug_bounds("outline-row-0").is_some());
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn region_search_opens_theory_document_and_selects_region(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let links_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let app = cx.new(|cx| HeronApp::new(Some(fixture.project.clone()), fixture.data.clone(), cx));
    app.update(cx, |app, cx| {
        app.open_document("src/train.py", cx);
        app.open_search(SearchMode::Content);
        app.set_search_query("预".to_string(), cx);
    });
    pump_until(cx, &app, |app| {
        app.search_open && !app.search_loading && !app.search_results.is_empty()
    });
    let region_index = app.read_with(cx, |app, _| {
        let index = app
            .search_results
            .iter()
            .position(|result| {
                matches!(
                    result,
                    SearchResult::Region(hit)
                        if hit.region_id == "reg_noise"
                            && hit.path == "theory/ddpm.md"
                            && hit.label == "预测噪声"
                            && hit.quote == "predict"
                )
            })
            .expect("region result missing");
        assert_eq!(index, 0, "label matches should rank ahead of content");
        index
    });
    app.update(cx, |app, cx| {
        app.search_selected = region_index;
        app.activate_search_selected(None, cx);
    });
    app.read_with(cx, |app, _| {
        assert!(!app.search_open);
        let document = app.document.as_ref().unwrap();
        assert_eq!(document.path, "theory/ddpm.md");
        assert_eq!(document.line, 3);
        assert_eq!(app.selected_region.as_deref(), Some("reg_noise"));
        assert_eq!(app.selected_link, None);
        assert_eq!(app.highlight, Some((3, 3)));
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 1);
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        links_before
    );
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn search_overlay_modes_fit_the_compact_window(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    click(cx, "btn-search");
    cx.run_until_parked();
    let root = cx.debug_bounds("heron-root").unwrap();
    for selector in [
        "search-overlay",
        "search-mode-open",
        "search-mode-content",
        "search-mode-symbols",
        "search-input",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector} at 960x640"));
        assert!(bounds.size.width > px(0.), "{selector} has zero width");
        assert!(bounds.size.height > px(0.), "{selector} has zero height");
        assert!(bounds.origin.x >= root.origin.x, "{selector} escapes left");
        assert!(bounds.right() <= root.right(), "{selector} escapes right");
        assert!(bounds.origin.y >= root.origin.y, "{selector} escapes top");
        assert!(
            bounds.bottom() <= root.bottom(),
            "{selector} escapes bottom"
        );
    }
    click(cx, "search-mode-symbols");
    pump_visual_until(cx, &app, |app| {
        app.search_mode == SearchMode::Symbols && !app.search_loading
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.search_mode, SearchMode::Symbols);
        assert!(app.search_error.is_none());
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn search_input_composition_uses_utf16_ranges(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    app.update_in(cx, |app, window, cx| {
        app.open_search(SearchMode::Content);
        app.focus_search(window, cx);
        app.replace_and_mark_text_in_range(None, "注意🙂", Some(4..4), window, cx);
        assert_eq!(app.search_query, "注意🙂");
        assert_eq!(app.search_marked_range, Some(0..10));
        assert_eq!(app.text_length_utf16(window, cx), Some(4));
        app.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
        assert_eq!(app.search_query, "");
        assert_eq!(app.search_marked_range, None);
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn editor_native_input_ime_save_and_reopen(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(cx, "btn-edit");
    app.read_with(&*cx, |app, _| {
        assert!(app.editing);
        assert!(app.editor.is_some());
        assert_eq!(
            app.editor.as_ref().unwrap().selection(),
            TextRange::cursor(Position { line: 0, column: 0 })
        );
    });

    cx.simulate_input("中文🙂 ");
    app.read_with(&*cx, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert!(editor.text().starts_with("中文🙂 # DDPM"));
        assert!(editor.dirty());
        assert!(app.status.message.len() < 200);
    });

    app.update_in(cx, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, "初稿", Some(2..2), window, cx);
    });
    app.read_with(&*cx, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert!(editor.text().starts_with("中文🙂 初稿# DDPM"));
        assert!(app.editor_marked_range.is_some());
    });

    app.update_in(cx, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
    });
    app.read_with(&*cx, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert!(editor.text().starts_with("中文🙂 # DDPM"));
        assert_eq!(app.editor_marked_range, None);
    });

    cx.simulate_keystrokes("ctrl-z");
    app.read_with(&*cx, |app, _| {
        assert!(app.editor.as_ref().unwrap().text().starts_with("# DDPM"));
    });
    cx.simulate_keystrokes("ctrl-y");
    app.read_with(&*cx, |app, _| {
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .text()
            .starts_with("中文🙂 # DDPM"));
    });

    cx.simulate_keystrokes("ctrl-s");
    app.read_with(&*cx, |app, _| {
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert!(app.editor_error.is_none());
        assert!(app.status.message.contains("已保存"));
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 1);
    });
    assert_eq!(
        fs::read_to_string(fixture.project.join("theory/ddpm.md")).unwrap(),
        "中文🙂 # DDPM\n\npredict noise\n"
    );
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });

    let (reopened, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    reopened.read_with(&*cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert_eq!(document.path, "theory/ddpm.md");
        assert!(document.lines[0].starts_with("中文🙂 # DDPM"));
        assert_eq!(
            app.editor.as_ref().unwrap().text().split('\n').next(),
            Some("中文🙂 # DDPM")
        );
    });
    reopened.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn editor_conflict_refuses_overwrite_and_reloads_external_content(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let path = fixture.project.join("theory/ddpm.md");
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(cx, "btn-edit");
    cx.simulate_input("local ");
    fs::write(&path, "external\n").unwrap();
    cx.simulate_keystrokes("ctrl-s");
    app.read_with(&*cx, |app, _| {
        assert!(app.editor.as_ref().unwrap().dirty());
        assert!(app
            .editor_error
            .as_deref()
            .is_some_and(|error| error.contains("外部修改")));
        assert!(app.status.tone == Tone::Error);
    });
    assert_eq!(fs::read_to_string(&path).unwrap(), "external\n");
    click(cx, "btn-reload-file");
    click(cx, "btn-confirm-reload");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), "external\n");
        assert!(!app.editor.as_ref().unwrap().dirty());
        assert!(app.editor_error.is_none());
        assert_eq!(app.document.as_ref().unwrap().lines[0], "external");
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn editor_preserves_crlf_and_deletes_whole_line_break(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let path = fixture.project.join("src/crlf.txt");
    fs::write(&path, "one\r\ntwo\r\n").unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        app.open_document("src/crlf.txt", cx);
    });
    click(cx, "btn-edit");
    cx.simulate_keystrokes("end enter");
    cx.simulate_input("new");
    cx.simulate_keystrokes("backspace");
    cx.simulate_keystrokes("ctrl-s");
    app.read_with(&*cx, |app, _| {
        assert!(app.editor_error.is_none());
        let text = app.editor.as_ref().unwrap().text();
        assert_eq!(text, "one\r\nne\r\ntwo\r\n");
        assert!(!text.replace("\r\n", "").contains('\n'));
    });
    assert_eq!(fs::read(&path).unwrap(), b"one\r\nne\r\ntwo\r\n".to_vec());
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn editor_mouse_click_and_utf16_selection_use_visible_layout(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(cx, "btn-edit");
    let bounds = cx
        .debug_bounds("editor-scroll")
        .expect("editor scroll bounds");
    let click_point = gpui::point(
        bounds.left() + px(64.),
        bounds.top() + px(EDITOR_TOP_PADDING + EDITOR_LINE_HEIGHT + 8.),
    );
    cx.simulate_click(click_point, Modifiers::none());
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().selection().start.line, 1);
        assert!(app.editor_visible_layouts.len() <= 4);
    });
    app.update_in(cx, |app, window, cx| {
        app.set_selected_text_range(0..2, window, cx);
        assert_eq!(app.editor.as_ref().unwrap().selected_text().unwrap(), "# ");
        app.replace_text_in_range(None, "", window, cx);
        assert!(app.editor.as_ref().unwrap().text().starts_with("DDPM"));
        assert!(app.editor_error.is_none());
        assert!(app.text_length_utf16(window, cx).is_some_and(|len| len > 0));
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn editor_virtualizes_visible_lines(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let large = fixture.project.join("src/large.txt");
    let content = (1..=20_000)
        .map(|line| format!("line {line} content"))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&large, &content).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    app.update(cx, |app, cx| {
        app.open_document("src/large.txt", cx);
        cx.notify();
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert_eq!(document.path, "src/large.txt");
        assert!(document.error.is_none(), "open error: {:?}", document.error);
        assert!(app.editor.is_some(), "editor should be initialized");
    });
    click(cx, "btn-edit");
    app.read_with(&*cx, |app, _| {
        assert!(app.editing);
        assert!(
            app.editor_visible_layouts.len() < 120,
            "visible layouts should be bounded, got {}",
            app.editor_visible_layouts.len()
        );
        assert!(app.editor.as_ref().unwrap().len_lines() >= 20_000);
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn markdown_renders_structured_blocks_math_and_refreshes_after_edit(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let path = fixture.project.join("theory/ddpm.md");
    fs::write(
        &path,
        "# DDPM 标题\n\n段落包含 **粗体**、*斜体*、`inline`、$x^2$ 与 [说明](docs/ref.md)。\n\n> 提示内容\n\n- [x] 任务一\n- 普通项\n\n| 列一 | 列二 |\n| --- | ---: |\n| 值 | 42 |\n\n$$\n\\frac{a+b}{\\sqrt{x}}\n$$\n\n```rust\nfn main() {}\n```\n",
    )
    .unwrap();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert_eq!(document.path, "theory/ddpm.md");
        assert!(document.error.is_none());
        assert!(document.lines[0].starts_with("# DDPM 标题"));
        let model = document.markdown.as_ref().expect("markdown model");
        assert!(model.blocks().len() >= 7);
        assert_eq!(app.markdown_list.item_count(), model.blocks().len());
        assert_eq!(document.markdown_line_ranges.len(), model.blocks().len());
        let plain = model.plain_text();
        assert!(plain.contains("DDPM 标题"));
        assert!(plain.contains("粗体"));
        assert!(!plain.contains("**粗体**"));
        let math = model
            .blocks()
            .iter()
            .find_map(|block| match &block.kind {
                BlockKind::MathBlock { formula } => Some(formula),
                _ => None,
            })
            .expect("display math block");
        assert!(math.is_valid(), "diagnostics: {:?}", math.diagnostics);
        assert!(!math.layout.is_empty());
        assert!(math.fallback_text.contains("a+b"));
        assert!(model.blocks().iter().any(|block| matches!(
            &block.kind,
            BlockKind::Table { header, rows, .. } if header.len() == 2 && rows.len() == 1
        )));
    });
    assert!(cx.debug_bounds("markdown-view").is_some());
    for selector in ["md-quote", "md-table", "md-math-block", "md-code-block"] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing markdown selector {selector}"));
        assert!(bounds.size.width > px(100.));
        assert!(bounds.size.height > px(8.));
    }

    click(cx, "btn-edit");
    cx.simulate_input("前言 ");
    cx.simulate_keystrokes("ctrl-s");
    app.read_with(&*cx, |app, _| {
        assert!(app.editor_error.is_none());
        assert!(fs::read_to_string(&path)
            .unwrap()
            .starts_with("前言 # DDPM"));
        let model = app
            .document
            .as_ref()
            .and_then(|document| document.markdown.as_ref())
            .expect("updated markdown model");
        assert!(model.plain_text().starts_with("前言 # DDPM"));
        assert_eq!(app.session.as_ref().unwrap().state().registry_revision, 1);
    });
    click(cx, "btn-stop-edit");
    cx.run_until_parked();
    assert!(cx.debug_bounds("md-code-block").is_some());
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn markdown_long_document_scrolls_to_source_line_without_eager_layout(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let path = fixture.project.join("theory/ddpm.md");
    let content = (0..400)
        .map(|index| format!("## 段落 {index}\n\n内容 {index}\n"))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&path, &content).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.markdown_list.item_count(), 800);
        assert_eq!(
            app.markdown_list.logical_scroll_top().item_ix,
            0,
            "only the top of the document should be mounted initially"
        );
    });
    app.update(cx, |app, cx| {
        app.go_to_document_line(600, cx);
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(
            app.markdown_list.logical_scroll_top().item_ix > 250,
            "expected scroll near source line 600, got {}",
            app.markdown_list.logical_scroll_top().item_ix
        );
        assert_eq!(app.document.as_ref().unwrap().line, 600);
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn editor_typing_group_ends_on_search_blur_and_search_restores_editor_focus(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(cx, "btn-edit");
    cx.simulate_input("AB");
    app.read_with(&*cx, |app, _| {
        assert!(app.editor_typing_group);
        assert!(app.editor.as_ref().unwrap().is_group_active());
        assert!(app.editor.as_ref().unwrap().text().starts_with("AB# DDPM"));
    });
    cx.simulate_keystrokes("ctrl-p");
    app.read_with(&*cx, |app, _| {
        assert!(app.search_open);
        assert!(!app.editor_typing_group);
        assert!(!app.editor.as_ref().unwrap().is_group_active());
    });
    cx.simulate_input("train");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.search_query, "train");
        assert!(app.editor.as_ref().unwrap().text().starts_with("AB# DDPM"));
    });
    cx.simulate_keystrokes("escape");
    app.read_with(&*cx, |app, _| {
        assert!(!app.search_open);
        assert!(app.editing);
    });
    cx.simulate_input("C");
    app.read_with(&*cx, |app, _| {
        assert!(app.editor.as_ref().unwrap().text().starts_with("ABC# DDPM"));
        assert!(app.editor_typing_group);
        assert_eq!(app.search_query, "train");
    });
    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn inspector_region_edit_cancel_commit_undo_redo_and_reopen(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    let revision_before = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });
    assert!(cx.debug_bounds("region-edit").is_some());

    click(cx, "region-edit");
    app.read_with(&*cx, |app, _| {
        assert!(matches!(
            app.inspector_edit,
            Some(InspectorEdit::Region { .. })
        ));
    });
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("临时名称🙂");
    app.read_with(&*cx, |app, _| {
        let Some(InspectorEdit::Region { label, error, .. }) = app.inspector_edit.as_ref() else {
            panic!("region editor should remain open");
        };
        assert_eq!(label, "临时名称🙂");
        assert!(error.is_none());
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions[0].label,
            "预测噪声"
        );
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });
    app.update_in(cx, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, "草稿", Some(2..2), window, cx);
        assert!(app.inspector_marked_range.is_some());
        let length = app.text_length_utf16(window, cx).unwrap();
        assert!(length >= 8);
        app.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
        assert!(app.inspector_marked_range.is_none());
        assert_eq!(app.text_length_utf16(window, cx), Some(length - 2));
    });
    cx.simulate_keystrokes("escape");
    app.read_with(&*cx, |app, _| {
        assert!(app.inspector_edit.is_none());
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions[0].label,
            "预测噪声"
        );
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        assert!(app.status.message.contains("已取消编辑"));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    click(cx, "region-edit");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_keystrokes("backspace");
    click(cx, "region-edit-save");
    app.read_with(&*cx, |app, _| {
        let Some(InspectorEdit::Region { error, .. }) = app.inspector_edit.as_ref() else {
            panic!("invalid region edit should stay open");
        };
        assert!(error
            .as_deref()
            .is_some_and(|error| error.contains("请填写区域名称")));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });
    click(cx, "region-edit-cancel");

    click(cx, "region-edit");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("前向过程");
    click(cx, "region-edit-summary");
    cx.simulate_input("预测噪声分支");
    click(cx, "region-kind-2");
    click(cx, "region-color-2");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        assert!(app.session.as_ref().unwrap().registry().file.regions[0]
            .summary
            .is_empty());
    });
    click(cx, "region-edit-save");
    app.read_with(&*cx, |app, _| {
        let region = &app.session.as_ref().unwrap().registry().file.regions[0];
        assert_eq!(region.label, "前向过程");
        assert_eq!(region.summary, "预测噪声分支");
        assert_eq!(region.kind, RegionKind::Derivation);
        assert_eq!(region.color, Some(2));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 1
        );
        assert!(app.inspector_edit.is_none());
        assert!(app.status.message.contains("已更新区域"));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    click(cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        let region = &app.session.as_ref().unwrap().registry().file.regions[0];
        assert_eq!(region.label, "预测噪声");
        assert!(region.summary.is_empty());
        assert_eq!(region.kind, RegionKind::Objective);
        assert_eq!(region.color, Some(0));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 2
        );
    });
    click(cx, "btn-redo");
    app.read_with(&*cx, |app, _| {
        let region = &app.session.as_ref().unwrap().registry().file.regions[0];
        assert_eq!(region.label, "前向过程");
        assert_eq!(region.summary, "预测噪声分支");
        assert_eq!(region.kind, RegionKind::Derivation);
        assert_eq!(region.color, Some(2));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
    });
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    let (reopened, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    reopened.read_with(&*cx, |app, _| {
        let region = &app.session.as_ref().unwrap().registry().file.regions[0];
        assert_eq!(region.label, "前向过程");
        assert_eq!(region.summary, "预测噪声分支");
        assert_eq!(region.kind, RegionKind::Derivation);
        assert_eq!(region.color, Some(2));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
        assert!(app.inspector_edit.is_none());
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    reopened.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn inspector_link_note_and_role_edit_form_one_undo_step(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    let revision_before = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });

    click(cx, "link-edit-lnk_noise");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert!(matches!(
            app.inspector_edit,
            Some(InspectorEdit::Link { .. })
        ));
    });
    cx.simulate_input("不应保存");
    cx.simulate_keystrokes("escape");
    app.read_with(&*cx, |app, _| {
        assert!(app.inspector_edit.is_none());
        let link = &app.session.as_ref().unwrap().registry().file.links[0];
        assert!(link.note.is_empty());
        assert_eq!(link.role, Role::Implements);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    click(cx, "link-edit-lnk_noise");
    cx.simulate_input("中文批注：对应模型前向");
    click(cx, "link-role-2");
    click(cx, "link-note-input");
    cx.simulate_keystrokes("enter");
    app.read_with(&*cx, |app, _| {
        let link = &app.session.as_ref().unwrap().registry().file.links[0];
        assert_eq!(link.note, "中文批注：对应模型前向");
        assert_eq!(link.role, Role::Validates);
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 1
        );
        assert!(app.inspector_edit.is_none());
        assert!(app.status.message.contains("已更新关联批注"));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    click(cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        let link = &app.session.as_ref().unwrap().registry().file.links[0];
        assert!(link.note.is_empty());
        assert_eq!(link.role, Role::Implements);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 2
        );
    });
    click(cx, "btn-redo");
    app.read_with(&*cx, |app, _| {
        let link = &app.session.as_ref().unwrap().registry().file.links[0];
        assert_eq!(link.note, "中文批注：对应模型前向");
        assert_eq!(link.role, Role::Validates);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
    });
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    let (reopened, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    reopened.read_with(&*cx, |app, _| {
        let link = &app.session.as_ref().unwrap().registry().file.links[0];
        assert_eq!(link.note, "中文批注：对应模型前向");
        assert_eq!(link.role, Role::Validates);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    reopened.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn inspector_duplicate_region_creates_new_record_without_yaml_write(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    let revision_before = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });

    click(cx, "region-duplicate");
    let new_id = app.read_with(&*cx, |app, _| {
        let regions = &app.session.as_ref().unwrap().registry().file.regions;
        assert_eq!(regions.len(), 2);
        let original = regions
            .iter()
            .find(|region| region.id == "reg_noise")
            .unwrap();
        let copy = regions
            .iter()
            .find(|region| region.id != "reg_noise")
            .unwrap();
        assert_eq!(copy.label, "预测噪声（副本）");
        assert_eq!(copy.summary, original.summary);
        assert_eq!(copy.theory, original.theory);
        assert_eq!(copy.color, Some(1));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 1
        );
        assert_eq!(app.selected_region.as_deref(), Some(copy.id.as_str()));
        assert!(app.status.message.contains("已新增区域"));
        copy.id.clone()
    });
    assert_ne!(new_id, "reg_noise");
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    click(cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions.len(),
            1
        );
        assert_eq!(app.selected_region, None);
    });
    click(cx, "btn-redo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions.len(),
            2
        );
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

const ALGORITHM_MANIFEST: &str =
    "schema_version: \"0.1\"\nname: Algorithm fixture\ncode_roots:\n  - code\n";

fn setup_algorithm_project() -> Fixture {
    let temp = tempdir().unwrap();
    let project = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(project.join("code/tests")).unwrap();
    fs::create_dir_all(project.join("theory")).unwrap();
    fs::write(project.join("project.yaml"), ALGORITHM_MANIFEST).unwrap();
    fs::write(
        project.join("code/ddpm.py"),
        concat!(
            "\"\"\"Denoising diffusion.\"\"\"\n\n",
            "def diffuse(\n",
            "    x: int,\n",
            "    steps: int = 2,\n",
            ") -> int:\n",
            "    \"\"\"Diffuse a sample.\n\n",
            "    Theory: theory/algorithm.md#forward-process\n",
            "    Validation: code/tests/test_ddpm.py::test_diffuse\n",
            "    \"\"\"\n",
            "    return x + steps\n",
        ),
    )
    .unwrap();
    fs::write(
        project.join("code/partial.py"),
        concat!(
            "\"\"\"Partially linked module.\"\"\"\n",
            "def prepare():\n",
            "    \"\"\"Prepare.\n\n",
            "    Theory: theory/algorithm.md\n",
            "    \"\"\"\n",
            "    return 1\n",
        ),
    )
    .unwrap();
    fs::write(
        project.join("code/pending.py"),
        "def helper():\n    return 1\n",
    )
    .unwrap();
    fs::write(project.join("code/__init__.py"), "").unwrap();
    fs::write(project.join("code/notes.txt"), "implementation notes\n").unwrap();
    fs::write(
        project.join("theory/algorithm.md"),
        "# Algorithm\n\n## Forward process\n\nDiffusion theory.\n",
    )
    .unwrap();
    fs::write(
        project.join("code/tests/test_ddpm.py"),
        "# validation\n\ndef test_diffuse():\n    assert diffuse(1, 2) == 3\n",
    )
    .unwrap();
    Fixture {
        _temp: temp,
        project,
        data,
    }
}

fn open_algorithm_window<'a>(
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

const GPUI_CODE_MEMORY_SERVER: &str = r#"const fs = require("fs");
const readline = require("readline");
const logPath = process.env.HERON_GPUI_MCP_LOG;
const delayMs = Number(process.env.HERON_GPUI_MCP_DELAY_MS || 0);
const outlineDelayMs = Number(process.env.HERON_GPUI_MCP_OUTLINE_DELAY_MS || 0);
const log = (entry) => {
  if (logPath) fs.appendFileSync(logPath, JSON.stringify(entry) + "\n");
};
log({ event: "start" });
const send = (message) => process.stdout.write(JSON.stringify(message) + "\n");
const payload = (value) => ({
  content: [{ type: "text", text: JSON.stringify(value) }],
  isError: false,
});
const project = () => ({
  projects: [{ name: "gpui-index", root_path: process.cwd() }],
  total: 1,
  has_more: false,
});
const outlineFor = (file) => {
  if (file.endsWith("empty.cu")) {
    return { cols: ["name", "label", "lines", "qn"], rows: [], has_more: false };
  }
  if (file.endsWith(".cu") || file.endsWith(".cuh")) {
    return {
      cols: ["name", "label", "lines", "qn"],
      rows: [
        ["Kernel", "Struct", "1-5", "src.kernel.Kernel"],
        ["launch", "Method", "2-4", "src.kernel.Kernel.launch"],
        ["softmax_kernel", "Function", "7-9", "src.kernel.softmax_kernel"],
      ],
      has_more: false,
    };
  }
  if (file.endsWith("src/model.py")) {
    return {
      cols: ["name", "label", "lines", "qn"],
      rows: [
        ["Model", "Class", "1-3", "src.model.Model"],
        ["forward", "Method", "2-3", "src.model.Model.forward"],
      ],
      has_more: false,
    };
  }
  if (file.endsWith("src/other.py")) {
    return {
      cols: ["name", "label", "lines", "qn"],
      rows: [["Other", "Class", "1-1", "src.other.Other"]],
      has_more: false,
    };
  }
  if (file.endsWith("code/ddpm.py")) {
    return {
      cols: ["name", "label", "lines", "qn"],
      rows: [["diffuse", "Function", "3-12", "code.ddpm.diffuse"]],
      has_more: false,
    };
  }
  return { cols: ["name", "label", "lines", "qn"], rows: [], has_more: false };
};
const lines = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
lines.on("line", (line) => {
  if (!line.trim()) return;
  const message = JSON.parse(line);
  if (message.method === "initialize") {
    log({ event: "initialize" });
    send({
      jsonrpc: "2.0",
      id: message.id,
      result: {
        protocolVersion: "2024-11-05",
        serverInfo: { name: "codebase-memory-mcp", version: "gpui-test" },
        capabilities: { tools: {} },
      },
    });
    return;
  }
  if (message.method === "notifications/initialized") return;
  if (message.method === "tools/call") {
    const { name } = message.params;
    const args = message.params.arguments || {};
    log({
      event: "tool",
      name,
      query: args.query || null,
      file_path: args.file_path || null,
      paths: args.paths || null,
      offset: args.offset ?? null,
    });
    if (name === "list_projects") {
      send({ jsonrpc: "2.0", id: message.id, result: payload(project()) });
      return;
    }
    if (name === "check_index_coverage") {
      const paths = Array.isArray(args.paths) ? args.paths : [];
      const response = payload({
        paths: paths.map((file) => ({
          requested_path: file,
          status: "no_recorded_issue",
          freshness: "metadata_match",
        })),
      });
      send({ jsonrpc: "2.0", id: message.id, result: response });
      return;
    }
    if (name === "get_file_outline") {
      const file = String(args.file_path || "");
      if (file.endsWith("fail.cu")) {
        const error = {
          content: [{ type: "text", text: JSON.stringify({ error: "outline unavailable" }) }],
          isError: true,
        };
        send({ jsonrpc: "2.0", id: message.id, result: error });
        return;
      }
      const response = payload(outlineFor(file));
      const respond = () => send({ jsonrpc: "2.0", id: message.id, result: response });
      if (outlineDelayMs > 0) setTimeout(respond, outlineDelayMs);
      else respond();
      return;
    }
    if (name === "search_graph") {
      const response = payload({
        cols: ["qn", "label", "file", "lines", "rank"],
        rows: [["public.code.related.run", "Function", "code/related.py", "3-5", -1]],
      });
      const respond = () => send({ jsonrpc: "2.0", id: message.id, result: response });
      if (delayMs > 0) setTimeout(respond, delayMs);
      else respond();
      return;
    }
    const result = name === "search_code"
      ? payload({ cols: ["qn", "label", "file", "lines", "matches"], rows: [] })
      : { content: [{ type: "text", text: JSON.stringify({ error: "unknown tool" }) }], isError: true };
    send({ jsonrpc: "2.0", id: message.id, result });
  }
});
const finish = () => {
  log({ event: "exit" });
};
lines.on("close", finish);
process.stdin.on("end", finish);
"#;

fn code_memory_node() -> Option<PathBuf> {
    let probe = Command::new("node")
        .arg("-p")
        .arg("process.execPath")
        .output()
        .ok()?;
    if !probe.status.success() {
        return None;
    }
    let node = PathBuf::from(String::from_utf8_lossy(&probe.stdout).trim());
    node.is_file().then_some(node)
}

fn write_gpui_code_memory_server(directory: &Path) -> PathBuf {
    let script = directory.join("gpui-code-memory-mcp.cjs");
    fs::write(&script, GPUI_CODE_MEMORY_SERVER).unwrap();
    script
}

fn code_memory_fixture(
    directory: &Path,
    extra_env: &[(&str, &str)],
) -> Option<(Arc<CodeMemory>, PathBuf)> {
    let node = code_memory_node()?;
    let script = write_gpui_code_memory_server(directory);
    let log = directory.join("gpui-code-memory.ndjson");
    let mut env = vec![
        ("HERON_GPUI_MCP_LOG".to_string(), log.display().to_string()),
        ("HERON_GPUI_MCP_DELAY_MS".to_string(), "0".to_string()),
    ];
    env.extend(
        extra_env
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string())),
    );
    let memory = Arc::new(CodeMemory::with_launch(
        node,
        vec![script.display().to_string()],
        env,
    ));
    Some((memory, log))
}

fn open_code_memory_window<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    memory: Arc<CodeMemory>,
) -> (Entity<HeronApp>, &'a mut VisualTestContext) {
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, cx) = cx.add_window_view(move |_, cx| {
        HeronApp::new_with_code_memory(Some(project), data, memory, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    (app, cx)
}

fn read_code_memory_log(path: &Path) -> Vec<serde_json::Value> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

fn clear_code_memory_log(path: &Path) {
    let _ = fs::remove_file(path);
}

fn wait_code_memory_log(
    path: &Path,
    predicate: impl Fn(&[serde_json::Value]) -> bool,
) -> Vec<serde_json::Value> {
    for _ in 0..200 {
        let entries = read_code_memory_log(path);
        if predicate(&entries) {
            return entries;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!(
        "timed out waiting for code-memory log at {}: {:?}",
        path.display(),
        read_code_memory_log(path)
    );
}

fn close_code_memory_app(cx: &mut VisualTestContext, app: &Entity<HeronApp>, log: &Path) {
    clear_code_memory_log(log);
    app.update(cx, |app, _| app.reset_algorithms_for_project());
    let stopped = wait_code_memory_log(log, |entries| {
        entries.iter().any(|entry| entry["event"] == "exit")
    });
    assert!(
        !stopped.iter().any(|entry| entry["event"] == "start"),
        "resetting the project must stop the old MCP session without respawning it"
    );
    app.update(cx, |app, _| {
        if let Some(mut session) = app.session.take() {
            session.close().expect("close outline session");
        }
    });
}

fn assert_outline_bounds(cx: &mut VisualTestContext, width: f32, height: f32) {
    let root = cx.debug_bounds("heron-root").expect("root bounds");
    assert_eq!(root.size.width, px(width));
    assert_eq!(root.size.height, px(height));
    for selector in ["btn-sidebar-files", "btn-sidebar-outline", "outline-panel"] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector} at {width}x{height}"));
        assert!(bounds.size.width > px(0.), "{selector} has zero width");
        assert!(bounds.size.height > px(0.), "{selector} has zero height");
        assert!(bounds.origin.x >= root.origin.x, "{selector} escapes left");
        assert!(bounds.origin.y >= root.origin.y, "{selector} escapes top");
        assert!(bounds.right() <= root.right(), "{selector} escapes right");
        assert!(
            bounds.bottom() <= root.bottom(),
            "{selector} escapes bottom"
        );
    }
    let panel = cx
        .debug_bounds("outline-panel")
        .expect("outline panel bounds");
    for selector in [
        "outline-header",
        "outline-provider",
        "outline-filter",
        "outline-list",
        "outline-row-0",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector} at {width}x{height}"));
        assert!(bounds.size.width > px(0.), "{selector} has zero width");
        assert!(bounds.size.height > px(0.), "{selector} has zero height");
        assert!(
            bounds.origin.x >= panel.origin.x,
            "{selector} escapes panel left"
        );
        assert!(
            bounds.origin.y >= panel.origin.y,
            "{selector} escapes panel top"
        );
        assert!(
            bounds.right() <= panel.right(),
            "{selector} escapes panel right"
        );
        assert!(
            bounds.bottom() <= panel.bottom(),
            "{selector} escapes panel bottom"
        );
    }
}

fn enter_algorithms_view(cx: &mut VisualTestContext, app: &Entity<HeronApp>) {
    click(cx, "btn-view-algorithms");
    pump_visual_until(cx, app, |app| {
        app.center_view == CenterView::Algorithms
            && app.algorithm_ui.index.is_some()
            && !app.algorithm_ui.loading
    });
}

fn assert_algorithm_bounds(cx: &mut VisualTestContext, width: f32, height: f32) {
    let root = cx.debug_bounds("heron-root").expect("root bounds");
    assert_eq!(root.size.width, px(width));
    assert_eq!(root.size.height, px(height));
    for selector in [
        "algorithms-panel",
        "algorithm-header",
        "algorithm-toolbar",
        "algorithm-search-input",
        "algorithm-filter-all",
        "algorithm-filter-linked",
        "algorithm-filter-attention",
        "algorithm-reload",
        "algorithm-module-list",
        "algorithm-detail",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector}"));
        assert!(bounds.origin.x >= root.origin.x, "{selector} escapes left");
        assert!(bounds.origin.y >= root.origin.y, "{selector} escapes top");
        assert!(bounds.right() <= root.right(), "{selector} escapes right");
        assert!(
            bounds.bottom() <= root.bottom(),
            "{selector} escapes bottom"
        );
    }
}

#[gpui::test]
fn algorithms_lazy_load_filter_search_select_and_compact_layout(cx: &mut TestAppContext) {
    let fixture = setup_algorithm_project();
    let (app, cx) = open_algorithm_window(cx, &fixture);
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Document);
        assert!(!app.algorithm_ui.requested);
        assert!(app.algorithm_ui.index.is_none());
    });

    enter_algorithms_view(cx, &app);
    app.read_with(&*cx, |app, _| {
        let index = app.algorithm_ui.index.as_ref().unwrap();
        assert_eq!(index.counts.modules, 3);
        assert_eq!(index.counts.linked, 1);
        assert_eq!(index.counts.partial, 1);
        assert_eq!(index.counts.pending, 1);
        assert_eq!(index.unregistered_total, 2);
        assert_eq!(
            app.algorithm_ui.selected_id.as_deref(),
            Some("code/ddpm.py")
        );
    });
    assert!(cx.debug_bounds("algorithm-module-2").is_some());

    click(cx, "algorithm-filter-linked");
    assert!(cx.debug_bounds("algorithm-module-0").is_some());
    assert!(cx.debug_bounds("algorithm-module-1").is_none());
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.algorithm_ui.filter, AlgorithmStatusFilter::Linked);
        assert_eq!(
            app.algorithm_ui.selected_id.as_deref(),
            Some("code/ddpm.py")
        );
    });

    click(cx, "algorithm-filter-attention");
    assert!(cx.debug_bounds("algorithm-module-1").is_some());
    assert!(cx.debug_bounds("algorithm-module-2").is_none());
    assert!(cx.debug_bounds("algorithm-detail-placeholder").is_some());
    click(cx, "algorithm-module-0");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.algorithm_ui.selected_id.as_deref(),
            Some("code/partial.py")
        );
    });

    click(cx, "algorithm-search-input");
    cx.simulate_input("no-such-module");
    cx.run_until_parked();
    assert!(cx.debug_bounds("algorithm-filter-empty").is_some());
    assert!(cx.debug_bounds("algorithm-reset-filters").is_some());
    click(cx, "algorithm-reset-filters");
    app.read_with(&*cx, |app, _| {
        assert!(app.algorithm_ui.query.is_empty());
        assert_eq!(app.algorithm_ui.filter, AlgorithmStatusFilter::All);
        assert_eq!(
            app.algorithm_ui.selected_id.as_deref(),
            Some("code/partial.py")
        );
    });
    assert!(cx.debug_bounds("algorithm-module-2").is_some());

    click(cx, "algorithm-module-0");
    click(cx, "algorithm-unregistered-toggle");
    assert!(cx.debug_bounds("algorithm-unregistered-0").is_some());
    assert!(cx.debug_bounds("algorithm-unregistered-1").is_some());
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.algorithm_ui.selected_id.as_deref(),
            Some("code/ddpm.py")
        );
        assert!(app.algorithm_ui.unregistered_open);
    });

    assert_algorithm_bounds(cx, 1440., 900.);
    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    assert_algorithm_bounds(cx, 960., 640.);
    close_experiment_app(cx, &app);
}

#[gpui::test]
fn algorithms_open_source_theory_and_validation_locations(cx: &mut TestAppContext) {
    let fixture = setup_algorithm_project();
    let (app, cx) = open_algorithm_window(cx, &fixture);
    enter_algorithms_view(cx, &app);
    let initial_request = app.read_with(&*cx, |app, _| app.algorithm_ui.request);

    click(cx, "algorithm-interface-line-0");
    app.read_with(&*cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert_eq!(app.center_view, CenterView::Document);
        assert_eq!(document.path, "code/ddpm.py");
        assert_eq!(document.line, 3);
    });

    click(cx, "desk-more");
    click(cx, "btn-view-algorithms");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.algorithm_ui.request, initial_request);
    });
    click(cx, "algorithm-interface-0-theory-0");
    app.read_with(&*cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert_eq!(app.center_view, CenterView::Document);
        assert_eq!(document.path, "theory/algorithm.md");
        assert!(document.error.is_none());
    });

    click(cx, "btn-view-algorithms");
    click(cx, "algorithm-interface-0-validation-0");
    app.read_with(&*cx, |app, _| {
        let document = app.document.as_ref().unwrap();
        assert_eq!(app.center_view, CenterView::Document);
        assert_eq!(document.path, "code/tests/test_ddpm.py");
        assert_eq!(document.line, 3);
    });
    close_experiment_app(cx, &app);
}

#[gpui::test]
fn algorithms_reload_rejects_stale_results_and_recovers_from_errors(cx: &mut TestAppContext) {
    let fixture = setup_algorithm_project();
    let (app, cx) = open_algorithm_window(cx, &fixture);
    enter_algorithms_view(cx, &app);
    let (generation, request) = app.read_with(&*cx, |app, _| {
        (app.algorithm_generation, app.algorithm_ui.request)
    });
    app.update(cx, |app, _| {
        assert!(!app.apply_algorithm_index_result(
            generation,
            request.wrapping_sub(1),
            Ok(heron_app::AlgorithmIndex::default()),
        ));
        assert!(!app.apply_algorithm_index_result(
            generation.wrapping_add(1),
            request,
            Err("stale project".to_string()),
        ));
        assert_eq!(app.algorithm_ui.index.as_ref().unwrap().counts.modules, 3);
        assert!(app.algorithm_ui.error.is_none());
    });

    fs::write(
        fixture.project.join("code/added.py"),
        "def added():\n    return 1\n",
    )
    .unwrap();
    click(cx, "algorithm-reload");
    pump_visual_until(cx, &app, |app| {
        !app.algorithm_ui.loading
            && app
                .algorithm_ui
                .index
                .as_ref()
                .is_some_and(|index| index.counts.modules == 4)
    });

    fs::write(fixture.project.join("project.yaml"), "schema_version: [\n").unwrap();
    click(cx, "algorithm-reload");
    pump_visual_until(cx, &app, |app| {
        !app.algorithm_ui.loading && app.algorithm_ui.error.is_some()
    });
    assert!(cx.debug_bounds("algorithm-error").is_some());

    fs::write(fixture.project.join("project.yaml"), ALGORITHM_MANIFEST).unwrap();
    click(cx, "algorithm-retry");
    pump_visual_until(cx, &app, |app| {
        !app.algorithm_ui.loading
            && app.algorithm_ui.error.is_none()
            && app
                .algorithm_ui
                .index
                .as_ref()
                .is_some_and(|index| index.counts.modules == 4)
    });

    let (generation, request) = app.read_with(&*cx, |app, _| {
        (app.algorithm_generation, app.algorithm_ui.request)
    });
    app.update(cx, |app, _| {
        app.reset_algorithms_for_project();
        assert!(!app.apply_algorithm_index_result(
            generation,
            request,
            Ok(heron_app::AlgorithmIndex::default()),
        ));
        assert!(app.algorithm_ui.index.is_none());
        assert!(!app.algorithm_ui.requested);
    });
    close_experiment_app(cx, &app);
}

#[gpui::test]
fn algorithms_render_empty_and_unreadable_modules(cx: &mut TestAppContext) {
    let fixture = setup_algorithm_project();
    let (app, cx) = open_algorithm_window(cx, &fixture);
    app.update(cx, |app, cx| {
        app.center_view = CenterView::Algorithms;
        app.algorithm_ui.requested = true;
        app.algorithm_ui.index = Some(heron_app::AlgorithmIndex::default());
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("algorithm-empty").is_some());

    let unreadable = heron_app::build_algorithm_index_from_entries(
        &[heron_app::AlgorithmTreeEntry::file(
            "code/broken.py",
            Some(10),
        )],
        &heron_app::AlgorithmIndexOptions::default(),
        |_| Err("无法解码".to_string()),
    );
    app.update(cx, |app, cx| {
        app.algorithm_ui.selected_id = Some("code/broken.py".to_string());
        app.algorithm_ui.index = Some(unreadable);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("algorithm-empty").is_none());
    assert!(cx.debug_bounds("algorithm-module-error").is_some());
    app.read_with(&*cx, |app, _| {
        let index = app.algorithm_ui.index.as_ref().unwrap();
        assert_eq!(index.counts.unreadable, 1);
        assert_eq!(index.modules[0].status, ModuleStatus::Unreadable);
    });
    close_experiment_app(cx, &app);
}

#[gpui::test]
fn algorithms_code_memory_candidates_open_source_and_stop_on_project_reset(
    cx: &mut TestAppContext,
) {
    let Some(node) = code_memory_node() else {
        eprintln!("skipping GPUI code-memory test: node is required");
        return;
    };
    let fixture = setup_algorithm_project();
    fs::write(
        fixture.project.join("code/related.py"),
        concat!(
            "\"\"\"Related kernel.\"\"\"\n\n",
            "def run():\n",
            "    \"\"\"Attention kernel helper.\"\"\"\n",
            "    return 1\n",
        ),
    )
    .unwrap();
    let script = write_gpui_code_memory_server(fixture._temp.path());
    let log = fixture._temp.path().join("gpui-code-memory.ndjson");
    let memory = Arc::new(CodeMemory::with_launch(
        node,
        vec![script.display().to_string()],
        vec![
            ("HERON_GPUI_MCP_LOG".to_string(), log.display().to_string()),
            ("HERON_GPUI_MCP_DELAY_MS".to_string(), "0".to_string()),
        ],
    ));
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, cx) = cx.add_window_view(move |_, cx| {
        HeronApp::new_with_code_memory(Some(project), data, memory, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    enter_algorithms_view(cx, &app);
    pump_visual_until(cx, &app, |app| {
        app.algorithm_ui.code_memory_status.is_some()
    });

    assert!(cx.debug_bounds("algorithm-candidates").is_some());
    click(cx, "algorithm-candidates-find");
    pump_visual_until(cx, &app, |app| {
        app.algorithm_ui.candidates.completed && !app.algorithm_ui.candidates.loading
    });
    app.read_with(&*cx, |app, _| {
        let status = app.algorithm_ui.code_memory_status.as_ref().unwrap();
        assert!(status.available);
        assert!(status.indexed);
        assert_eq!(status.version.as_deref(), Some("gpui-test"));
        assert_eq!(status.project.as_deref(), Some("gpui-index"));
        let lookup = &app.algorithm_ui.candidates;
        assert_eq!(lookup.module_id.as_deref(), Some("code/ddpm.py"));
        assert!(lookup.provider_error.is_none());
        assert!(lookup.memory_hits >= 1);
        assert_eq!(lookup.candidates[0].source, CandidateSource::CodeMemory);
        assert_eq!(lookup.candidates[0].candidate.path, "code/related.py");
        assert_eq!(lookup.candidates[0].candidate.symbol, "run");
        assert_eq!(lookup.candidates[0].candidate.start, 3);
        assert_eq!(lookup.candidates[0].candidate.end, 5);
        assert!(lookup.candidates[0]
            .candidate
            .reason
            .contains("codebase-memory-mcp"));
    });
    let entries = read_code_memory_log(&log);
    let graph_query = entries
        .iter()
        .find(|entry| entry["event"] == "tool" && entry["name"] == "search_graph")
        .and_then(|entry| entry["query"].as_str())
        .expect("candidate lookup should query search_graph");
    assert!(graph_query.contains("Denoising diffusion"));
    assert!(graph_query.contains("diffuse"));

    click(cx, "algorithm-candidate-0");
    app.read_with(&*cx, |app, _| {
        let document = app.document.as_ref().expect("candidate should open source");
        assert_eq!(app.center_view, CenterView::Document);
        assert_eq!(document.path, "code/related.py");
        assert_eq!(document.line, 3);
        assert!(document.error.is_none());
    });

    clear_code_memory_log(&log);
    app.update(cx, |app, _| app.reset_algorithms_for_project());
    let stopped = wait_code_memory_log(&log, |entries| {
        entries.iter().any(|entry| entry["event"] == "exit")
    });
    assert!(
        !stopped.iter().any(|entry| entry["event"] == "start"),
        "resetting the project must stop the old MCP session without respawning it"
    );
    app.read_with(&*cx, |app, _| {
        assert!(app.algorithm_ui.index.is_none());
        assert!(app.algorithm_ui.candidates.module_id.is_none());
    });
    close_experiment_app(cx, &app);
}

#[gpui::test]
fn algorithms_code_memory_missing_binary_falls_back_to_local_candidates(cx: &mut TestAppContext) {
    let fixture = setup_algorithm_project();
    fs::write(
        fixture.project.join("code/diffusion_fallback.py"),
        concat!(
            "\"\"\"Denoising diffusion fallback.\"\"\"\n\n",
            "def diffuse_local(sample: int) -> int:\n",
            "    \"\"\"Diffuse a sample locally.\"\"\"\n",
            "    return sample\n",
        ),
    )
    .unwrap();
    let missing = fixture._temp.path().join("missing-codebase-memory-mcp.exe");
    let memory = Arc::new(CodeMemory::with_launch(missing, Vec::new(), Vec::new()));
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, cx) = cx.add_window_view(move |_, cx| {
        HeronApp::new_with_code_memory(Some(project), data, memory, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    enter_algorithms_view(cx, &app);
    pump_visual_until(cx, &app, |app| {
        app.algorithm_ui.code_memory_status.is_some()
    });
    click(cx, "algorithm-candidates-find");
    pump_visual_until(cx, &app, |app| {
        app.algorithm_ui.candidates.completed && !app.algorithm_ui.candidates.loading
    });
    app.read_with(&*cx, |app, _| {
        let status = app.algorithm_ui.code_memory_status.as_ref().unwrap();
        assert!(!status.available);
        let lookup = &app.algorithm_ui.candidates;
        assert_eq!(lookup.memory_hits, 0);
        assert!(lookup.local_hits >= 1);
        assert!(lookup
            .provider_error
            .as_deref()
            .is_some_and(|error| error.contains("未找到 codebase-memory-mcp")));
        assert!(lookup
            .candidates
            .iter()
            .all(|item| item.source == CandidateSource::Local));
        assert_eq!(
            lookup.candidates[0].candidate.path,
            "code/diffusion_fallback.py"
        );
        assert_eq!(lookup.candidates[0].candidate.start, 3);
        assert!(lookup.candidates[0].candidate.reason.contains("diffuse"));
    });
    assert!(cx.debug_bounds("algorithm-candidates-error").is_some());
    click(cx, "algorithm-candidate-0");
    app.read_with(&*cx, |app, _| {
        let document = app
            .document
            .as_ref()
            .expect("fallback candidate should open");
        assert_eq!(app.center_view, CenterView::Document);
        assert_eq!(document.path, "code/diffusion_fallback.py");
        assert_eq!(document.line, 3);
        assert!(document.error.is_none());
    });
    close_experiment_app(cx, &app);
}

#[gpui::test]
fn algorithms_code_memory_rejects_stale_results_after_selection_change(cx: &mut TestAppContext) {
    let Some(node) = code_memory_node() else {
        eprintln!("skipping GPUI code-memory stale test: node is required");
        return;
    };
    let fixture = setup_algorithm_project();
    fs::write(
        fixture.project.join("code/related.py"),
        "\"\"\"Related kernel.\"\"\"\n\ndef run():\n    return 1\n",
    )
    .unwrap();
    let script = write_gpui_code_memory_server(fixture._temp.path());
    let log = fixture._temp.path().join("gpui-code-memory.ndjson");
    let memory = Arc::new(CodeMemory::with_launch(
        node,
        vec![script.display().to_string()],
        vec![
            ("HERON_GPUI_MCP_LOG".to_string(), log.display().to_string()),
            ("HERON_GPUI_MCP_DELAY_MS".to_string(), "0".to_string()),
        ],
    ));
    let project = fixture.project.clone();
    let data = fixture.data.clone();
    let (app, cx) = cx.add_window_view(move |_, cx| {
        HeronApp::new_with_code_memory(Some(project), data, memory, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    enter_algorithms_view(cx, &app);
    pump_visual_until(cx, &app, |app| {
        app.algorithm_ui.code_memory_status.is_some()
    });
    app.update(cx, |app, cx| app.lookup_algorithm_candidates(cx));
    let (generation, request) = app.read_with(&*cx, |app, _| {
        assert!(app.algorithm_ui.candidates.loading);
        assert_eq!(
            app.algorithm_ui.candidates.module_id.as_deref(),
            Some("code/ddpm.py")
        );
        (app.algorithm_generation, app.algorithm_ui.candidate_request)
    });
    app.update(cx, |app, cx| {
        app.select_algorithm_module("code/partial.py", cx);
    });
    app.update(cx, |app, _| {
        let stale = CandidateLookupResult {
            candidates: Vec::new(),
            provider_error: Some("stale".to_string()),
            memory_hits: 0,
            local_hits: 0,
        };
        assert!(!app.apply_algorithm_candidates_result(
            generation.wrapping_sub(1),
            request,
            "code/ddpm.py",
            stale,
        ));
        let stale = CandidateLookupResult {
            candidates: Vec::new(),
            provider_error: Some("stale".to_string()),
            memory_hits: 0,
            local_hits: 0,
        };
        assert!(!app.apply_algorithm_candidates_result(
            generation,
            request,
            "code/ddpm.py",
            stale,
        ));
        assert!(app.algorithm_ui.candidates.provider_error.is_none());
    });
    cx.run_until_parked();
    wait_code_memory_log(&log, |entries| {
        entries
            .iter()
            .any(|entry| entry["event"] == "tool" && entry["name"] == "search_graph")
    });
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(25));
        cx.run_until_parked();
    }
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.algorithm_ui.selected_id.as_deref(),
            Some("code/partial.py")
        );
        assert!(app.algorithm_ui.candidates.module_id.is_none());
        assert!(app.algorithm_ui.candidates.candidates.is_empty());
    });

    clear_code_memory_log(&log);
    app.update(cx, |app, _| app.reset_algorithms_for_project());
    let stopped = wait_code_memory_log(&log, |entries| {
        entries.iter().any(|entry| entry["event"] == "exit")
    });
    assert!(!stopped.iter().any(|entry| entry["event"] == "start"));
    close_experiment_app(cx, &app);
}

#[gpui::test]
fn inspector_multiline_existing_note_opens_without_rewriting(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    file.links[0].note = "第一行\n第二行".to_string();
    let yaml = links_yaml(&file).unwrap();
    fs::write(fixture.project.join(LINKS_PATH), &yaml).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    let revision_before = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });
    click(cx, "link-edit-lnk_noise");
    app.read_with(&*cx, |app, _| {
        let Some(InspectorEdit::Link { note, .. }) = app.inspector_edit.as_ref() else {
            panic!("link editor should open for multiline note");
        };
        assert_eq!(note, "第一行\n第二行");
    });
    click(cx, "link-edit-cancel");
    app.read_with(&*cx, |app, _| {
        let link = &app.session.as_ref().unwrap().registry().file.links[0];
        assert_eq!(link.note, "第一行\n第二行");
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml.as_bytes()
    );
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn inspector_dirty_edit_blocks_navigation_and_preserves_draft(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    let mut extra_region = file.regions[0].clone();
    extra_region.id = "reg_other".to_string();
    extra_region.label = "其他区域".to_string();
    file.regions.push(extra_region);
    let mut extra_link = file.links[0].clone();
    extra_link.id = "lnk_other".to_string();
    extra_link.note = "另一条批注".to_string();
    extra_link.role = Role::Assumes;
    file.links.push(extra_link);
    fs::write(fixture.project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();

    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    let revision_before = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });

    click(cx, "link-edit-lnk_noise");
    cx.simulate_input("未保存草稿");
    click(cx, "link-role-3");
    assert_link_draft(&app, cx, "未保存草稿", Role::Caveat);

    click(cx, "link-edit-lnk_noise");
    assert_link_draft(&app, cx, "未保存草稿", Role::Caveat);

    click(cx, "link-note-input");
    for shortcut in ["ctrl-p", "ctrl-k", "ctrl-t"] {
        cx.simulate_keystrokes(shortcut);
        cx.run_until_parked();
        app.read_with(&*cx, |app, _| {
            assert!(!app.search_open);
            assert!(!app.search_loading);
        });
        assert_dirty_link_draft(&app, cx, "未保存草稿", Role::Caveat);
    }

    app.update_in(cx, |app, _, _| {
        assert!(!app.open_search(SearchMode::QuickOpen));
    });
    assert_dirty_link_draft(&app, cx, "未保存草稿", Role::Caveat);

    for selector in ["btn-quick-open", "btn-search"] {
        click(cx, selector);
        app.read_with(&*cx, |app, _| assert!(!app.search_open));
        assert_dirty_link_draft(&app, cx, "未保存草稿", Role::Caveat);
    }

    for selector in ["btn-undo", "btn-redo", "btn-import", "btn-reload"] {
        click(cx, selector);
        app.read_with(&*cx, |app, _| {
            assert_eq!(
                app.session.as_ref().unwrap().state().registry_revision,
                revision_before
            );
        });
        assert_eq!(
            fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
            yaml_before
        );
        assert_dirty_link_draft(&app, cx, "未保存草稿", Role::Caveat);
    }

    for selector in [
        "region-reg_other",
        "link-lnk_other",
        "link-edit-lnk_other",
        "region-edit",
        "region-delete",
        "region-duplicate",
        "link-disconnect-lnk_noise",
    ] {
        click(cx, selector);
        app.read_with(&*cx, |app, _| {
            assert_eq!(app.selected_region.as_deref(), Some("reg_noise"));
            assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
            assert_eq!(
                app.session.as_ref().unwrap().registry().file.regions.len(),
                2
            );
            assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 2);
            assert_eq!(
                app.session.as_ref().unwrap().state().registry_revision,
                revision_before
            );
        });
        assert_dirty_link_draft(&app, cx, "未保存草稿", Role::Caveat);
    }

    click(cx, "btn-edit");
    app.read_with(&*cx, |app, _| assert!(!app.editing));
    assert_dirty_link_draft(&app, cx, "未保存草稿", Role::Caveat);

    app.update(cx, |app, cx| app.open_document("src/train.py", cx));
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.document.as_ref().map(|document| document.path.as_str()),
            Some("theory/ddpm.md")
        );
    });
    assert_dirty_link_draft(&app, cx, "未保存草稿", Role::Caveat);
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    click(cx, "link-edit-cancel");
    app.read_with(&*cx, |app, _| {
        assert!(app.inspector_edit.is_none());
        assert!(app.status.message.contains("已取消编辑"));
        let link = app
            .session
            .as_ref()
            .unwrap()
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert!(link.note.is_empty());
        assert_eq!(link.role, Role::Implements);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    click(cx, "btn-quick-open");
    app.read_with(&*cx, |app, _| {
        assert!(app.search_open);
        assert_eq!(app.search_mode, SearchMode::QuickOpen);
    });
    app.update(cx, |app, cx| app.close_search(None, cx));
    app.update(cx, |app, cx| app.open_document("src/train.py", cx));
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.document.as_ref().map(|document| document.path.as_str()),
            Some("src/train.py")
        );
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn inspector_reopening_same_record_keeps_draft_and_saves(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    let revision_before = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });

    click(cx, "link-edit-lnk_noise");
    cx.simulate_input("第一版草稿");
    click(cx, "link-role-2");
    click(cx, "link-note-input");
    click(cx, "link-edit-lnk_noise");
    app.read_with(&*cx, |app, _| {
        let Some(InspectorEdit::Link {
            note,
            role,
            original_note,
            original_role,
            ..
        }) = app.inspector_edit.as_ref()
        else {
            panic!("link editor should remain open");
        };
        assert_eq!(note, "第一版草稿");
        assert_eq!(*role, Role::Validates);
        assert!(original_note.is_empty());
        assert_eq!(*original_role, Role::Implements);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    click(cx, "link-edit-save");
    app.read_with(&*cx, |app, _| {
        let link = &app.session.as_ref().unwrap().registry().file.links[0];
        assert_eq!(link.note, "第一版草稿");
        assert_eq!(link.role, Role::Validates);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 1
        );
        assert!(app.inspector_edit.is_none());
        assert!(app.status.message.contains("已更新关联批注"));
    });

    click(cx, "btn-quick-open");
    app.read_with(&*cx, |app, _| assert!(app.search_open));
    app.update(cx, |app, cx| app.close_search(None, cx));

    click(cx, "region-edit");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("草稿区域");
    click(cx, "region-edit-summary");
    cx.simulate_input("草稿摘要");
    click(cx, "region-kind-2");
    click(cx, "region-color-2");
    app.update_in(cx, |app, window, cx| {
        app.start_region_edit("reg_noise".to_string(), window, cx);
    });
    app.read_with(&*cx, |app, _| {
        let Some(InspectorEdit::Region {
            label,
            summary,
            kind,
            color,
            original_label,
            original_summary,
            original_kind,
            original_color,
            error,
            ..
        }) = app.inspector_edit.as_ref()
        else {
            panic!("region editor should remain open");
        };
        assert_eq!(label, "草稿区域");
        assert_eq!(summary, "草稿摘要");
        assert_eq!(*kind, RegionKind::Derivation);
        assert_eq!(*color, Some(2));
        assert_eq!(original_label, "预测噪声");
        assert!(original_summary.is_empty());
        assert_eq!(*original_kind, RegionKind::Objective);
        assert_eq!(*original_color, Some(0));
        assert!(error.is_none());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 1
        );
    });

    click(cx, "region-edit-save");
    app.read_with(&*cx, |app, _| {
        let region = &app.session.as_ref().unwrap().registry().file.regions[0];
        assert_eq!(region.label, "草稿区域");
        assert_eq!(region.summary, "草稿摘要");
        assert_eq!(region.kind, RegionKind::Derivation);
        assert_eq!(region.color, Some(2));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 2
        );
        assert!(app.inspector_edit.is_none());
        assert!(app.status.message.contains("已更新区域"));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

fn assert_dirty_link_draft(
    app: &Entity<HeronApp>,
    cx: &VisualTestContext,
    expected_note: &str,
    expected_role: Role,
) {
    assert_link_draft(app, cx, expected_note, expected_role);
    app.read_with(cx, |app, _| {
        assert!(app.status.tone == Tone::Warn);
        assert!(app.status.message.contains("未保存修改"));
        assert!(app.status.message.contains("已保留草稿"));
        assert!(app.status.message.contains("保存或取消"));
    });
}

fn assert_link_draft(
    app: &Entity<HeronApp>,
    cx: &VisualTestContext,
    expected_note: &str,
    expected_role: Role,
) {
    app.read_with(cx, |app, _| {
        let Some(InspectorEdit::Link { note, role, .. }) = app.inspector_edit.as_ref() else {
            panic!("dirty link draft should remain open");
        };
        assert_eq!(note, expected_note);
        assert_eq!(*role, expected_role);
    });
}

const MENU_ACTIONS: [&str; 5] = [
    "desk-code-block",
    "desk-return",
    "btn-undo",
    "btn-redo",
    "desk-lines",
];

const INLINE_ACTIONS: [(&str, &str); 4] = [
    ("desk-unpair", "desk-inline-unpair"),
    ("desk-note-edit", "desk-inline-note"),
    ("desk-rewire", "desk-inline-replace"),
    ("desk-disconnect", "desk-inline-disconnect"),
];

#[track_caller]
fn click_bounds(cx: &mut VisualTestContext, selector: &'static str) {
    let Some(bounds) = cx.debug_bounds(selector) else {
        panic!("missing bounds for {selector}");
    };
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

#[track_caller]
pub(super) fn click(cx: &mut VisualTestContext, selector: &'static str) {
    if cx.debug_bounds(selector).is_none() {
        if MENU_ACTIONS.contains(&selector) && cx.debug_bounds("desk-more").is_some() {
            click_bounds(cx, "desk-more");
        } else if let Some((_, item)) = INLINE_ACTIONS.iter().find(|(name, _)| *name == selector) {
            click_bounds(cx, "desk-actions");
            return click_bounds(cx, item);
        }
    }
    click_bounds(cx, selector);
}

#[track_caller]
fn click_inside(cx: &mut VisualTestContext, selector: &'static str, container: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing bounds for {selector}"));
    let clip = cx
        .debug_bounds(container)
        .unwrap_or_else(|| panic!("missing bounds for {container}"));
    assert!(
        bounds.left() >= clip.left()
            && bounds.right() <= clip.right()
            && bounds.top() >= clip.top()
            && bounds.bottom() <= clip.bottom(),
        "{selector} at {bounds:?} is clipped by {container} at {clip:?}"
    );
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

fn assert_layout(cx: &mut VisualTestContext, width: f32, height: f32) {
    let root = cx.debug_bounds("heron-root").expect("root bounds");
    assert_eq!(root.size.width, px(width));
    assert_eq!(root.size.height, px(height));
    for selector in [
        "btn-open-project",
        "btn-undo",
        "btn-redo",
        "btn-import",
        "btn-export",
        "btn-reload",
        "region-reg_noise",
        "region-edit",
        "region-duplicate",
        "link-lnk_noise",
        "link-edit-lnk_noise",
        "region-label",
        "status-message",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector} at {width}x{height}"));
        assert!(bounds.size.width > px(0.), "{selector} has zero width");
        assert!(bounds.size.height > px(0.), "{selector} has zero height");
        assert!(bounds.origin.x >= root.origin.x, "{selector} escapes left");
        assert!(bounds.origin.y >= root.origin.y, "{selector} escapes top");
        assert!(bounds.right() <= root.right(), "{selector} escapes right");
        assert!(
            bounds.bottom() <= root.bottom(),
            "{selector} escapes bottom"
        );
    }
}

const EXPERIMENT_MANIFEST: &str = r#"schema_version: "0.1"
id: test-suite
name: Test suite
version: "0.1.0"
runner:
  kind: python
  entry: experiments/runner.py
  timeout_seconds: 20
parameters:
  value:
    type: integer
    default: 7
    minimum: 1
    maximum: 100
  mode:
    type: enum
    default: fast
    options: [fast, slow, fail]
outputs:
  - { name: data, format: json }
validation:
  checks:
    - { metric: answer, op: eq, value: 21 }
"#;

const EXPERIMENT_RUNNER: &str = r#"
import argparse
import json
import sys
import time
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--config", required=True)
parser.add_argument("--output", required=True)
args = parser.parse_args()
config = json.loads(Path(args.config).read_text(encoding="utf-8"))
value = int(config["parameters"]["value"])
mode = config["parameters"].get("mode", "fast")
output = Path(args.output)
(output / "artifacts").mkdir(parents=True, exist_ok=True)
if mode == "slow":
    with (output / "events.jsonl").open("w", encoding="utf-8") as events:
        for index in range(2000):
            events.write(json.dumps({"seq": index, "ts": float(index), "type": "progress", "progress": min(1.0, index / 2000), "message": f"tick {index}"}) + "\n")
            events.flush()
            time.sleep(0.05)
    print("slow runner done")
else:
    with (output / "events.jsonl").open("w", encoding="utf-8") as events:
        events.write(json.dumps({"seq": 0, "ts": 1.0, "type": "progress", "progress": 0.25, "message": "starting"}) + "\n")
        events.write(json.dumps({"seq": 1, "ts": 2.0, "type": "progress", "progress": 1.0, "message": "complete"}) + "\n")
    (output / "artifacts" / "data.json").write_bytes((json.dumps({"value": value}) + "\n").encode("utf-8"))
    (output / "result.json").write_text(
        json.dumps({"metrics": {"answer": value * 3}, "artifacts": [{"name": "data", "path": "artifacts/data.json"}]}),
        encoding="utf-8",
    )
    print("experiment stdout")
    print("experiment stderr", file=sys.stderr)
"#;

fn setup_experiment_project() -> Fixture {
    let fixture = setup_project();
    fs::create_dir_all(fixture.project.join("experiments")).unwrap();
    fs::create_dir_all(&fixture.data).unwrap();
    fs::write(
        fixture.project.join("experiments/experiment.yaml"),
        EXPERIMENT_MANIFEST,
    )
    .unwrap();
    fs::write(
        fixture.project.join("experiments/runner.py"),
        EXPERIMENT_RUNNER,
    )
    .unwrap();
    fixture
}

const EXPERIMENT_FILE_MANIFEST: &str = r#"schema_version: "0.1"
id: file-suite
name: File suite
version: "0.1.0"
runner:
  kind: python
  entry: experiments/runner.py
  timeout_seconds: 20
parameters:
  dataset:
    type: file
    format: csv
outputs:
  - { name: summary, format: json }
validation:
  checks:
    - { metric: rows, op: eq, value: 2 }
"#;

const EXPERIMENT_FILE_RUNNER: &str = r#"
import argparse
import csv
import json
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--config", required=True)
parser.add_argument("--output", required=True)
args = parser.parse_args()
config = json.loads(Path(args.config).read_text(encoding="utf-8"))
output = Path(args.output)
source = output / config["parameters"]["dataset"]
with source.open(encoding="utf-8", newline="") as handle:
    rows = list(csv.DictReader(handle))
(output / "artifacts").mkdir(parents=True, exist_ok=True)
(output / "artifacts" / "summary.json").write_bytes(
    (json.dumps({"rows": len(rows), "dataset": config["parameters"]["dataset"]}) + "\n").encode("utf-8")
)
(output / "result.json").write_text(
    json.dumps({
        "metrics": {"rows": len(rows)},
        "artifacts": [{"name": "summary", "path": "artifacts/summary.json"}],
    }),
    encoding="utf-8",
)
"#;

fn setup_file_experiment_project() -> Fixture {
    let fixture = setup_experiment_project();
    fs::write(
        fixture.project.join("experiments/experiment.yaml"),
        EXPERIMENT_FILE_MANIFEST,
    )
    .unwrap();
    fs::write(
        fixture.project.join("experiments/runner.py"),
        EXPERIMENT_FILE_RUNNER,
    )
    .unwrap();
    fixture
}

fn find_experiment_python() -> Option<PathBuf> {
    let explicit = std::env::var_os("HERON_TEST_PYTHON").map(PathBuf::from);
    let mut candidates = Vec::new();
    if let Some(path) = explicit.clone() {
        candidates.push(path);
    }
    if let Some(value) = std::env::var_os("HERON_PYTHON") {
        candidates.push(PathBuf::from(value));
    }
    if let Some(found) = heron_exec::find_python_on_path() {
        candidates.push(found);
    }
    for name in ["python3", "python"] {
        candidates.push(PathBuf::from(name));
    }
    if let Ok(output) = Command::new("uv").args(["python", "find"]).output() {
        if output.status.success() {
            let found = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !found.is_empty() {
                candidates.push(PathBuf::from(found));
            }
        }
    }
    let found = candidates.into_iter().find(|candidate| {
        Command::new(candidate)
            .args([
                "-c",
                "import sys; raise SystemExit(0 if sys.version_info >= (3, 9) else 1)",
            ])
            .output()
            .is_ok_and(|output| output.status.success())
    });
    if found.is_none() {
        if let Some(explicit) = explicit {
            panic!(
                "HERON_TEST_PYTHON is not a working Python 3.9+: {}",
                explicit.display()
            );
        }
    }
    found
}

fn open_experiment_window<'a>(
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

fn pump_experiment_until(
    cx: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    mut predicate: impl FnMut(&HeronApp) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        cx.run_until_parked();
        if app.read_with(&*cx, |app, _| predicate(app)) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for experiment background work"
        );
        cx.executor().advance_clock(Duration::from_millis(150));
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn enter_experiments_view(cx: &mut VisualTestContext, app: &Entity<HeronApp>) {
    click(cx, "btn-view-experiments");
    pump_experiment_until(cx, app, |app| {
        app.center_view == CenterView::Experiments
            && app.experiment_ui.config_loaded
            && !app.experiment_ui.config_loading
            && app.experiment_ui.runs_loaded
            && !app.experiment_ui.runs_loading
    });
}

fn configure_python_and_probe(cx: &mut VisualTestContext, app: &Entity<HeronApp>, python: &Path) {
    click(cx, "experiment-python-input");
    let path = python.to_string_lossy().to_string();
    app.update_in(cx, |app, window, cx| {
        app.experiment_replace_input_range(Some(0..0), &path, window, cx);
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.experiment_ui.python_input, path);
        assert_eq!(
            app.experiment_ui.active_field,
            Some(super::experiments::ExperimentField::PythonPath)
        );
    });
    click(cx, "experiment-env-probe");
    pump_experiment_until(cx, app, |app| {
        !app.experiment_ui.environment_loading
            && !app.experiment_ui.environment_dirty
            && app.experiment_ui.environment_error.is_none()
            && app
                .experiment_ui
                .environment
                .as_ref()
                .is_some_and(|environment| {
                    matches!(
                        environment.state,
                        EnvironmentState::Ready | EnvironmentState::NotApplicable
                    )
                })
    });
    app.read_with(&*cx, |app, _| {
        let environment = app
            .experiment_ui
            .environment
            .as_ref()
            .expect("environment probe");
        let interpreter = environment.interpreter.as_ref().expect("interpreter");
        assert_eq!(interpreter.path, path);
    });
}

fn close_experiment_app(cx: &mut VisualTestContext, app: &Entity<HeronApp>) {
    app.update(cx, |app, _| {
        if let Some(mut session) = app.session.take() {
            session.close().expect("close experiment session");
        }
    });
}

fn assert_experiment_bounds(cx: &mut VisualTestContext, width: f32, height: f32) {
    let root = cx.debug_bounds("heron-root").expect("root bounds");
    assert_eq!(root.size.width, px(width));
    assert_eq!(root.size.height, px(height));
    for selector in [
        "experiments-panel",
        "experiment-header",
        "experiment-env-probe",
        "experiment-env-pick",
        "experiment-env-save",
        "experiment-run",
        "experiment-cancel",
        "experiment-env-state",
        "experiment-python-input",
        "experiment-interpreter",
        "experiment-param-value",
        "experiment-param-mode",
        "experiment-param-mode-option-0",
        "experiment-param-mode-option-1",
        "experiment-history",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector} at {width}x{height}"));
        assert!(bounds.size.width > px(0.), "{selector} has zero width");
        assert!(bounds.size.height > px(0.), "{selector} has zero height");
        assert!(bounds.origin.x >= root.origin.x, "{selector} escapes left");
        assert!(bounds.origin.y >= root.origin.y, "{selector} escapes top");
        assert!(bounds.right() <= root.right(), "{selector} escapes right");
        assert!(
            bounds.bottom() <= root.bottom(),
            "{selector} escapes bottom"
        );
    }
}

#[gpui::test]
fn experiments_view_renders_config_environment_and_parameters_at_both_sizes(
    cx: &mut TestAppContext,
) {
    let fixture = setup_experiment_project();
    let (app, cx) = open_experiment_window(cx, &fixture);
    enter_experiments_view(cx, &app);
    pump_experiment_until(cx, &app, |app| {
        !app.experiment_ui.environment_loading && app.experiment_ui.environment.is_some()
    });
    app.read_with(&*cx, |app, _| {
        let config = app
            .experiment_ui
            .config
            .as_ref()
            .expect("experiment config");
        assert_eq!(config.experiment_name, "Test suite");
        assert_eq!(config.experiment_id, "test-suite");
        assert_eq!(config.runner_kind, "python");
        assert_eq!(config.parameters.len(), 2);
        assert_eq!(app.experiment_ui.parameters.len(), 2);
        let value = app
            .experiment_ui
            .parameters
            .iter()
            .find(|parameter| parameter.name == "value")
            .expect("value parameter");
        assert_eq!(value.text, "7");
        let mode = app
            .experiment_ui
            .parameters
            .iter()
            .find(|parameter| parameter.name == "mode")
            .expect("mode parameter");
        assert_eq!(mode.enum_value.as_deref(), Some("fast"));
    });

    assert_experiment_bounds(cx, 1440., 900.);
    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    assert_experiment_bounds(cx, 960., 640.);

    click(cx, "btn-view-document");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Document);
        assert!(app.experiment_ui.active_field.is_none());
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("experiments-panel").is_none());
    assert!(cx.debug_bounds("region-edit").is_some());
    close_experiment_app(cx, &app);
}

#[gpui::test]
fn experiment_parameter_validation_blocks_invalid_runs(cx: &mut TestAppContext) {
    let fixture = setup_experiment_project();
    let (app, cx) = open_experiment_window(cx, &fixture);
    enter_experiments_view(cx, &app);
    click(cx, "experiment-param-value");
    app.update_in(cx, |app, window, cx| {
        app.experiment_replace_input_range(Some(0..1), "0", window, cx);
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        let value = app
            .experiment_ui
            .parameters
            .iter()
            .find(|parameter| parameter.name == "value")
            .unwrap();
        assert_eq!(value.text, "0");
        assert!(app.experiment_ui.validation_error.is_none());
    });

    click(cx, "experiment-run");
    app.read_with(&*cx, |app, _| {
        let error = app
            .experiment_ui
            .validation_error
            .as_deref()
            .expect("validation error");
        assert!(error.contains("value"), "{error}");
        assert!(error.contains("范围"), "{error}");
        assert!(app.experiment_ui.runs.is_empty());
        assert!(app.experiment_ui.active_run_id.is_none());
        assert!(!app.experiment_ui.starting);
        let value = app
            .experiment_ui
            .parameters
            .iter()
            .find(|parameter| parameter.name == "value")
            .unwrap();
        assert_eq!(value.error.as_deref(), Some("整数超出允许范围"));
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .experiment_context()
            .list_runs()
            .unwrap()
            .is_empty());
    });
    assert!(cx.debug_bounds("experiment-validation-error").is_some());
    assert!(cx.debug_bounds("experiment-param-value-error").is_some());

    click(cx, "experiment-param-value");
    app.update_in(cx, |app, window, cx| {
        app.experiment_replace_input_range(Some(0..1), "abc", window, cx);
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(app.experiment_ui.validation_error.is_none());
        let value = app
            .experiment_ui
            .parameters
            .iter()
            .find(|parameter| parameter.name == "value")
            .unwrap();
        assert_eq!(value.text, "abc");
        assert!(value.error.is_none());
    });

    click(cx, "experiment-run");
    app.read_with(&*cx, |app, _| {
        let error = app
            .experiment_ui
            .validation_error
            .as_deref()
            .expect("validation error");
        assert!(error.contains("value"), "{error}");
        assert!(error.contains("有效整数"), "{error}");
        assert!(app.experiment_ui.runs.is_empty());
        assert!(app.experiment_ui.active_run_id.is_none());
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .experiment_context()
            .list_runs()
            .unwrap()
            .is_empty());
    });
    close_experiment_app(cx, &app);
}

#[gpui::test]
fn experiment_file_parameter_selection_and_run_flow(cx: &mut TestAppContext) {
    let Some(python) = find_experiment_python() else {
        eprintln!("skipping file-parameter UI test: no real Python 3.9+ found");
        return;
    };
    let fixture = setup_file_experiment_project();
    let source = fixture._temp.path().join("dataset.csv");
    let bytes = b"name,value\na,1\nb,2\n";
    fs::write(&source, bytes).unwrap();
    let (app, cx) = open_experiment_window(cx, &fixture);
    enter_experiments_view(cx, &app);
    configure_python_and_probe(cx, &app, &python);
    app.read_with(&*cx, |app, _| {
        let draft = app
            .experiment_ui
            .parameters
            .iter()
            .find(|parameter| parameter.name == "dataset")
            .expect("file parameter");
        assert!(draft.file_value.is_none());
        assert!(draft.file_label.is_none());
    });

    click(cx, "experiment-run");
    app.read_with(&*cx, |app, _| {
        let error = app
            .experiment_ui
            .validation_error
            .as_deref()
            .expect("missing file validation error");
        assert!(error.contains("dataset"), "{error}");
        assert!(error.contains("请选择文件"), "{error}");
        assert!(app.experiment_ui.runs.is_empty());
        assert!(app.experiment_ui.active_run_id.is_none());
    });
    assert!(cx.debug_bounds("experiment-param-dataset-error").is_some());

    let selection = app.read_with(&*cx, |app, _| {
        app.session
            .as_ref()
            .expect("project session")
            .experiment_context()
            .stage_file_parameter("dataset", &source)
            .unwrap()
    });
    let expected_value = selection.value.clone();
    let expected_sha = selection.sha256.clone();
    let expected_label = format!("dataset.csv · {} B", bytes.len());
    app.update(cx, |app, cx| {
        let file_name = app.apply_experiment_input_selection("dataset", selection);
        assert_eq!(file_name, "dataset.csv");
        cx.notify();
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        let draft = app
            .experiment_ui
            .parameters
            .iter()
            .find(|parameter| parameter.name == "dataset")
            .expect("file parameter");
        assert_eq!(draft.file_value.as_deref(), Some(expected_value.as_str()));
        assert_eq!(draft.file_label.as_deref(), Some(expected_label.as_str()));
        assert!(draft.error.is_none());
        assert!(app.experiment_ui.validation_error.is_none());
    });
    for selector in [
        "experiment-param-dataset",
        "experiment-param-dataset-select",
    ] {
        assert!(
            cx.debug_bounds(selector).is_some(),
            "missing bounds for {selector}"
        );
    }

    click(cx, "experiment-run");
    let run_id = app.read_with(&*cx, |app, _| {
        assert!(
            app.experiment_ui.start_error.is_none(),
            "start failed: {:?}",
            app.experiment_ui.start_error
        );
        app.experiment_ui
            .active_run_id
            .clone()
            .expect("active run after file selection")
    });
    pump_experiment_until(cx, &app, |app| {
        app.experiment_ui.active_run_id.is_none()
            && app
                .experiment_ui
                .runs
                .iter()
                .any(|run| run.id == run_id && run.status == "succeeded")
            && app
                .experiment_ui
                .selected_run
                .as_ref()
                .is_some_and(|run| run.id == run_id && run.status == "succeeded")
            && app.experiment_ui.detail_for_run_id.as_deref() == Some(run_id.as_str())
            && !app.experiment_ui.detail_loading
    });
    app.read_with(&*cx, |app, _| {
        let run = app.experiment_ui.selected_run.as_ref().unwrap();
        assert_eq!(run.validation_status, "passed");
        assert_eq!(
            run.parameters["dataset"],
            serde_json::json!("inputs/dataset-dataset.csv")
        );
        assert_eq!(app.experiment_ui.metrics[0].name, "rows");
        assert_eq!(app.experiment_ui.metrics[0].value, "2");
        let run_dir = PathBuf::from(&run.run_dir);
        assert_eq!(
            fs::read(run_dir.join("inputs/dataset-dataset.csv")).unwrap(),
            bytes
        );
        let provenance: serde_json::Value =
            serde_json::from_slice(&fs::read(run_dir.join("provenance.json")).unwrap()).unwrap();
        assert_eq!(provenance["input_files"][0]["parameter"], "dataset");
        assert_eq!(provenance["input_files"][0]["sha256"], expected_sha);
    });
    click(cx, "experiment-artifact-summary");
    pump_experiment_until(cx, &app, |app| app.experiment_ui.artifact_preview.is_some());
    app.read_with(&*cx, |app, _| {
        let preview = app.experiment_ui.artifact_preview.as_ref().unwrap();
        let value: serde_json::Value = serde_json::from_slice(&preview.bytes).unwrap();
        assert_eq!(value["rows"], 2);
        assert_eq!(value["dataset"], "inputs/dataset-dataset.csv");
    });
    close_experiment_app(cx, &app);
}

#[gpui::test]
fn experiment_interpreter_setting_persists_after_restart_and_clears(cx: &mut TestAppContext) {
    let Some(python) = find_experiment_python() else {
        eprintln!("skipping interpreter persistence UI test: no real Python 3.9+ found");
        return;
    };
    let fixture = setup_experiment_project();
    let (app, cx) = open_experiment_window(cx, &fixture);
    enter_experiments_view(cx, &app);
    pump_experiment_until(cx, &app, |app| {
        !app.experiment_ui.environment_loading && app.experiment_ui.environment.is_some()
    });
    let python_text = python.to_string_lossy().to_string();
    click(cx, "experiment-python-input");
    app.update_in(cx, |app, window, cx| {
        app.experiment_replace_input_range(Some(0..0), &python_text, window, cx);
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.experiment_ui.python_input, python_text);
        assert_eq!(app.experiment_ui.saved_python, None);
        assert!(app.experiment_ui.environment_dirty);
    });
    assert!(cx.debug_bounds("experiment-env-stale").is_some());
    assert!(cx.debug_bounds("experiment-env-save").is_some());
    click(cx, "experiment-env-save");
    pump_experiment_until(cx, &app, |app| {
        !app.experiment_ui.environment_loading
            && app.experiment_ui.saved_python.as_deref() == Some(python_text.as_str())
            && !app.experiment_ui.environment_dirty
            && app
                .experiment_ui
                .environment
                .as_ref()
                .is_some_and(|environment| environment.state == EnvironmentState::Ready)
    });
    app.read_with(&*cx, |app, _| {
        assert!(
            app.status.message.contains("已保存解释器"),
            "{}",
            app.status.message
        );
        assert!(app.experiment_ui.environment_error.is_none());
    });
    assert!(cx.debug_bounds("experiment-env-stored").is_some());
    assert!(cx.debug_bounds("experiment-env-clear").is_some());
    let config: serde_json::Value =
        serde_json::from_slice(&fs::read(fixture.data.join("config.json")).unwrap()).unwrap();
    assert_eq!(config["python"], serde_json::json!(python_text));

    app.update(cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
    let (reopened, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    enter_experiments_view(cx, &reopened);
    pump_experiment_until(cx, &reopened, |app| {
        !app.experiment_ui.environment_loading
            && app
                .experiment_ui
                .environment
                .as_ref()
                .and_then(|environment| environment.interpreter.as_ref())
                .is_some_and(|interpreter| {
                    interpreter.source == heron_exec::InterpreterSource::Stored
                        && interpreter.path == python_text
                })
    });
    reopened.read_with(&*cx, |app, _| {
        assert_eq!(app.experiment_ui.python_input, python_text);
        assert_eq!(
            app.experiment_ui.saved_python.as_deref(),
            Some(python_text.as_str())
        );
        assert!(!app.experiment_ui.environment_dirty);
    });
    assert!(cx.debug_bounds("experiment-env-stored").is_some());

    click(cx, "experiment-env-clear");
    pump_experiment_until(cx, &reopened, |app| {
        !app.experiment_ui.environment_loading
            && app.experiment_ui.saved_python.is_none()
            && app.experiment_ui.python_input.is_empty()
    });
    reopened.read_with(&*cx, |app, _| {
        assert!(
            app.status.message.contains("已清除"),
            "{}",
            app.status.message
        );
        assert!(app
            .experiment_ui
            .environment
            .as_ref()
            .and_then(|environment| environment.interpreter.as_ref())
            .is_none_or(|interpreter| {
                interpreter.source != heron_exec::InterpreterSource::Stored
            }));
    });
    let config: serde_json::Value =
        serde_json::from_slice(&fs::read(fixture.data.join("config.json")).unwrap()).unwrap();
    assert!(config.get("python").is_none());
    close_experiment_app(cx, &reopened);
}

#[gpui::test]
fn experiment_fast_run_shows_metrics_artifact_events_and_logs(cx: &mut TestAppContext) {
    let Some(python) = find_experiment_python() else {
        eprintln!("skipping experiment fast-run UI test: no real Python 3.9+ found");
        return;
    };
    let fixture = setup_experiment_project();
    let (app, cx) = open_experiment_window(cx, &fixture);
    enter_experiments_view(cx, &app);
    configure_python_and_probe(cx, &app, &python);

    click(cx, "experiment-run");
    let run_id = app.read_with(&*cx, |app, _| {
        assert!(
            app.experiment_ui.start_error.is_none(),
            "start failed: {:?}",
            app.experiment_ui.start_error
        );
        app.experiment_ui
            .active_run_id
            .clone()
            .expect("active run after start")
    });
    pump_experiment_until(cx, &app, |app| {
        app.experiment_ui.active_run_id.is_none()
            && app
                .experiment_ui
                .runs
                .iter()
                .any(|run| run.id == run_id && run.status == "succeeded")
            && app
                .experiment_ui
                .selected_run
                .as_ref()
                .is_some_and(|run| run.id == run_id && run.status == "succeeded")
            && app.experiment_ui.detail_for_run_id.as_deref() == Some(run_id.as_str())
            && !app.experiment_ui.detail_loading
    });

    app.read_with(&*cx, |app, _| {
        let ui = &app.experiment_ui;
        let run = ui.selected_run.as_ref().expect("selected run");
        assert_eq!(run.id, run_id);
        assert_eq!(run.status, "succeeded");
        assert_eq!(run.validation_status, "passed");
        assert_eq!(run.exit_code, Some(0));
        assert_eq!(run.parameters["value"], serde_json::json!(7));
        assert_eq!(run.parameters["mode"], serde_json::json!("fast"));
        assert_eq!(ui.metrics.len(), 1);
        assert_eq!(ui.metrics[0].name, "answer");
        assert_eq!(ui.metrics[0].value, "21");
        assert_eq!(ui.artifacts.len(), 1);
        assert_eq!(ui.artifacts[0].name, "data");
        assert_eq!(ui.events.len(), 2);
        assert_eq!(ui.events[0].message.as_deref(), Some("starting"));
        assert_eq!(ui.events[1].progress, Some(1.0));
        assert!(ui.stdout.contains("experiment stdout"));
        assert!(ui.stderr.contains("experiment stderr"));
        assert_eq!(ui.runs[0].id, run_id);
        assert!(
            app.status.message.contains("成功"),
            "{}",
            app.status.message
        );
    });
    for selector in [
        "experiment-detail",
        "experiment-detail-status",
        "experiment-metric-answer",
        "experiment-artifact-data",
        "experiment-event-0",
        "experiment-event-1",
        "experiment-log-stdout",
        "experiment-log-stderr",
        "experiment-run-0",
    ] {
        assert!(
            cx.debug_bounds(selector).is_some(),
            "missing bounds for {selector}"
        );
    }

    click(cx, "experiment-artifact-data");
    pump_experiment_until(cx, &app, |app| app.experiment_ui.artifact_preview.is_some());
    app.read_with(&*cx, |app, _| {
        let preview = app
            .experiment_ui
            .artifact_preview
            .as_ref()
            .expect("artifact preview");
        assert_eq!(preview.name, "data");
        assert_eq!(preview.bytes, b"{\"value\": 7}\n");
        assert!(app.experiment_ui.artifact_error.is_none());
        assert!(!app.experiment_ui.artifact_loading);
    });
    assert!(cx.debug_bounds("experiment-artifact-preview").is_some());
    close_experiment_app(cx, &app);
}

#[gpui::test]
fn experiment_partial_detail_errors_preserve_other_resources_and_recover(cx: &mut TestAppContext) {
    let Some(python) = find_experiment_python() else {
        eprintln!("skipping experiment detail recovery test: no real Python 3.9+ found");
        return;
    };
    let fixture = setup_experiment_project();
    let (app, cx) = open_experiment_window(cx, &fixture);
    enter_experiments_view(cx, &app);
    configure_python_and_probe(cx, &app, &python);

    let mut run_ids = Vec::new();
    for _ in 0..2 {
        click(cx, "experiment-run");
        let run_id = app.read_with(&*cx, |app, _| {
            assert!(
                app.experiment_ui.start_error.is_none(),
                "start failed: {:?}",
                app.experiment_ui.start_error
            );
            app.experiment_ui
                .active_run_id
                .clone()
                .expect("active run after start")
        });
        pump_experiment_until(cx, &app, |app| {
            app.experiment_ui.active_run_id.is_none()
                && app
                    .experiment_ui
                    .runs
                    .iter()
                    .any(|run| run.id == run_id && run.status == "succeeded")
                && app.experiment_ui.selected_run_id.as_deref() == Some(run_id.as_str())
                && app.experiment_ui.detail_for_run_id.as_deref() == Some(run_id.as_str())
                && !app.experiment_ui.detail_loading
        });
        run_ids.push(run_id);
    }
    let first_id = run_ids[0].clone();
    let second_id = run_ids[1].clone();
    assert_ne!(first_id, second_id);

    click(cx, "experiment-param-value");
    app.update_in(cx, |app, window, cx| {
        app.experiment_replace_input_range(Some(0..1), "42", window, cx);
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        let value = app
            .experiment_ui
            .parameters
            .iter()
            .find(|parameter| parameter.name == "value")
            .expect("value parameter");
        assert_eq!(value.text, "42");
    });

    let first_dir = fixture.data.join("runs").join(&first_id);
    let events_path = first_dir.join("events.jsonl");
    let events_hidden = first_dir.join("events.jsonl.hidden");
    fs::rename(&events_path, &events_hidden).unwrap();
    fs::create_dir(&events_path).unwrap();

    let first_row_index = app.read_with(&*cx, |app, _| {
        app.experiment_ui
            .runs
            .iter()
            .position(|run| run.id == first_id)
            .expect("first run history row")
    });
    let first_row_selector: &'static str =
        Box::leak(format!("experiment-run-{first_row_index}").into_boxed_str());
    click(cx, first_row_selector);
    pump_experiment_until(cx, &app, |app| {
        app.experiment_ui.selected_run_id.as_deref() == Some(first_id.as_str())
            && !app.experiment_ui.detail_loading
            && app.experiment_ui.detail_errors.events.is_some()
    });
    app.read_with(&*cx, |app, _| {
        let ui = &app.experiment_ui;
        assert_eq!(ui.detail_for_run_id.as_deref(), Some(first_id.as_str()));
        assert!(ui.detail_error.is_none());
        assert!(ui.detail_errors.events.is_some());
        assert!(ui.detail_errors.metrics.is_none());
        assert!(ui.detail_errors.artifacts.is_none());
        assert!(ui.detail_errors.stdout.is_none());
        assert!(ui.detail_errors.stderr.is_none());
        assert!(ui.events.is_empty());
        assert_eq!(ui.metrics.len(), 1);
        assert_eq!(ui.metrics[0].name, "answer");
        assert_eq!(ui.artifacts.len(), 1);
        assert_eq!(ui.artifacts[0].name, "data");
        assert!(ui.stdout.contains("experiment stdout"));
        assert!(ui.stderr.contains("experiment stderr"));
    });
    assert!(cx.debug_bounds("experiment-events-error").is_some());
    assert!(cx.debug_bounds("experiment-metric-answer").is_some());
    assert!(cx.debug_bounds("experiment-artifact-data").is_some());
    assert!(cx.debug_bounds("experiment-log-stdout").is_some());
    assert!(cx.debug_bounds("experiment-log-stderr").is_some());
    assert!(cx.debug_bounds("experiment-detail-retry").is_some());

    fs::remove_dir(&events_path).unwrap();
    fs::rename(&events_hidden, &events_path).unwrap();
    let stdout_path = first_dir.join("stdout.log");
    let stdout_hidden = first_dir.join("stdout.log.hidden");
    fs::rename(&stdout_path, &stdout_hidden).unwrap();
    fs::create_dir(&stdout_path).unwrap();
    click(cx, "experiment-detail-retry");
    pump_experiment_until(cx, &app, |app| {
        !app.experiment_ui.detail_loading
            && app.experiment_ui.detail_errors.events.is_none()
            && app.experiment_ui.detail_errors.stdout.is_some()
    });
    app.read_with(&*cx, |app, _| {
        let ui = &app.experiment_ui;
        assert_eq!(ui.events.len(), 2);
        assert_eq!(ui.events[0].message.as_deref(), Some("starting"));
        assert_eq!(ui.events[1].progress, Some(1.0));
        assert!(ui.stdout.is_empty());
        assert!(ui.stderr.contains("experiment stderr"));
        assert_eq!(ui.metrics.len(), 1);
        assert_eq!(ui.artifacts.len(), 1);
        assert_eq!(ui.selected_run_id.as_deref(), Some(first_id.as_str()));
    });
    assert!(cx.debug_bounds("experiment-events-error").is_none());
    assert!(cx.debug_bounds("experiment-log-stdout-error").is_some());
    assert!(cx.debug_bounds("experiment-event-0").is_some());
    assert!(cx.debug_bounds("experiment-artifact-data").is_some());
    assert!(cx.debug_bounds("experiment-detail-retry").is_some());

    fs::remove_dir(&stdout_path).unwrap();
    fs::rename(&stdout_hidden, &stdout_path).unwrap();
    click(cx, "experiment-detail-retry");
    pump_experiment_until(cx, &app, |app| {
        !app.experiment_ui.detail_loading && !app.experiment_ui.has_detail_errors()
    });
    app.read_with(&*cx, |app, _| {
        let ui = &app.experiment_ui;
        assert_eq!(ui.selected_run_id.as_deref(), Some(first_id.as_str()));
        assert_eq!(ui.detail_for_run_id.as_deref(), Some(first_id.as_str()));
        assert_eq!(ui.events.len(), 2);
        assert!(ui.stdout.contains("experiment stdout"));
        assert!(ui.stderr.contains("experiment stderr"));
        assert_eq!(ui.metrics.len(), 1);
        assert_eq!(ui.artifacts.len(), 1);
        let value = ui
            .parameters
            .iter()
            .find(|parameter| parameter.name == "value")
            .expect("value parameter");
        assert_eq!(value.text, "42");
    });
    assert!(cx.debug_bounds("experiment-detail-retry").is_none());
    assert!(cx.debug_bounds("experiment-event-1").is_some());
    assert!(cx.debug_bounds("experiment-artifact-data").is_some());
    assert!(cx.debug_bounds("experiment-log-stdout").is_some());
    close_experiment_app(cx, &app);
}

#[test]
fn experiment_detail_clear_invalidates_pending_request_and_partial_snapshot_recovers() {
    let mut ui = ExperimentUiState::default();
    ui.selected_run_id = Some("run-1".to_string());
    ui.detail_for_run_id = Some("run-1".to_string());
    ui.detail_request = 7;
    ui.artifact_request = 2;
    ui.detail_loading = true;
    ui.metrics = vec![ExperimentMetricView {
        name: "old".to_string(),
        value: "1".to_string(),
    }];
    ui.artifacts = vec![ExperimentArtifactView {
        name: "old".to_string(),
        path: "old.txt".to_string(),
        size: 1,
        sha256: "old".to_string(),
    }];
    ui.stdout = "old stdout".to_string();
    ui.stderr = "old stderr".to_string();
    ui.detail_errors.events = Some("stale error".to_string());

    ui.clear_detail_payload();

    assert_eq!(ui.detail_request, 8);
    assert_eq!(ui.artifact_request, 3);
    assert!(!ui.detail_loading);
    assert!(ui.detail_for_run_id.is_none());
    assert!(ui.metrics.is_empty());
    assert!(ui.artifacts.is_empty());
    assert!(ui.stdout.is_empty());
    assert!(ui.stderr.is_empty());
    assert!(!ui.has_detail_errors());

    ui.selected_run_id = Some("run-2".to_string());
    ui.detail_loading = true;
    ui.apply_detail_snapshot(
        "run-2",
        super::experiments::RunDetailSnapshot {
            events: Err("events unavailable".to_string()),
            metrics: Ok(vec![ExperimentMetricView {
                name: "answer".to_string(),
                value: "21".to_string(),
            }]),
            artifacts: Ok(vec![ExperimentArtifactView {
                name: "data".to_string(),
                path: "artifacts/data.json".to_string(),
                size: 42,
                sha256: "abc".to_string(),
            }]),
            stdout: Err("stdout unavailable".to_string()),
            stderr: Ok("stderr kept".to_string()),
        },
    );

    assert_eq!(ui.detail_for_run_id.as_deref(), Some("run-2"));
    assert!(!ui.detail_loading);
    assert_eq!(
        ui.detail_errors.events.as_deref(),
        Some("events unavailable")
    );
    assert_eq!(
        ui.detail_errors.stdout.as_deref(),
        Some("stdout unavailable")
    );
    assert!(ui.detail_errors.metrics.is_none());
    assert!(ui.detail_errors.artifacts.is_none());
    assert!(ui.detail_errors.stderr.is_none());
    assert!(ui.events.is_empty());
    assert_eq!(ui.metrics.len(), 1);
    assert_eq!(ui.metrics[0].value, "21");
    assert_eq!(ui.artifacts.len(), 1);
    assert_eq!(ui.artifacts[0].name, "data");
    assert!(ui.stdout.is_empty());
    assert_eq!(ui.stderr, "stderr kept");
}

#[gpui::test]
fn experiment_detail_loading_and_empty_copy_match_legacy_contract(cx: &mut TestAppContext) {
    let fixture = setup_experiment_project();
    let (app, cx) = open_experiment_window(cx, &fixture);
    enter_experiments_view(cx, &app);
    let run = ExperimentRunView {
        id: "run-empty".to_string(),
        plugin_id: "plugin-empty".to_string(),
        plugin_version: "0.1.0".to_string(),
        revision: "rev".to_string(),
        revision_kind: "git".to_string(),
        dirty: false,
        parameters: serde_json::json!({}),
        input_hash: "input-sha".to_string(),
        environment: serde_json::json!({}),
        status: "succeeded".to_string(),
        validation_status: "passed".to_string(),
        exit_code: Some(0),
        error: None,
        failure: None,
        run_dir: "runs/run-empty".to_string(),
        created_at: 1,
        started_at: Some(2),
        finished_at: Some(3),
    };
    app.update(cx, |app, cx| {
        app.experiment_ui.clear_detail_payload();
        app.experiment_ui.selected_run_id = Some(run.id.clone());
        app.experiment_ui.selected_run = Some(run.clone());
        app.experiment_ui.detail_for_run_id = Some(run.id.clone());
        app.experiment_ui.detail_loading = true;
        cx.notify();
    });
    cx.run_until_parked();
    for selector in [
        "experiment-detail-progress",
        "experiment-metrics-loading",
        "experiment-artifacts-loading",
        "experiment-events-loading",
        "experiment-logs-loading",
    ] {
        assert!(
            cx.debug_bounds(selector).is_some(),
            "missing detail loading state {selector}"
        );
    }

    app.update(cx, |app, cx| {
        app.experiment_ui.detail_loading = false;
        cx.notify();
    });
    cx.run_until_parked();
    for selector in [
        "experiment-metrics-empty",
        "experiment-artifacts-empty",
        "experiment-events-empty",
        "experiment-logs-empty",
    ] {
        assert!(
            cx.debug_bounds(selector).is_some(),
            "missing detail empty state {selector}"
        );
    }
    assert!(cx.debug_bounds("experiment-log-stdout").is_none());
    assert!(cx.debug_bounds("experiment-log-stderr").is_none());
    close_experiment_app(cx, &app);
}

#[gpui::test]
fn experiment_cancel_targets_active_run_while_viewing_history(cx: &mut TestAppContext) {
    let Some(python) = find_experiment_python() else {
        eprintln!("skipping experiment cancel UI test: no real Python 3.9+ found");
        return;
    };
    let fixture = setup_experiment_project();
    let (app, cx) = open_experiment_window(cx, &fixture);
    enter_experiments_view(cx, &app);
    configure_python_and_probe(cx, &app, &python);

    click(cx, "experiment-run");
    let first_id = app.read_with(&*cx, |app, _| {
        assert!(app.experiment_ui.start_error.is_none());
        app.experiment_ui
            .active_run_id
            .clone()
            .expect("first active run")
    });
    pump_experiment_until(cx, &app, |app| {
        app.experiment_ui.active_run_id.is_none()
            && app
                .experiment_ui
                .runs
                .iter()
                .any(|run| run.id == first_id && run.status == "succeeded")
            && app
                .experiment_ui
                .selected_run
                .as_ref()
                .is_some_and(|run| run.id == first_id && run.status == "succeeded")
            && !app.experiment_ui.detail_loading
    });

    click(cx, "experiment-param-mode-option-1");
    app.read_with(&*cx, |app, _| {
        let mode = app
            .experiment_ui
            .parameters
            .iter()
            .find(|parameter| parameter.name == "mode")
            .unwrap();
        assert_eq!(mode.enum_value.as_deref(), Some("slow"));
    });
    click(cx, "experiment-run");
    let second_id = app.read_with(&*cx, |app, _| {
        assert!(
            app.experiment_ui.start_error.is_none(),
            "second start failed: {:?}",
            app.experiment_ui.start_error
        );
        app.experiment_ui
            .active_run_id
            .clone()
            .expect("second active run")
    });
    assert_ne!(first_id, second_id);
    pump_experiment_until(cx, &app, |app| {
        app.experiment_ui.active_run_id.as_deref() == Some(second_id.as_str())
            && app
                .experiment_ui
                .runs
                .iter()
                .any(|run| run.id == second_id && run.status == "running")
    });

    click(cx, "btn-reload");
    app.read_with(&*cx, |app, _| {
        assert!(
            app.status.message.contains("已取消重新载入"),
            "{}",
            app.status.message
        );
        assert_eq!(
            app.experiment_ui.active_run_id.as_deref(),
            Some(second_id.as_str())
        );
    });

    let first_row_index = app.read_with(&*cx, |app, _| {
        app.experiment_ui
            .runs
            .iter()
            .position(|run| run.id == first_id)
            .expect("first run history row")
    });
    let first_row_selector: &'static str =
        Box::leak(format!("experiment-run-{first_row_index}").into_boxed_str());
    click(cx, first_row_selector);
    pump_experiment_until(cx, &app, |app| {
        app.experiment_ui.selected_run_id.as_deref() == Some(first_id.as_str())
            && app.experiment_ui.detail_for_run_id.as_deref() == Some(first_id.as_str())
            && app
                .experiment_ui
                .selected_run
                .as_ref()
                .is_some_and(|run| run.id == first_id && run.status == "succeeded")
            && !app.experiment_ui.detail_loading
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.experiment_ui.active_run_id.as_deref(),
            Some(second_id.as_str())
        );
        assert_eq!(
            app.experiment_ui.selected_run_id.as_deref(),
            Some(first_id.as_str())
        );
    });
    assert!(cx.debug_bounds("experiment-active-notice").is_some());

    click(cx, "experiment-cancel");
    pump_experiment_until(cx, &app, |app| {
        app.experiment_ui.active_run_id.is_none()
            && app
                .experiment_ui
                .runs
                .iter()
                .any(|run| run.id == second_id && run.status == "canceled")
            && app
                .session
                .as_ref()
                .is_some_and(|session| session.experiment_context().ensure_can_close().is_ok())
    });
    app.read_with(&*cx, |app, _| {
        let second = app
            .experiment_ui
            .runs
            .iter()
            .find(|run| run.id == second_id)
            .expect("canceled run");
        assert_eq!(second.status, "canceled");
        let first = app
            .experiment_ui
            .runs
            .iter()
            .find(|run| run.id == first_id)
            .expect("first run");
        assert_eq!(first.status, "succeeded");
        assert_eq!(
            app.experiment_ui.selected_run_id.as_deref(),
            Some(first_id.as_str())
        );
        let selected = app
            .experiment_ui
            .selected_run
            .as_ref()
            .expect("selected run");
        assert_eq!(selected.id, first_id);
        assert_eq!(selected.status, "succeeded");
        assert_eq!(selected.exit_code, Some(0));
        assert!(
            app.status.message.contains("取消"),
            "{}",
            app.status.message
        );
    });
    close_experiment_app(cx, &app);
}

#[gpui::test]
fn window_close_confirmation_traps_focus_and_restores_experiment_input(cx: &mut TestAppContext) {
    let Some(python) = find_experiment_python() else {
        eprintln!("skipping window close confirmation UI test: no real Python 3.9+ found");
        return;
    };
    let fixture = setup_experiment_project();
    let (app, cx) = open_experiment_window(cx, &fixture);
    enter_experiments_view(cx, &app);
    configure_python_and_probe(cx, &app, &python);
    click(cx, "experiment-param-mode-option-1");
    click(cx, "experiment-run");
    let run_id = app.read_with(&*cx, |app, _| {
        app.experiment_ui
            .active_run_id
            .clone()
            .expect("active close-confirmation run")
    });
    pump_experiment_until(cx, &app, |app| {
        app.experiment_ui
            .runs
            .iter()
            .any(|run| run.id == run_id && run.status == "running")
    });
    click(cx, "experiment-python-input");
    app.update_in(cx, |app, window, cx| {
        assert!(app.experiment_focus.is_focused(window));
        assert!(!app.on_window_should_close(window, cx));
        assert!(app.window_close_confirming);
        assert!(!app.window_close_waiting);
        assert!(app.window_close_cancel_focus.is_focused(window));
        assert_eq!(
            app.experiment_ui.active_run_id.as_deref(),
            Some(run_id.as_str())
        );
        assert!(app
            .session
            .as_ref()
            .expect("project session")
            .experiment_context()
            .has_active_run());
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("window-close-confirmation").is_some());
    assert!(cx.debug_bounds("window-close-confirm").is_some());
    assert!(cx.debug_bounds("window-close-cancel").is_some());
    assert!(cx.debug_bounds("window-close-progress").is_none());

    cx.simulate_keystrokes("tab");
    app.update_in(cx, |app, window, _cx| {
        assert!(app.window_close_confirm_focus.is_focused(window));
        assert!(!app.window_close_cancel_focus.is_focused(window));
    });
    cx.simulate_keystrokes("shift-tab");
    app.update_in(cx, |app, window, _cx| {
        assert!(app.window_close_cancel_focus.is_focused(window));
        assert!(!app.window_close_confirm_focus.is_focused(window));
    });
    cx.simulate_keystrokes("escape");
    app.update_in(cx, |app, window, _cx| {
        assert!(!app.window_close_confirming);
        assert!(app.experiment_focus.is_focused(window));
        assert_eq!(
            app.experiment_ui.active_run_id.as_deref(),
            Some(run_id.as_str())
        );
    });
    assert!(cx.debug_bounds("window-close-overlay").is_none());

    app.update_in(cx, |app, window, cx| {
        assert!(!app.on_window_should_close(window, cx));
        assert!(app.window_close_confirming);
        assert!(app.window_close_cancel_focus.is_focused(window));
        assert!(!app.on_window_should_close(window, cx));
        assert!(!app.window_close_confirming);
        assert!(app.experiment_focus.is_focused(window));
        assert_eq!(
            app.experiment_ui.active_run_id.as_deref(),
            Some(run_id.as_str())
        );
        assert!(app
            .session
            .as_ref()
            .expect("project session")
            .experiment_context()
            .has_active_run());
    });
    assert!(cx.debug_bounds("window-close-overlay").is_none());

    click(cx, "experiment-cancel");
    pump_experiment_until(cx, &app, |app| {
        app.experiment_ui.active_run_id.is_none()
            && app
                .session
                .as_ref()
                .is_some_and(|session| session.experiment_context().ensure_can_close().is_ok())
    });
    close_experiment_app(cx, &app);
}

#[gpui::test]
fn close_cleanup_timeout_keeps_project_locked_and_can_return(cx: &mut TestAppContext) {
    let Some(python) = find_experiment_python() else {
        eprintln!("skipping close cleanup timeout UI test: no real Python 3.9+ found");
        return;
    };
    let fixture = setup_experiment_project();
    let (app, cx) = open_experiment_window(cx, &fixture);
    enter_experiments_view(cx, &app);
    configure_python_and_probe(cx, &app, &python);
    click(cx, "experiment-param-mode-option-1");
    click(cx, "experiment-run");
    let (run_id, project_key) = app.read_with(&*cx, |app, _| {
        (
            app.experiment_ui
                .active_run_id
                .clone()
                .expect("active close-timeout run"),
            app.session
                .as_ref()
                .expect("project session")
                .project_key()
                .to_string(),
        )
    });
    pump_experiment_until(cx, &app, |app| {
        app.experiment_ui
            .runs
            .iter()
            .any(|run| run.id == run_id && run.status == "running")
    });
    let marker_directory = fixture.data.join("run-markers");
    let marker_path = marker_directory.join(format!("{project_key}.json"));
    let receipt_path = marker_directory.join(format!("{project_key}.cleaned.json"));
    #[cfg(windows)]
    let marker_guard = {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&marker_path)
            .expect("hold cleanup marker without delete sharing")
    };
    #[cfg(not(windows))]
    let marker_guard = {
        fs::remove_file(&marker_path).expect("remove marker before directory fault");
        fs::create_dir(&marker_path).expect("retain marker path as a directory");
        marker_path.clone()
    };
    app.update_in(cx, |app, window, cx| {
        app.start_window_close_cleanup_with_timeout(window, cx, Duration::from_millis(150));
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("window-close-progress").is_some());
    pump_experiment_until(cx, &app, |app| {
        !app.window_close_waiting && app.window_close_error.is_some()
    });
    app.read_with(&*cx, |app, _| {
        let error = app.window_close_error.as_ref().expect("close timeout");
        assert!(error.contains("项目锁仍保留"), "{error}");
        assert!(app.session.is_some());
    });
    assert!(fixture.project.join(".heron.lock").exists());
    assert!(marker_path.exists());
    assert!(cx.debug_bounds("window-close-error-title").is_some());
    assert!(cx.debug_bounds("window-close-retry").is_some());
    click(cx, "window-close-dismiss");
    app.read_with(&*cx, |app, _| {
        assert!(app.window_close_error.is_none());
        assert!(!app.window_close_waiting);
        assert!(app.session.is_some());
    });
    assert!(cx.debug_bounds("window-close-overlay").is_none());
    drop(marker_guard);
    #[cfg(not(windows))]
    fs::remove_dir(&marker_path).expect("remove directory marker fault");
    let _ = fs::remove_file(&marker_path);
    let _ = fs::remove_file(&receipt_path);
    pump_experiment_until(cx, &app, |app| {
        app.session
            .as_ref()
            .is_some_and(|session| session.experiment_context().ensure_can_close().is_ok())
    });
    app.update_in(cx, |app, window, cx| {
        assert!(app.on_window_should_close(window, cx));
    });
    close_experiment_app(cx, &app);
}

#[gpui::test]
fn experiment_input_composition_uses_utf16_ranges(cx: &mut TestAppContext) {
    let fixture = setup_experiment_project();
    let (app, cx) = open_experiment_window(cx, &fixture);
    enter_experiments_view(cx, &app);
    click(cx, "experiment-python-input");
    app.update_in(cx, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, "注意🙂", Some(4..4), window, cx);
        assert_eq!(app.experiment_ui.python_input, "注意🙂");
        assert_eq!(app.experiment_ui.marked_range, Some(0..10));
        assert_eq!(app.experiment_marked_text_range(), Some(0..4));
        assert_eq!(app.text_length_utf16(window, cx), Some(4));
        assert_eq!(
            app.experiment_selection_for_input()
                .map(|selection| selection.range),
            Some(4..4)
        );
        app.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
        assert_eq!(app.experiment_ui.python_input, "");
        assert_eq!(app.experiment_ui.marked_range, None);
        assert_eq!(app.experiment_marked_text_range(), None);
        assert_eq!(app.text_length_utf16(window, cx), Some(0));

        app.replace_and_mark_text_in_range(Some(0..0), "a\nb\tc", Some(1..1), window, cx);
        assert_eq!(app.experiment_ui.python_input, "a b c");
        assert_eq!(app.experiment_ui.marked_range, Some(0..5));
        app.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
        assert_eq!(app.experiment_ui.python_input, "");
        assert_eq!(app.experiment_ui.marked_range, None);
    });
    close_experiment_app(cx, &app);
}

#[gpui::test]
fn experiment_search_overlay_preserves_draft_and_restores_focus(cx: &mut TestAppContext) {
    let fixture = setup_experiment_project();
    let (app, cx) = open_experiment_window(cx, &fixture);
    enter_experiments_view(cx, &app);
    click(cx, "experiment-python-input");
    app.update_in(cx, |app, window, cx| {
        app.experiment_replace_input_range(Some(0..0), "draft-path", window, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-p");
    app.read_with(&*cx, |app, _| {
        assert!(app.search_open);
        assert_eq!(app.search_mode, SearchMode::QuickOpen);
        assert_eq!(app.experiment_ui.python_input, "draft-path");
        assert_eq!(
            app.experiment_ui.active_field,
            Some(super::experiments::ExperimentField::PythonPath)
        );
    });
    app.update_in(cx, |app, window, _cx| {
        assert_eq!(app.active_input_target(window), Some(InputTarget::Search));
    });
    cx.simulate_input("train");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.search_query, "train");
        assert_eq!(app.experiment_ui.python_input, "draft-path");
    });
    cx.simulate_keystrokes("escape");
    app.read_with(&*cx, |app, _| {
        assert!(!app.search_open);
        assert_eq!(app.center_view, CenterView::Experiments);
        assert_eq!(app.experiment_ui.python_input, "draft-path");
        assert_eq!(
            app.experiment_ui.active_field,
            Some(super::experiments::ExperimentField::PythonPath)
        );
    });
    app.update_in(cx, |app, window, _cx| {
        assert_eq!(
            app.active_input_target(window),
            Some(InputTarget::Experiment)
        );
        assert!(app.experiment_focus.is_focused(window));
    });
    cx.simulate_input("X");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.experiment_ui.python_input, "draft-pathX");
    });
    close_experiment_app(cx, &app);
}

#[gpui::test]
fn experiment_view_preserves_dirty_document_draft_when_returning_to_same_file(
    cx: &mut TestAppContext,
) {
    let fixture = setup_experiment_project();
    let (app, cx) = open_experiment_window(cx, &fixture);
    click(cx, "btn-edit");
    cx.simulate_input("draft ");
    app.read_with(&*cx, |app, _| {
        assert!(app.editing);
        assert!(app.editor.as_ref().unwrap().dirty());
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .text()
            .starts_with("draft # DDPM"));
    });

    enter_experiments_view(cx, &app);
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Experiments);
        assert!(app.editing);
        assert!(app.editor.as_ref().unwrap().dirty());
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .text()
            .starts_with("draft # DDPM"));
    });

    assert!(cx.debug_bounds("tree-theory").is_some());
    click(cx, "tree-theory/ddpm.md");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Document);
        assert!(app.editing);
        assert!(app.editor.as_ref().unwrap().dirty());
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .text()
            .starts_with("draft # DDPM"));
        assert!(app.experiment_ui.active_field.is_none());
    });
    assert_eq!(
        fs::read_to_string(fixture.project.join("theory/ddpm.md")).unwrap(),
        "# DDPM\n\npredict noise\n"
    );
    close_experiment_app(cx, &app);
}

fn open_writing_window<'a>(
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

fn pump_writing_until(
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

fn enter_writing_view(cx: &mut VisualTestContext, app: &Entity<HeronApp>) {
    click(cx, "btn-view-writing");
    pump_writing_until(cx, app, |app| {
        app.center_view == CenterView::Writing
            && app.writing_ui.drafts_loaded
            && !app.writing_ui.drafts_loading
    });
}

fn open_writing_draft_row(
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

fn close_writing_app(cx: &mut VisualTestContext, app: &Entity<HeronApp>) {
    app.update(cx, |app, _| {
        if let Some(mut session) = app.session.take() {
            session.close().expect("close writing session");
        }
    });
}

fn assert_writing_bounds(cx: &mut VisualTestContext, width: f32, height: f32, with_document: bool) {
    let root = cx.debug_bounds("heron-root").expect("root bounds");
    assert_eq!(root.size.width, px(width));
    assert_eq!(root.size.height, px(height));
    let mut selectors = vec![
        "writing-panel",
        "writing-header",
        "writing-drafts-pane",
        "btn-view-writing",
        "writing-new-title",
        "writing-create",
        "writing-drafts-list",
        "writing-save",
        "writing-preview-toggle",
    ];
    if with_document {
        selectors.extend([
            "writing-draft-0",
            "writing-document-meta",
            "writing-document-title",
            "writing-dirty-badge",
            "writing-document-info",
            "writing-export-panel",
            "writing-export-title",
            "writing-export",
            "writing-editor",
            "writing-editor-scroll",
        ]);
    } else {
        selectors.push("writing-empty");
    }
    for selector in selectors {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector} at {width}x{height}"));
        assert!(bounds.size.width > px(0.), "{selector} has zero width");
        assert!(bounds.size.height > px(0.), "{selector} has zero height");
        assert!(bounds.origin.x >= root.origin.x, "{selector} escapes left");
        assert!(bounds.origin.y >= root.origin.y, "{selector} escapes top");
        assert!(bounds.right() <= root.right(), "{selector} escapes right");
        assert!(
            bounds.bottom() <= root.bottom(),
            "{selector} escapes bottom"
        );
    }
}

#[gpui::test]
fn writing_view_renders_drafts_at_both_window_sizes(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, cx) = open_writing_window(cx, &fixture);
    enter_writing_view(cx, &app);
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.writing_ui.drafts.len(), 1);
        assert_eq!(app.writing_ui.drafts[0].path, "theory/ddpm.md");
        assert!(!app.writing_ui.drafts_truncated);
        assert!(app.writing_ui.drafts_error.is_none());
    });
    assert_writing_bounds(cx, 1440., 900., false);

    open_writing_draft_row(cx, &app, 0, "theory/ddpm.md");
    assert_writing_bounds(cx, 1440., 900., true);

    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    assert_writing_bounds(cx, 960., 640., true);
    close_writing_app(cx, &app);
}

#[gpui::test]
fn writing_create_type_save_and_reuse_is_byte_exact(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, cx) = open_writing_window(cx, &fixture);
    enter_writing_view(cx, &app);

    click(cx, "writing-new-title");
    cx.simulate_input("A 迁移笔记🙂");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.writing_ui.new_title, "A 迁移笔记🙂");
        assert_eq!(
            app.writing_ui.active_field,
            Some(super::writing::WritingField::NewTitle)
        );
    });
    click(cx, "writing-create");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.creating
            && app
                .writing_ui
                .document
                .as_ref()
                .is_some_and(|document| document.path == "theory/A 迁移笔记🙂.md")
            && app.editor.is_some()
            && app.editing
    });

    let path = fixture.project.join("theory/A 迁移笔记🙂.md");
    assert_eq!(fs::read(&path).unwrap(), Vec::<u8>::new());
    cx.simulate_input("正文🙂 ");
    cx.simulate_keystrokes("enter enter");
    cx.simulate_input("第二段");
    let expected = "正文🙂 \n\n第二段";
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), expected);
        assert!(app.writing_has_unsaved_changes());
        assert_eq!(app.writing_ui.error, None);
    });

    click(cx, "writing-save");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.saving
            && !app.writing_has_unsaved_changes()
            && fs::read(&path).ok().as_deref() == Some(expected.as_bytes())
    });
    app.read_with(&*cx, |app, _| {
        assert!(app.writing_ui.error.is_none());
        assert!(app.writing_ui.document.as_ref().unwrap().saved);
        assert!(app.status.message.contains("已保存"));
    });
    let saved_bytes = fs::read(&path).unwrap();
    assert_eq!(saved_bytes, expected.as_bytes());
    close_writing_app(cx, &app);

    let (reopened, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    enter_writing_view(cx, &reopened);
    reopened.read_with(&*cx, |app, _| {
        let titles = app
            .writing_ui
            .drafts
            .iter()
            .map(|entry| entry.title.as_str())
            .collect::<Vec<_>>();
        assert_eq!(titles, vec!["A 迁移笔记🙂", "ddpm"]);
    });
    open_writing_draft_row(cx, &reopened, 0, "theory/A 迁移笔记🙂.md");
    reopened.read_with(&*cx, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), expected);
        assert_eq!(
            app.writing_ui.document.as_ref().unwrap().baseline_text,
            expected
        );
        assert!(!app.writing_has_unsaved_changes());
    });
    assert_eq!(fs::read(&path).unwrap(), saved_bytes);
    close_writing_app(cx, &reopened);
}

#[gpui::test]
fn writing_preserves_bom_and_crlf_when_saving(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let path = fixture.project.join("theory/ddpm.md");
    let mut original = vec![0xEF, 0xBB, 0xBF];
    original.extend_from_slice(b"# DDPM\r\n\r\npredict noise\r\n");
    fs::write(&path, &original).unwrap();

    let (app, cx) = open_writing_window(cx, &fixture);
    enter_writing_view(cx, &app);
    open_writing_draft_row(cx, &app, 0, "theory/ddpm.md");
    app.read_with(&*cx, |app, _| {
        let document = app.writing_ui.document.as_ref().unwrap();
        assert!(document.has_bom);
        assert_eq!(document.baseline_text, "# DDPM\r\n\r\npredict noise\r\n");
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "# DDPM\r\n\r\npredict noise\r\n"
        );
        assert!(app.editor_crlf);
    });

    cx.simulate_keystrokes("end enter");
    cx.simulate_input("插入");
    let expected = "# DDPM\r\n插入\r\n\r\npredict noise\r\n";
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), expected);
        assert!(app.writing_has_unsaved_changes());
    });
    let mut expected_bytes = vec![0xEF, 0xBB, 0xBF];
    expected_bytes.extend_from_slice(expected.as_bytes());
    click(cx, "writing-save");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.saving
            && !app.writing_has_unsaved_changes()
            && fs::read(&path).ok().as_deref() == Some(expected_bytes.as_slice())
    });
    let saved = fs::read(&path).unwrap();
    assert_eq!(saved, expected_bytes);
    assert_eq!(
        app.read_with(&*cx, |app, _| {
            app.writing_ui.document.as_ref().unwrap().bytes
        }),
        expected_bytes.len() as u64
    );
    assert!(!expected.replace("\r\n", "").contains('\n'));
    close_writing_app(cx, &app);
}

#[gpui::test]
fn writing_conflict_preserves_local_draft_then_reloads_external(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let path = fixture.project.join("theory/ddpm.md");
    let (app, cx) = open_writing_window(cx, &fixture);
    enter_writing_view(cx, &app);
    open_writing_draft_row(cx, &app, 0, "theory/ddpm.md");

    cx.simulate_input("本地 ");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "本地 # DDPM\n\npredict noise\n"
        );
    });
    fs::write(&path, "外部版本\n").unwrap();
    cx.simulate_keystrokes("ctrl-s");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.saving && app.writing_ui.error.as_deref() == Some(DRAFT_CONFLICT_MESSAGE)
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "本地 # DDPM\n\npredict noise\n"
        );
        assert!(app.writing_has_unsaved_changes());
        assert!(app.status.tone == Tone::Error);
        assert_eq!(app.status.message, DRAFT_CONFLICT_MESSAGE);
    });
    assert_eq!(fs::read_to_string(&path).unwrap(), "外部版本\n");
    assert!(cx.debug_bounds("writing-conflict").is_some());

    click(cx, "writing-reload-external");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.reloading
            && app.writing_ui.error.is_none()
            && app
                .editor
                .as_ref()
                .is_some_and(|editor| editor.text() == "外部版本\n")
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        let document = app.writing_ui.document.as_ref().unwrap();
        assert_eq!(document.baseline_text, "外部版本\n");
        assert!(!app.writing_has_unsaved_changes());
        assert!(app.status.tone == Tone::Success);
        assert!(app.status.message.contains("外部版本"));
    });
    assert!(cx.debug_bounds("writing-conflict").is_none());
    assert_eq!(fs::read_to_string(&path).unwrap(), "外部版本\n");
    close_writing_app(cx, &app);
}

#[gpui::test]
fn writing_unsaved_guard_keeps_drafts_and_restores_saved_work(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::write(fixture.project.join("theory/other.md"), "# Other\n").unwrap();
    let source_path = fixture.project.join("theory/ddpm.md");
    let (app, cx) = open_writing_window(cx, &fixture);
    enter_writing_view(cx, &app);
    open_writing_draft_row(cx, &app, 0, "theory/ddpm.md");

    cx.simulate_input("本地 ");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "本地 # DDPM\n\npredict noise\n"
        );
        assert!(app.writing_has_unsaved_changes());
    });

    click(cx, "writing-draft-1");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Writing);
        assert_eq!(
            app.writing_ui.document.as_ref().unwrap().path,
            "theory/ddpm.md"
        );
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "本地 # DDPM\n\npredict noise\n"
        );
        assert!(app.status.tone == Tone::Warn);
        assert!(app.status.message.contains("已保留草稿"));
        assert!(app.status.message.contains("切换草稿"));
    });

    click(cx, "btn-view-document");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Writing);
        assert!(app.status.message.contains("切换到文档"));
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "本地 # DDPM\n\npredict noise\n"
        );
    });

    click(cx, "btn-view-experiments");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Writing);
        assert!(app.status.message.contains("切换到实验"));
    });

    click(cx, "btn-reload");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Writing);
        assert!(app.status.message.contains("重新载入"));
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "本地 # DDPM\n\npredict noise\n"
        );
    });

    app.update(cx, |app, cx| {
        assert!(!app.open_search_target("theory/other.md", cx));
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Writing);
        assert_eq!(
            app.writing_ui.document.as_ref().unwrap().path,
            "theory/ddpm.md"
        );
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "本地 # DDPM\n\npredict noise\n"
        );
        assert!(app.status.message.contains("打开搜索结果"));
    });

    let second_project = fixture.project.parent().unwrap().join("second-project");
    fs::create_dir_all(second_project.join("theory")).unwrap();
    fs::write(second_project.join("theory/other.md"), "# Second\n").unwrap();
    app.update(cx, |app, cx| {
        app.load_project(second_project.clone(), cx);
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Writing);
        assert_ne!(
            app.session.as_ref().unwrap().root().to_path_buf(),
            second_project
        );
        assert_eq!(
            app.writing_ui.document.as_ref().unwrap().path,
            "theory/ddpm.md"
        );
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "本地 # DDPM\n\npredict noise\n"
        );
        assert!(app.status.message.contains("切换项目"));
    });

    cx.simulate_keystrokes("ctrl-s");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.saving
            && !app.writing_has_unsaved_changes()
            && fs::read(&source_path).ok().as_deref()
                == Some(b"\xe6\x9c\xac\xe5\x9c\xb0 # DDPM\n\npredict noise\n".as_slice())
    });

    click(cx, "btn-view-document");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Document);
        assert!(app
            .document
            .as_ref()
            .unwrap()
            .lines
            .first()
            .unwrap()
            .starts_with("本地 # DDPM"));
        assert!(!app.editing);
    });

    click(cx, "btn-view-writing");
    pump_writing_until(cx, &app, |app| {
        app.center_view == CenterView::Writing
            && app.writing_ui.drafts_loaded
            && !app.writing_ui.drafts_loading
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.writing_ui.document.as_ref().unwrap().path,
            "theory/ddpm.md"
        );
        assert_eq!(
            app.editor.as_ref().unwrap().text(),
            "本地 # DDPM\n\npredict noise\n"
        );
        assert!(!app.writing_has_unsaved_changes());
    });

    click(cx, "btn-view-document");
    click(cx, "btn-edit");
    cx.simulate_input("文档草稿 ");
    app.read_with(&*cx, |app, _| {
        assert!(app.editing);
        assert!(app.editor.as_ref().unwrap().text().starts_with("文档草稿 "));
    });
    click(cx, "btn-view-writing");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.center_view, CenterView::Document);
        assert!(app.editing);
        assert!(app.editor.as_ref().unwrap().text().starts_with("文档草稿 "));
        assert!(app.status.tone == Tone::Warn);
        assert!(app.status.message.contains("切换到写作"));
    });
    close_writing_app(cx, &app);
}

#[gpui::test]
fn writing_preview_strips_top_level_markers_only(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let refs_hash = "0123456789abcdef".repeat(4);
    let refs_marker = format!("<!-- heron:refs {refs_hash} -->");
    let block_marker = "<!-- heron:block 123e4567-e89b-12d3-a456-426614174000 -->";
    let source = format!(
        "{refs_marker}\n# 预览标题\n\n{block_marker}\n正文 **粗体**\n\n```text\n{refs_marker}\n{block_marker}\n```\n\n{block_marker}\n结尾。\n"
    );
    fs::write(fixture.project.join("theory/ddpm.md"), &source).unwrap();

    let (app, cx) = open_writing_window(cx, &fixture);
    enter_writing_view(cx, &app);
    open_writing_draft_row(cx, &app, 0, "theory/ddpm.md");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), source);
        assert_eq!(
            app.editor
                .as_ref()
                .unwrap()
                .text()
                .matches(&refs_marker)
                .count(),
            2
        );
        assert_eq!(
            app.editor
                .as_ref()
                .unwrap()
                .text()
                .matches(block_marker)
                .count(),
            3
        );
    });

    app.update_in(cx, |app, window, cx| {
        let len = app.editor.as_ref().unwrap().len_utf16();
        app.set_selected_text_range(len..len, window, cx);
    });
    cx.simulate_input("草稿里新增。");
    let edited = format!("{source}草稿里新增。");
    let expected_preview = clean_markdown(&edited);
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.editor.as_ref().unwrap().text(), edited);
        assert!(app.writing_has_unsaved_changes());
    });

    click(cx, "writing-preview-toggle");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(app.writing_ui.preview_open);
        assert_eq!(app.writing_ui.preview_source, expected_preview);
        assert_eq!(
            app.writing_ui.preview_source.matches(&refs_marker).count(),
            1
        );
        assert_eq!(
            app.writing_ui.preview_source.matches(block_marker).count(),
            1
        );
        assert!(!app.writing_ui.preview_source.starts_with("<!-- heron:"));
        let model = app
            .writing_ui
            .preview_model
            .as_ref()
            .expect("preview model");
        assert_eq!(app.writing_preview_list.item_count(), model.blocks().len());
        assert!(model.plain_text().contains("预览标题"));
        assert!(model.plain_text().contains("草稿里新增。"));
        assert!(app.writing_ui.preview_error.is_none());
    });
    assert!(cx.debug_bounds("writing-preview").is_some());
    assert!(cx.debug_bounds("writing-editor").is_none());

    click(cx, "writing-preview-toggle");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(!app.writing_ui.preview_open);
        assert_eq!(app.editor.as_ref().unwrap().text(), edited);
        assert!(app.writing_has_unsaved_changes());
    });
    assert!(cx.debug_bounds("writing-editor").is_some());
    assert_eq!(
        fs::read_to_string(fixture.project.join("theory/ddpm.md")).unwrap(),
        source
    );
    close_writing_app(cx, &app);
}

#[gpui::test]
fn writing_export_cleans_markdown_without_mutating_source(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let refs_hash = "abcdef0123456789".repeat(4);
    let refs_marker = format!("<!-- heron:refs {refs_hash} -->");
    let block_marker = "<!-- heron:block 123e4567-e89b-12d3-a456-426614174000 -->";
    let source = format!("{refs_marker}\n# 导出标题\n\n{block_marker}\n正文。\n");
    let source_path = fixture.project.join("theory/ddpm.md");
    fs::write(&source_path, &source).unwrap();
    let sidecar_path = fixture
        .project
        .join(format!("theory/ddpm.md.{}.refs.json", &refs_hash[..20]));
    let sidecar = b"{\"refs\":[\"keep\"]}".to_vec();
    fs::write(&sidecar_path, &sidecar).unwrap();

    let (app, cx) = open_writing_window(cx, &fixture);
    enter_writing_view(cx, &app);
    open_writing_draft_row(cx, &app, 0, "theory/ddpm.md");
    app.update_in(cx, |app, window, cx| {
        let len = app.editor.as_ref().unwrap().len_utf16();
        app.set_selected_text_range(len..len, window, cx);
    });
    cx.simulate_input("追加。");
    assert!(app.read_with(&*cx, |app, _| app.writing_has_unsaved_changes()));

    click(cx, "writing-export-title");
    cx.simulate_input("DDPM 纯文本");
    click(cx, "writing-export");
    cx.run_until_parked();
    let exported_path = fixture.project.join("theory/DDPM 纯文本.md");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.writing_ui.export_title, "DDPM 纯文本");
        assert_eq!(
            app.writing_ui.export_error.as_deref(),
            Some("请先保存当前草稿，再导出纯 Markdown。")
        );
        assert!(app.status.tone == Tone::Warn);
    });
    assert!(!exported_path.exists());

    click(cx, "writing-save");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.saving && !app.writing_has_unsaved_changes()
    });
    let source_before_export = fs::read(&source_path).unwrap();
    let sidecar_before_export = fs::read(&sidecar_path).unwrap();
    let editor_text = app.read_with(&*cx, |app, _| app.editor.as_ref().unwrap().text());
    assert!(editor_text.contains(&refs_marker));
    assert!(editor_text.contains(block_marker));

    click(cx, "writing-export");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.exporting
            && app.writing_ui.export_notice.is_some()
            && app
                .writing_ui
                .drafts
                .iter()
                .any(|entry| entry.path == "theory/DDPM 纯文本.md")
    });
    cx.run_until_parked();
    let exported_bytes = fs::read(&exported_path).unwrap();
    assert_eq!(exported_bytes, clean_markdown(&editor_text).into_bytes());
    assert_eq!(fs::read(&source_path).unwrap(), source_before_export);
    assert_eq!(fs::read(&sidecar_path).unwrap(), sidecar_before_export);
    assert_eq!(fs::read(&sidecar_path).unwrap(), sidecar);
    app.read_with(&*cx, |app, _| {
        assert!(app.writing_ui.export_error.is_none());
        assert_eq!(app.writing_ui.export_title, "");
        assert!(app
            .writing_ui
            .export_notice
            .as_deref()
            .is_some_and(|notice| notice.contains("theory/DDPM 纯文本.md")));
        assert_eq!(
            app.writing_ui.document.as_ref().unwrap().path,
            "theory/ddpm.md"
        );
    });
    assert!(cx.debug_bounds("writing-export-notice").is_some());
    close_writing_app(cx, &app);
}

#[gpui::test]
fn writing_title_input_uses_utf16_ime_selection_and_validates_titles(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let ddpm_path = fixture.project.join("theory/ddpm.md");
    let ddpm_before = fs::read(&ddpm_path).unwrap();
    let (app, cx) = open_writing_window(cx, &fixture);
    enter_writing_view(cx, &app);
    click(cx, "writing-new-title");

    app.update_in(cx, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, "注意🙂", Some(4..4), window, cx);
        assert_eq!(app.writing_ui.new_title, "注意🙂");
        assert_eq!(app.writing_marked_text_range(), Some(0..4));
        assert_eq!(app.text_length_utf16(window, cx), Some(4));
        assert_eq!(
            app.writing_selection_for_input()
                .map(|selection| selection.range),
            Some(4..4)
        );
        app.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
        assert_eq!(app.writing_ui.new_title, "");
        assert_eq!(app.writing_marked_text_range(), None);

        app.replace_and_mark_text_in_range(Some(0..0), "a\nb\tc", Some(1..1), window, cx);
        assert_eq!(app.writing_ui.new_title, "a b c");
        assert_eq!(app.writing_marked_text_range(), Some(0..5));
        app.unmark_text(window, cx);
        assert_eq!(app.writing_marked_text_range(), None);

        app.set_selected_text_range(0..1, window, cx);
        assert_eq!(
            app.writing_selection_for_input()
                .map(|selection| selection.range),
            Some(0..1)
        );
        app.replace_text_in_range(None, "甲", window, cx);
        assert_eq!(app.writing_ui.new_title, "甲 b c");
    });

    app.update_in(cx, |app, window, cx| {
        app.replace_text_in_range(Some(0..5), "坏/标题", window, cx);
        assert_eq!(app.writing_ui.new_title, "坏/标题");
    });
    click(cx, "writing-create");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.writing_ui.new_title_error.as_deref(),
            Some(INVALID_DRAFT_TITLE_MESSAGE)
        );
        assert!(app.status.tone == Tone::Error);
        assert!(app.writing_ui.active_field.is_none());
        assert!(app.writing_ui.document.is_none());
    });
    assert!(!fixture.project.join("theory/坏/标题.md").exists());

    click(cx, "writing-new-title");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("DDPM");
    click(cx, "writing-create");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.creating
            && app.writing_ui.new_title_error.as_deref() == Some(DRAFT_EXISTS_MESSAGE)
    });
    app.read_with(&*cx, |app, _| {
        assert!(app.status.tone == Tone::Error);
        assert_eq!(app.status.message, DRAFT_EXISTS_MESSAGE);
        assert!(app.writing_ui.document.is_none());
    });
    assert_eq!(fs::read(&ddpm_path).unwrap(), ddpm_before);
    close_writing_app(cx, &app);
}

#[gpui::test]
fn writing_editor_native_input_undo_redo_selection_and_ctrl_s(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let path = fixture.project.join("theory/ddpm.md");
    let (app, cx) = open_writing_window(cx, &fixture);
    enter_writing_view(cx, &app);
    open_writing_draft_row(cx, &app, 0, "theory/ddpm.md");

    cx.simulate_input("中文🙂 ");
    app.read_with(&*cx, |app, _| {
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .text()
            .starts_with("中文🙂 # DDPM"));
    });
    app.update_in(cx, |app, window, cx| {
        app.replace_and_mark_text_in_range(None, "初稿", Some(2..2), window, cx);
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .text()
            .starts_with("中文🙂 初稿# DDPM"));
        assert!(app.editor_marked_range.is_some());
        app.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .text()
            .starts_with("中文🙂 # DDPM"));
        assert_eq!(app.editor_marked_range, None);
    });

    cx.simulate_keystrokes("ctrl-z");
    app.read_with(&*cx, |app, _| {
        assert!(app.editor.as_ref().unwrap().text().starts_with("# DDPM"));
    });
    cx.simulate_keystrokes("ctrl-y");
    app.read_with(&*cx, |app, _| {
        assert!(app
            .editor
            .as_ref()
            .unwrap()
            .text()
            .starts_with("中文🙂 # DDPM"));
    });

    app.update_in(cx, |app, window, cx| {
        app.set_selected_text_range(0..2, window, cx);
        assert_eq!(
            app.editor.as_ref().unwrap().selected_text().unwrap(),
            "中文"
        );
        app.replace_text_in_range(None, "序言", window, cx);
    });
    cx.simulate_keystrokes("ctrl-s");
    pump_writing_until(cx, &app, |app| {
        !app.writing_ui.saving
            && !app.writing_has_unsaved_changes()
            && fs::read(&path).ok() == app.editor.as_ref().map(|editor| editor.text().into_bytes())
    });
    let saved_text = app.read_with(&*cx, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert!(editor.text().starts_with("序言🙂 # DDPM"));
        assert!(!app.writing_has_unsaved_changes());
        assert!(app.writing_ui.error.is_none());
        assert!(app.status.message.contains("已保存"));
        assert_eq!(
            app.writing_ui.document.as_ref().unwrap().baseline_text,
            editor.text()
        );
        editor.text()
    });
    assert_eq!(fs::read_to_string(&path).unwrap(), saved_text);

    cx.simulate_keystrokes("ctrl-p");
    cx.simulate_input("other");
    cx.simulate_keystrokes("escape");
    app.update_in(cx, |app, window, _cx| {
        assert!(!app.search_open);
        assert_eq!(app.active_input_target(window), Some(InputTarget::Editor));
    });
    close_writing_app(cx, &app);
}

const FAKE_ACP_AGENT: &str = include_str!("../../../heron-agent/tests/fixtures/fake_acp_agent.py");

fn setup_agent_project() -> (Fixture, PathBuf) {
    let fixture = setup_project();
    fs::create_dir_all(&fixture.data).unwrap();
    fs::write(fixture.project.join("src/numerics.py"), "a = 1\n").unwrap();
    let script = fixture.data.join("fake_acp_agent.py");
    fs::write(&script, FAKE_ACP_AGENT).unwrap();
    (fixture, script)
}

fn pump_agent_until(
    cx: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    mut predicate: impl FnMut(&HeronApp) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        cx.run_until_parked();
        if app.read_with(&*cx, |app, _| predicate(app)) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for Agent background work"
        );
        cx.executor().advance_clock(Duration::from_millis(150));
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn close_agent_app(cx: &mut VisualTestContext, app: &Entity<HeronApp>) {
    app.update(cx, |app, _| {
        app.agent_ui.clear_input_focus();
        if let Some(mut session) = app.session.take() {
            session.close().expect("close agent session");
        }
    });
}

fn assert_agent_bounds(cx: &mut VisualTestContext, width: f32, height: f32) {
    let root = cx.debug_bounds("heron-root").expect("root bounds");
    assert_eq!(root.size.width, px(width));
    assert_eq!(root.size.height, px(height));
    for selector in [
        "btn-agent",
        "agent-dock",
        "agent-header",
        "agent-status",
        "agent-prompt-input",
        "agent-send",
        "agent-config-toggle",
        "agent-history-toggle",
        "agent-clear",
        "agent-close",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing bounds for {selector} at {width}x{height}"));
        assert!(bounds.size.width > px(0.), "{selector} has zero width");
        assert!(bounds.size.height > px(0.), "{selector} has zero height");
        assert!(bounds.origin.x >= root.origin.x, "{selector} escapes left");
        assert!(bounds.origin.y >= root.origin.y, "{selector} escapes top");
        assert!(bounds.right() <= root.right(), "{selector} escapes right");
        assert!(
            bounds.bottom() <= root.bottom(),
            "{selector} escapes bottom"
        );
    }
}

#[gpui::test]
fn agent_dock_renders_at_both_window_sizes(cx: &mut TestAppContext) {
    let (fixture, _script) = setup_agent_project();
    let (app, cx) = open_experiment_window(cx, &fixture);
    assert!(cx.debug_bounds("agent-dock").is_none());
    click(cx, "btn-agent");
    app.read_with(&*cx, |app, _| {
        assert!(app.agent_ui.open);
        assert!(app.agent_ui.config_open);
    });
    assert_agent_bounds(cx, 1440., 900.);

    cx.simulate_resize(size(px(960.), px(640.)));
    cx.run_until_parked();
    assert_agent_bounds(cx, 960., 640.);

    click(cx, "agent-config-toggle");
    app.read_with(&*cx, |app, _| assert!(!app.agent_ui.config_open));
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-config-panel").is_none());
    click(cx, "agent-history-toggle");
    app.read_with(&*cx, |app, _| assert!(app.agent_ui.history_open));
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-history").is_some());
    click(cx, "agent-close");
    app.read_with(&*cx, |app, _| assert!(!app.agent_ui.open));
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-dock").is_none());
    close_agent_app(cx, &app);
}

#[gpui::test]
fn agent_input_composition_search_and_focus_use_agent_target(cx: &mut TestAppContext) {
    let (fixture, _script) = setup_agent_project();
    let (app, cx) = open_experiment_window(cx, &fixture);
    click(cx, "btn-agent");
    click(cx, "agent-prompt-input");
    app.update_in(cx, |app, window, cx| {
        assert_eq!(app.active_input_target(window), Some(InputTarget::Agent));
        assert!(app.agent_focus.is_focused(window));
        app.replace_and_mark_text_in_range(None, "注意🙂", Some(4..4), window, cx);
        assert_eq!(app.agent_ui.prompt, "注意🙂");
        assert_eq!(app.agent_ui.marked_range, Some(0..10));
        assert_eq!(app.agent_marked_text_range(), Some(0..4));
        assert_eq!(app.text_length_utf16(window, cx), Some(4));
        assert_eq!(
            app.agent_selection_for_input()
                .map(|selection| selection.range),
            Some(4..4)
        );
        app.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
        assert_eq!(app.agent_ui.prompt, "");
        assert_eq!(app.agent_ui.marked_range, None);
        assert_eq!(app.agent_marked_text_range(), None);
        app.replace_text_in_range(Some(0..0), "draft prompt", window, cx);
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.agent_ui.prompt, "draft prompt");
        assert_eq!(
            app.agent_ui.active_field,
            Some(super::agent::AgentField::Prompt)
        );
    });

    cx.simulate_keystrokes("ctrl-p");
    app.read_with(&*cx, |app, _| {
        assert!(app.search_open);
        assert_eq!(app.agent_ui.prompt, "draft prompt");
    });
    app.update_in(cx, |app, window, _cx| {
        assert_eq!(app.active_input_target(window), Some(InputTarget::Search));
    });
    cx.simulate_input("train");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    app.update_in(cx, |app, window, _cx| {
        assert!(!app.search_open);
        assert_eq!(app.active_input_target(window), Some(InputTarget::Agent));
        assert!(app.agent_focus.is_focused(window));
    });
    cx.simulate_input("!");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.agent_ui.prompt, "draft prompt!");
    });
    close_agent_app(cx, &app);
}

fn configure_fake_agent(
    cx: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    python: &Path,
    script: &Path,
) {
    click(cx, "agent-program-input");
    let python = python.to_string_lossy().to_string();
    app.update_in(cx, |app, window, cx| {
        app.replace_text_in_range(Some(0..0), &python, window, cx);
    });
    cx.run_until_parked();
    click(cx, "agent-args-input");
    let args = format!("\"{}\"", script.display());
    app.update_in(cx, |app, window, cx| {
        app.replace_text_in_range(Some(0..0), &args, window, cx);
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.agent_ui.program, python);
        assert_eq!(app.agent_ui.args, args);
    });
}

fn send_agent_prompt(cx: &mut VisualTestContext, app: &Entity<HeronApp>, prompt: &str) {
    click(cx, "agent-prompt-input");
    app.update_in(cx, |app, window, cx| {
        if !app.agent_ui.prompt.is_empty() {
            app.agent_replace_input_range(Some(0..app.agent_ui.prompt.len()), "", window, cx);
        }
        app.replace_text_in_range(Some(0..0), prompt, window, cx);
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| assert_eq!(app.agent_ui.prompt, prompt));
    click(cx, "agent-send");
}

#[gpui::test]
fn agent_dock_runs_permission_change_and_history_flow(cx: &mut TestAppContext) {
    let Some(python) = find_experiment_python() else {
        return;
    };
    let (fixture, script) = setup_agent_project();
    let (app, cx) = open_experiment_window(cx, &fixture);
    click(cx, "btn-agent");
    configure_fake_agent(cx, &app, &python, &script);
    send_agent_prompt(cx, &app, "ask permission");

    pump_agent_until(cx, &app, |app| {
        app.agent_ui.detail.as_ref().is_some_and(|detail| {
            detail
                .permissions
                .iter()
                .any(|permission| permission.status == heron_store::AgentPermissionStatus::Pending)
        })
    });
    let (token, permission_id) = app.read_with(&*cx, |app, _| {
        let token = app.agent_ui.active_token.clone().expect("active token");
        let permission = app
            .agent_ui
            .detail
            .as_ref()
            .unwrap()
            .permissions
            .iter()
            .find(|permission| permission.status == heron_store::AgentPermissionStatus::Pending)
            .expect("pending permission");
        (token, permission.id.clone())
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-dock").is_some());
    app.update(cx, |app, cx| {
        app.agent_respond_permission(token, permission_id, "allow_once".to_string(), cx);
    });
    pump_agent_until(cx, &app, |app| {
        let resolved = app.agent_ui.detail.as_ref().is_some_and(|detail| {
            detail.run.status == heron_store::AgentRunStatus::Succeeded
                && detail.permissions.iter().all(|permission| {
                    permission.status == heron_store::AgentPermissionStatus::Resolved
                })
                && detail.file_changes.len() == 1
        });
        resolved && app.agent_ui.active_token.is_none() && app.agent_ui.cleanup_run_id.is_none()
    });
    let (run_id, change_id, answer) = app.read_with(&*cx, |app, _| {
        let detail = app.agent_ui.detail.as_ref().unwrap();
        let answer = detail
            .messages
            .iter()
            .filter(|message| message.role == heron_store::AgentMessageRole::Assistant)
            .map(|message| message.text.as_str())
            .collect::<String>();
        (
            detail.run.id.clone(),
            detail.file_changes[0].id.clone(),
            answer,
        )
    });
    assert!(answer.contains("permission: allow_once"), "{answer}");
    app.update_in(cx, |app, window, cx| {
        app.open_document("theory/ddpm.md", cx);
        assert!(app.open_tree_source("src/numerics.py", window, cx));
        app.editor
            .as_mut()
            .unwrap()
            .replace_selection("draft ")
            .unwrap();
        assert!(app.open_tree_source("src/train.py", window, cx));
        assert!(app.has_parked_source_draft("src/numerics.py"));
        app.agent_apply_change(run_id.clone(), change_id.clone(), cx);
        assert!(app.status.message.contains("草稿"));
        assert_eq!(
            fs::read_to_string(fixture.project.join("src/numerics.py")).unwrap(),
            "a = 1\n"
        );
        assert!(app.open_tree_source("src/numerics.py", window, cx));
        assert!(app.editor.as_mut().unwrap().undo().unwrap());
        app.stop_editing(window, cx);
    });
    app.update(cx, |app, cx| {
        app.agent_apply_change(run_id.clone(), change_id, cx);
    });
    pump_agent_until(cx, &app, |app| {
        app.agent_ui.detail.as_ref().is_some_and(|detail| {
            detail.file_changes.len() == 1
                && detail.file_changes[0].status == heron_store::AgentFileChangeStatus::Applied
        })
    });
    assert_eq!(
        fs::read_to_string(fixture.project.join("src/numerics.py")).unwrap(),
        "a = 2\n"
    );

    send_agent_prompt(cx, &app, "create file");
    pump_agent_until(cx, &app, |app| {
        app.agent_ui.detail.as_ref().is_some_and(|detail| {
            detail.run.id != run_id
                && detail.run.status == heron_store::AgentRunStatus::Succeeded
                && detail.file_changes.len() == 1
                && detail.file_changes[0].status == heron_store::AgentFileChangeStatus::Pending
        }) && app.agent_ui.active_token.is_none()
            && app.agent_ui.cleanup_run_id.is_none()
    });
    let (create_run_id, create_change_id) = app.read_with(&*cx, |app, _| {
        let detail = app.agent_ui.detail.as_ref().unwrap();
        (detail.run.id.clone(), detail.file_changes[0].id.clone())
    });
    app.update(cx, |app, cx| {
        app.agent_reject_change(create_run_id, create_change_id, cx);
    });
    pump_agent_until(cx, &app, |app| {
        app.agent_ui.detail.as_ref().is_some_and(|detail| {
            detail.file_changes.len() == 1
                && detail.file_changes[0].status == heron_store::AgentFileChangeStatus::Rejected
        })
    });
    assert!(!fixture.project.join("src/agent_created.py").exists());

    click(cx, "agent-clear");
    app.read_with(&*cx, |app, _| assert!(app.agent_ui.confirm_clear));
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-clear-confirm").is_some());
    click(cx, "agent-clear-confirm-yes");
    pump_agent_until(cx, &app, |app| {
        app.agent_ui.runs.is_empty() && app.agent_ui.detail.is_none()
    });
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("清空"));
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .agent_context()
            .list_runs(10)
            .unwrap()
            .is_empty());
    });
    close_agent_app(cx, &app);
}

#[gpui::test]
fn agent_unconfirmed_cleanup_banner_retry_and_ack(cx: &mut TestAppContext) {
    let (fixture, _script) = setup_agent_project();
    fs::create_dir_all(&fixture.data).unwrap();
    {
        let database = heron_store::Database::open(fixture.data.join("heron.db")).unwrap();
        let state = database.ensure_project(&fixture.project).unwrap();
        database
            .create_agent_run(
                &state.project_key,
                &heron_store::NewAgentRun {
                    id: "unconfirmed-run".to_string(),
                    runtime: "acp".to_string(),
                    permission_policy: heron_store::AgentPermissionPolicy::Ask,
                    prompt: "interrupted session".to_string(),
                },
            )
            .unwrap();
        database
            .mark_agent_run_running(&state.project_key, "unconfirmed-run")
            .unwrap();
        database
            .finish_agent_run(
                &state.project_key,
                "unconfirmed-run",
                &heron_store::AgentFinish {
                    status: heron_store::AgentRunStatus::Interrupted,
                    error: Some("interrupted".to_string()),
                    cleanup_confirmed: false,
                },
            )
            .unwrap();
    }
    let (app, cx) = open_experiment_window(cx, &fixture);
    pump_agent_until(cx, &app, |app| {
        app.agent_ui.open && app.agent_ui.cleanup_run_id.as_deref() == Some("unconfirmed-run")
    });
    assert!(cx.debug_bounds("agent-cleanup-banner").is_some());
    click(cx, "agent-cleanup-retry");
    app.read_with(&*cx, |app, _| {
        assert!(app.agent_ui.cleanup_error.is_some());
        assert!(!app.agent_ui.cleanup_in_memory);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-cleanup-error").is_some());
    click(cx, "agent-cleanup-ack");
    app.read_with(&*cx, |app, _| assert!(app.agent_ui.confirm_cleanup_ack));
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-cleanup-ack-confirm").is_some());
    click(cx, "agent-cleanup-ack-confirm");
    pump_agent_until(cx, &app, |app| app.agent_ui.cleanup_run_id.is_none());
    app.read_with(&*cx, |app, _| {
        let run = app
            .session
            .as_ref()
            .unwrap()
            .agent_context()
            .get_run("unconfirmed-run")
            .unwrap()
            .expect("cleanup run");
        assert!(run.cleanup_confirmed);
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .agent_context()
            .ensure_can_close()
            .is_ok());
    });
    assert_eq!(
        super::agent::classify_agent_close(false, false, false, false),
        super::agent::AgentCloseAction::Allow
    );
    assert_eq!(
        super::agent::classify_agent_close(true, false, true, false),
        super::agent::AgentCloseAction::WaitForCleanup
    );
    assert_eq!(
        super::agent::classify_agent_close(false, true, false, false),
        super::agent::AgentCloseAction::BlockedCleanup
    );
    close_agent_app(cx, &app);
}

#[test]
fn agent_argument_and_external_link_helpers_enforce_boundaries() {
    assert_eq!(
        super::agent::split_agent_args(
            r#"--full-auto --profile "research mode" --label='a b' --path "C:\Program Files\Python\python.exe""#,
        ),
        vec![
            "--full-auto",
            "--profile",
            "research mode",
            "--label=a b",
            "--path",
            r"C:\Program Files\Python\python.exe",
        ]
    );
    assert_eq!(
        super::agent::split_agent_args(r#"  "" 'single' --prefix="two words" trailing "#),
        vec!["", "single", "--prefix=two words", "trailing"]
    );
    assert_eq!(
        super::agent::split_agent_args("  --unclosed 'still open"),
        vec!["--unclosed", "still open"]
    );

    assert_eq!(
        super::agent::validate_agent_external_url("  https://example.com/docs?q=1  "),
        Ok("https://example.com/docs?q=1")
    );
    assert_eq!(
        super::agent::validate_agent_external_url("HTTP://EXAMPLE.COM"),
        Ok("HTTP://EXAMPLE.COM")
    );
    assert_eq!(
        super::agent::validate_agent_external_url("mailto:author@example.com"),
        Ok("mailto:author@example.com")
    );
    for rejected in [
        "",
        "   ",
        "file:///C:/secret.txt",
        "javascript:alert(1)",
        "ftp://example.com",
        "data:text/plain,hello",
    ] {
        assert!(
            super::agent::validate_agent_external_url(rejected).is_err(),
            "{rejected:?} should be rejected"
        );
    }
    let too_long = format!("https://example.com/{}", "a".repeat(2048));
    assert!(super::agent::validate_agent_external_url(&too_long).is_err());

    assert_eq!(
        super::agent::extract_agent_external_links(
            "See (https://example.com/docs), mailto:author@example.com; also \
             https://example.com/docs and file:///C:/secret.txt plus javascript:alert(1)."
        ),
        vec!["https://example.com/docs", "mailto:author@example.com",]
    );
}

#[gpui::test]
fn canvas_note_edit_cancel_undo_save_limits_and_restart(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, mut cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    let revision_before = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });

    click(&mut cx, "region-reg_noise");
    click(&mut cx, "btn-canvas-mode");
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.active);
        assert_eq!(app.selected_region.as_deref(), Some("reg_noise"));
    });
    let region_edit_point = app.read_with(&*cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let region = scene.region("reg_noise").expect("region card");
        point(
            px(bounds.origin_x + region.edit_button.center().x),
            px(bounds.origin_y + region.edit_button.center().y - app.canvas.scroll_y),
        )
    });
    cx.simulate_click(region_edit_point, Modifiers::none());
    cx.run_until_parked();
    let editor_bounds = cx
        .debug_bounds("canvas-note-editor")
        .expect("note editor bounds");
    let note_bounds = app
        .read_with(&*cx, |app, _| app.canvas.note_last_bounds)
        .expect("note editor element bounds");
    assert!(note_bounds.size.width > px(200.0));
    assert!(note_bounds.size.height > px(100.0));
    assert!(note_bounds.origin.x >= editor_bounds.origin.x - px(2.0));
    assert!(note_bounds.origin.y >= editor_bounds.origin.y - px(2.0));
    assert!(note_bounds.origin.x <= editor_bounds.origin.x + px(8.0));
    assert!(note_bounds.origin.y <= editor_bounds.origin.y + px(8.0));
    app.update_in(cx, |app, window, _| {
        assert_eq!(
            app.active_input_target(window),
            Some(InputTarget::CanvasNote)
        );
        assert!(app.canvas_focus.is_focused(window));
    });
    let placeholder_lines = app.update_in(cx, |_, window, _| {
        let placeholder = "写下批注（Ctrl+Enter 保存，Esc 取消）";
        window
            .text_system()
            .shape_text(
                SharedString::from(placeholder),
                px(12.5),
                &[TextRun {
                    len: placeholder.len(),
                    font: gpui::font(ui_font()),
                    color: rgb(FAINT).into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }],
                Some(px(300.0)),
                Some(2),
            )
            .map(|lines| lines.len())
            .unwrap_or(0)
    });
    assert!(
        placeholder_lines > 0,
        "empty canvas note editor placeholder did not shape"
    );
    cx.simulate_input("真实鼠标打开");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.canvas.note_edit.as_ref().map(|edit| edit.text.as_str()),
            Some("真实鼠标打开")
        );
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| assert!(app.canvas.note_edit.is_none()));
    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.menu.is_some(), "canvas action menu did not open");
    });
    click(&mut cx, "canvas-menu-edit");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.canvas.note_edit.as_ref().map(|edit| edit.text.as_str()),
            Some("")
        );
    });

    cx.simulate_input("不应保存");
    cx.simulate_keystrokes("ctrl-z");
    app.read_with(&*cx, |app, _| {
        let edit = app
            .canvas
            .note_edit
            .as_ref()
            .expect("note editor remains open");
        assert_eq!(edit.text, "");
        assert!(!edit.is_dirty());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });
    cx.simulate_keystrokes("escape");
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.note_edit.is_none());
        assert!(app.session.as_ref().unwrap().registry().file.regions[0]
            .summary
            .is_empty());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    click(&mut cx, "canvas-menu-edit");
    cx.simulate_input("训练目标对应预测噪声");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("第二行 🚀 换行保留");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.canvas.note_edit.as_ref().map(|edit| edit.text.as_str()),
            Some("训练目标对应预测噪声\n第二行 🚀 换行保留")
        );
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });
    cx.simulate_keystrokes("ctrl-enter");
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.note_edit.is_none());
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions[0].summary,
            "训练目标对应预测噪声\n第二行 🚀 换行保留"
        );
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 1
        );
    });

    click(&mut cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        assert!(app.session.as_ref().unwrap().registry().file.regions[0]
            .summary
            .is_empty());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 2
        );
    });
    click(&mut cx, "btn-redo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions[0].summary,
            "训练目标对应预测噪声\n第二行 🚀 换行保留"
        );
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    click(&mut cx, "btn-canvas-mode");
    click(&mut cx, "link-lnk_noise");
    click(&mut cx, "btn-canvas-mode");
    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    click(&mut cx, "canvas-menu-edit");
    let oversized = "x".repeat(4_097);
    app.update_in(cx, |app, window, cx| {
        app.replace_text_in_range(None, &oversized, window, cx);
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        let edit = app
            .canvas
            .note_edit
            .as_ref()
            .expect("note editor remains open");
        assert_eq!(edit.text.len(), 4_097);
        assert!(edit
            .error
            .as_deref()
            .is_some_and(|error| error.contains("4096")));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
    });
    cx.simulate_keystrokes("ctrl-enter");
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.note_edit.is_some());
        assert!(app.status.tone == Tone::Error);
        assert!(app.status.message.contains("4096"));
        assert!(app.session.as_ref().unwrap().registry().file.links[0]
            .note
            .is_empty());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
    });
    click(&mut cx, "canvas-note-cancel");
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.note_edit.is_none());
        assert!(app.session.as_ref().unwrap().registry().file.links[0]
            .note
            .is_empty());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
    });
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    let (reopened, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    reopened.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().registry().file.regions[0].summary,
            "训练目标对应预测噪声\n第二行 🚀 换行保留"
        );
        assert!(app.session.as_ref().unwrap().registry().file.links[0]
            .note
            .is_empty());
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
    });
    reopened.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

fn canvas_scene_points(
    app: &Entity<HeronApp>,
    cx: &VisualTestContext,
) -> (
    gpui::Point<gpui::Pixels>,
    gpui::Point<gpui::Pixels>,
    gpui::Point<gpui::Pixels>,
    gpui::Point<gpui::Pixels>,
) {
    let (from_extra, from_noise, to, blank) = app.read_with(&cx.cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let viewport = super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        };
        let scene = app.canvas_scene(viewport);
        let extra = scene.region("reg_extra").expect("extra region card");
        let noise = scene.region("reg_noise").expect("noise region card");
        let code = scene.code_cards.first().expect("code card");
        let to_window = |content: super::canvas::CanvasPoint| {
            point(
                px(bounds.origin_x + content.x),
                px(bounds.origin_y + content.y - app.canvas.scroll_y),
            )
        };
        let mut blank = None;
        for y in (24..(bounds.height as i32 - 24)).step_by(24) {
            for x in (24..(bounds.width as i32 - 24)).step_by(24) {
                let candidate = super::canvas::CanvasPoint::new(x as f32, y as f32);
                if matches!(
                    scene.hit_test(candidate, app.canvas.scroll_y),
                    super::canvas::CanvasHit::Empty
                ) {
                    blank = Some(to_window(candidate));
                    break;
                }
            }
            if blank.is_some() {
                break;
            }
        }
        (
            to_window(extra.output_port),
            to_window(noise.output_port),
            to_window(code.input_port),
            blank.expect("blank canvas point"),
        )
    });
    (from_extra, from_noise, to, blank)
}

fn canvas_wire_points(
    app: &Entity<HeronApp>,
    cx: &VisualTestContext,
    link_id: &str,
) -> (
    gpui::Point<gpui::Pixels>,
    gpui::Point<gpui::Pixels>,
    gpui::Point<gpui::Pixels>,
    gpui::Point<gpui::Pixels>,
) {
    app.read_with(&cx.cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let viewport = super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        };
        let scene = app.canvas_scene(viewport);
        let wire = scene
            .wires
            .iter()
            .find(|wire| wire.link_id == link_id)
            .expect("wire");
        let (control_a, control_b) =
            super::canvas::wire_curve_control_points(wire.from, wire.to, scene.narrow);
        let midpoint = super::canvas::cubic_point(wire.from, control_a, control_b, wire.to, 0.54);
        let to_window = |content: super::canvas::CanvasPoint| {
            canvas_window_position(bounds, content, app.canvas.scroll_y)
        };
        let mut blank = None;
        for y in (24..(bounds.height as i32 - 24)).step_by(24) {
            for x in (24..(bounds.width as i32 - 24)).step_by(24) {
                let candidate = super::canvas::CanvasPoint::new(x as f32, y as f32);
                if matches!(
                    scene.hit_test(candidate, app.canvas.scroll_y),
                    super::canvas::CanvasHit::Empty
                ) && scene
                    .hit_region_endpoint(candidate, app.canvas.scroll_y)
                    .is_none()
                    && scene
                        .hit_code_card(candidate, app.canvas.scroll_y)
                        .is_none()
                {
                    blank = Some(to_window(candidate));
                    break;
                }
            }
            if blank.is_some() {
                break;
            }
        }
        (
            to_window(wire.from),
            to_window(wire.to),
            to_window(midpoint),
            blank.expect("blank canvas point"),
        )
    })
}

fn canvas_region_point(
    app: &Entity<HeronApp>,
    cx: &VisualTestContext,
    region_id: &str,
) -> gpui::Point<gpui::Pixels> {
    app.read_with(&cx.cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let viewport = super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        };
        let scene = app.canvas_scene(viewport);
        let region = scene.region(region_id).expect("region card");
        canvas_window_position(bounds, region.rect.center(), app.canvas.scroll_y)
    })
}

fn canvas_code_point(
    app: &Entity<HeronApp>,
    cx: &VisualTestContext,
    code_key: &str,
) -> gpui::Point<gpui::Pixels> {
    app.read_with(&cx.cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let viewport = super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        };
        let scene = app.canvas_scene(viewport);
        let code = scene.code(code_key).expect("code card");
        canvas_window_position(bounds, code.rect.center(), app.canvas.scroll_y)
    })
}

fn canvas_window_position(
    bounds: super::canvas::CanvasBounds,
    content: super::canvas::CanvasPoint,
    scroll_y: f32,
) -> gpui::Point<gpui::Pixels> {
    point(
        px(bounds.origin_x + content.x),
        px(bounds.origin_y + content.y - scroll_y),
    )
}

fn margin_position_from_saved(
    saved: super::canvas::CanvasSavedPosition,
) -> heron_store::MarginPosition {
    heron_store::MarginPosition {
        document_path: saved.document_path,
        note_key: saved.note_key,
        page: saved.page,
        x: saved.x,
        y: saved.y,
        width: saved.width,
        height: saved.height,
        inline: saved.inline,
        updated_at: 0,
    }
}

#[gpui::test]
fn canvas_wire_creation_cancel_duplicate_and_undo(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    let mut extra = file.regions[0].clone();
    extra.id = "reg_extra".to_string();
    extra.label = "额外区域".to_string();
    file.regions.push(extra);
    file.sort();
    file.schema = file.canonical_schema();
    fs::write(fixture.project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, mut cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(&mut cx, "region-reg_noise");
    click(&mut cx, "btn-canvas-mode");
    let revision_before = app.read_with(&*cx, |app, _| {
        assert!(app.canvas.active);
        app.session.as_ref().unwrap().state().registry_revision
    });
    let (from_extra, from_noise, to, blank) = canvas_scene_points(&app, &cx);

    cx.simulate_mouse_down(from_extra, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(blank, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(blank, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.drag.is_none());
        assert!(app.status.message.contains("已取消连线"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 1);
    });

    cx.simulate_mouse_down(from_noise, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Wire {
            existing_link,
            target,
            ..
        }) => {
            assert_eq!(existing_link.as_deref(), Some("lnk_noise"));
            assert!(matches!(
                target,
                Some(super::canvas::CanvasWireEnd::Code(_))
            ));
        }
        other => panic!("expected duplicate wire preview, got {other:?}"),
    });
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert!(app.status.message.contains("已有关联"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 1);
    });

    cx.simulate_mouse_down(from_extra, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(matches!(
            app.canvas.drag,
            Some(super::canvas::CanvasDrag::Wire {
                origin: super::canvas::CanvasWireEnd::Region(ref id),
                ..
            }) if id == "reg_extra"
        ));
    });
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        let state = &app.session.as_ref().unwrap().state();
        assert_eq!(state.registry_revision, revision_before + 1);
        assert!(app
            .selected_link
            .as_deref()
            .is_some_and(|id| id.starts_with("lnk_gpui_")));
        assert_eq!(app.selected_region.as_deref(), Some("reg_extra"));
        assert!(app.status.message.contains("已建立区域与代码块的关联"));
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(file.links.len(), 2);
        let created = file
            .links
            .iter()
            .find(|link| link.region_id.as_deref() == Some("reg_extra"))
            .expect("created link");
        assert_eq!(created.role, Role::Implements);
        assert_eq!(created.code, file.links[0].code);
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    click(&mut cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 2
        );
        assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 1);
    });
    click(&mut cx, "btn-redo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
        assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 2);
    });
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn canvas_reverse_wire_creation_from_code_port_cancel_duplicate_and_success(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    let mut extra = file.regions[0].clone();
    extra.id = "reg_extra".to_string();
    extra.label = "额外区域".to_string();
    file.regions.push(extra);
    file.sort();
    file.schema = file.canonical_schema();
    fs::write(fixture.project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, mut cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(&mut cx, "region-reg_noise");
    click(&mut cx, "btn-canvas-mode");
    let revision_before = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });
    let (from_extra, from_noise, code_port, blank) = canvas_scene_points(&app, &cx);

    cx.simulate_mouse_down(code_port, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(blank, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(blank, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.drag.is_none());
        assert!(app.status.message.contains("已取消连线"));
        assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 1);
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    cx.simulate_mouse_down(code_port, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(from_noise, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Wire {
            origin: super::canvas::CanvasWireEnd::Code(_),
            target: Some(super::canvas::CanvasWireEnd::Region(region_id)),
            existing_link,
            ..
        }) => {
            assert_eq!(region_id, "reg_noise");
            assert_eq!(existing_link.as_deref(), Some("lnk_noise"));
        }
        other => panic!("expected reverse duplicate wire preview, got {other:?}"),
    });
    cx.simulate_mouse_up(from_noise, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    cx.simulate_mouse_down(code_port, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(from_extra, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Wire {
            origin: super::canvas::CanvasWireEnd::Code(_),
            target: Some(super::canvas::CanvasWireEnd::Region(region_id)),
            existing_link: None,
            rejected: None,
            ..
        }) => assert_eq!(region_id, "reg_extra"),
        other => panic!("expected reverse wire preview, got {other:?}"),
    });
    cx.simulate_mouse_up(from_extra, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 1
        );
        assert_eq!(app.selected_region.as_deref(), Some("reg_extra"));
        assert!(app
            .selected_link
            .as_deref()
            .is_some_and(|id| id.starts_with("lnk_gpui_")));
        let file = &app.session.as_ref().unwrap().registry().file;
        assert_eq!(file.links.len(), 2);
        assert!(file
            .links
            .iter()
            .any(|link| link.region_id.as_deref() == Some("reg_extra")));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn canvas_wire_creation_rejects_stale_pdf_region(cx: &mut TestAppContext) {
    let fixture = setup_pdf_project(true);
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, mut cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    app.update_in(cx, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx);
    });
    pump_visual_until(&mut cx, &app, |app| {
        app.document
            .as_ref()
            .and_then(|document| document.pdf.as_ref())
            .is_some_and(|pdf| {
                !pdf.pages.is_empty() && app.document.as_ref().unwrap().pdf_digest.is_some()
            })
    });
    click(&mut cx, "btn-canvas-mode");
    let (from, code_port, revision_before) = app.read_with(&*cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let region = scene.region("reg_noise").expect("stale region");
        let code = scene.code_cards.first().expect("code card");
        assert!(region.stale);
        let to_window = |content: super::canvas::CanvasPoint| {
            canvas_window_position(bounds, content, app.canvas.scroll_y)
        };
        (
            to_window(region.output_port),
            to_window(code.input_port),
            app.session.as_ref().unwrap().state().registry_revision,
        )
    });
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.drag.is_none());
        assert!(app.status.message.contains("PDF 指纹已变化"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 1);
    });
    cx.simulate_mouse_down(code_port, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(from, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Wire {
            origin: super::canvas::CanvasWireEnd::Code(_),
            target: Some(super::canvas::CanvasWireEnd::Region(region_id)),
            rejected,
            ..
        }) => {
            assert_eq!(region_id, "reg_noise");
            assert_eq!(rejected.as_deref(), Some("stale"));
        }
        other => panic!("expected stale reverse wire preview, got {other:?}"),
    });
    cx.simulate_mouse_up(from, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.drag.is_none());
        assert!(app.status.message.contains("不能连接到旧框"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 1);
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn canvas_rewire_region_and_code_endpoints_preserve_identity_and_undo_atomically(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    file.evidence.clear();
    let mut extra = file.regions[0].clone();
    extra.id = "reg_extra".to_string();
    extra.label = "新区域".to_string();
    extra.summary = String::new();
    file.regions.push(extra);
    let original_code = file.links[0].code.clone();
    let mut other_code = original_code.clone();
    other_code.start = 11;
    other_code.end = 11;
    other_code.snippet = "other(x,t)".to_string();
    other_code.hash = "sha256:2222".to_string();
    file.code_blocks.push(CodeBlock {
        id: "blk_other".to_string(),
        color: 3,
        code: other_code.clone(),
    });
    file.sort();
    file.schema = file.canonical_schema();
    fs::write(fixture.project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, mut cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(&mut cx, "region-reg_noise");
    click(&mut cx, "btn-canvas-mode");
    cx.run_until_parked();
    let revision_before = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });

    let (_, _, wire_midpoint, _) = canvas_wire_points(&app, &cx, "lnk_noise");
    let target_region = canvas_region_point(&app, &cx, "reg_extra");
    cx.simulate_mouse_down(wire_midpoint, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(target_region, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Rewire {
            endpoint: super::canvas::CanvasWireEnd::Region(_),
            target: Some(super::canvas::CanvasWireEnd::Region(region_id)),
            rejected,
            ..
        }) => {
            assert_eq!(region_id, "reg_extra");
            assert!(rejected.is_none());
        }
        other => panic!("expected region rewire preview, got {other:?}"),
    });
    cx.simulate_mouse_up(target_region, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, revision_before + 1);
        let link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert_eq!(link.region_id.as_deref(), Some("reg_extra"));
        assert_eq!(link.code, original_code);
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert_eq!(app.selected_region.as_deref(), Some("reg_extra"));
        assert!(app.status.message.contains("已改接连线"));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    click(&mut cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, revision_before + 2);
        let link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert_eq!(link.region_id.as_deref(), Some("reg_noise"));
    });
    click(&mut cx, "btn-redo");
    app.read_with(&*cx, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, revision_before + 3);
        let link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert_eq!(link.region_id.as_deref(), Some("reg_extra"));
    });

    let (_, _, wire_midpoint, _) = canvas_wire_points(&app, &cx, "lnk_noise");
    let other_code_key = super::canvas::code_key(&other_code);
    let target_code = canvas_code_point(&app, &cx, &other_code_key);
    cx.simulate_mouse_down(wire_midpoint, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(target_code, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Rewire {
            endpoint: super::canvas::CanvasWireEnd::Code(_),
            target: Some(super::canvas::CanvasWireEnd::Code(code_key)),
            rejected,
            ..
        }) => {
            assert_eq!(code_key, &other_code_key);
            assert!(rejected.is_none());
        }
        other => panic!("expected code rewire preview, got {other:?}"),
    });
    cx.simulate_mouse_up(target_code, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, revision_before + 4);
        let file = &session.registry().file;
        let link = file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert_eq!(link.region_id.as_deref(), Some("reg_extra"));
        assert_eq!(link.code, other_code);
        assert_eq!(file.links.len(), 1);
        let detached = file
            .code_blocks
            .iter()
            .find(|block| block.code == original_code && block.id != "blk_other")
            .expect("detached original code block");
        assert!(detached.id.starts_with("code_gpui_"));
        assert_eq!(file.code_blocks.len(), 2);
        assert!(app.status.message.contains("原代码块已保留"));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    click(&mut cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, revision_before + 5);
        let file = &session.registry().file;
        let link = file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert_eq!(link.code, original_code);
        assert_eq!(link.region_id.as_deref(), Some("reg_extra"));
        assert_eq!(file.code_blocks.len(), 1);
        assert_eq!(file.code_blocks[0].id, "blk_other");
    });
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn canvas_menu_rewire_cancel_and_disconnect_actions(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    file.evidence.clear();
    let mut extra = file.regions[0].clone();
    extra.id = "reg_extra".to_string();
    extra.label = "新区域".to_string();
    extra.summary = String::new();
    file.regions.push(extra);
    file.sort();
    file.schema = file.canonical_schema();
    fs::write(fixture.project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, mut cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(&mut cx, "region-reg_noise");
    click(&mut cx, "link-lnk_noise");
    click(&mut cx, "btn-canvas-mode");
    cx.run_until_parked();
    let revision_before = app.read_with(&*cx, |app, _| {
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        app.session.as_ref().unwrap().state().registry_revision
    });

    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(matches!(
            app.canvas.menu.as_ref().map(|menu| &menu.subject),
            Some(super::canvas::CanvasMenuSubject::Link { link_id }) if link_id == "lnk_noise"
        ));
    });
    click(&mut cx, "canvas-menu-rewire");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.canvas.pending_rewire.as_deref(), Some("lnk_noise"));
        assert!(app.canvas.menu.is_none());
        assert!(app.status.message.contains("改接"));
    });
    cx.simulate_keystrokes("escape");
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.pending_rewire.is_none());
        assert!(app.status.message.contains("已取消改接"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    click(&mut cx, "canvas-menu-rewire");
    let target_region = canvas_region_point(&app, &cx, "reg_extra");
    cx.simulate_click(target_region, Modifiers::none());
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.pending_rewire.is_none());
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, revision_before + 1);
        let link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert_eq!(link.region_id.as_deref(), Some("reg_extra"));
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert!(app.status.message.contains("已改接连线"));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );

    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    click(&mut cx, "canvas-menu-disconnect");
    app.read_with(&*cx, |app, _| {
        assert!(app.selected_link.is_none());
        let session = app.session.as_ref().unwrap();
        assert!(session.registry().file.links.is_empty());
        assert_eq!(session.state().registry_revision, revision_before + 2);
        assert!(app.status.message.contains("已断开关联"));
    });
    click(&mut cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.session.as_ref().unwrap().registry().file.links.len(), 1);
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
        assert_eq!(app.selected_region.as_deref(), Some("reg_extra"));
    });
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn canvas_rewire_cancel_escape_refuses_invalid_targets_and_receipts(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    file.evidence.clear();
    let mut extra = file.regions[0].clone();
    extra.id = "reg_extra".to_string();
    extra.label = "已有目标".to_string();
    extra.summary = String::new();
    let mut free = file.regions[0].clone();
    free.id = "reg_free".to_string();
    free.label = "空闲目标".to_string();
    free.summary = String::new();
    file.regions.extend([extra, free]);
    let mut blocker = file.links[0].clone();
    blocker.id = "lnk_extra".to_string();
    blocker.region_id = Some("reg_extra".to_string());
    blocker.note = String::new();
    file.links.push(blocker);
    file.sort();
    file.schema = file.canonical_schema();
    fs::write(fixture.project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    let (app, mut cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(&mut cx, "region-reg_noise");
    click(&mut cx, "btn-canvas-mode");
    cx.run_until_parked();
    let revision_before = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });
    let (_, _, wire_midpoint, blank) = canvas_wire_points(&app, &cx, "lnk_noise");
    let original_region = canvas_region_point(&app, &cx, "reg_noise");
    let occupied_region = canvas_region_point(&app, &cx, "reg_extra");
    let free_region = canvas_region_point(&app, &cx, "reg_free");

    cx.simulate_mouse_down(wire_midpoint, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(free_region, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(free_region, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.canvas.drag.is_none());
        assert!(app.status.message.contains("已取消操作"));
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, revision_before);
        let link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert_eq!(link.region_id.as_deref(), Some("reg_noise"));
    });

    cx.simulate_mouse_down(wire_midpoint, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(original_region, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Rewire {
            target: Some(super::canvas::CanvasWireEnd::Region(region_id)),
            rejected,
            ..
        }) => {
            assert_eq!(region_id, "reg_noise");
            assert_eq!(rejected.as_deref(), Some("current"));
        }
        other => panic!("expected current-endpoint rejection, got {other:?}"),
    });
    cx.simulate_mouse_up(original_region, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("当前端点"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    cx.simulate_mouse_down(wire_midpoint, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(occupied_region, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Rewire {
            target: Some(super::canvas::CanvasWireEnd::Region(region_id)),
            rejected,
            ..
        }) => {
            assert_eq!(region_id, "reg_extra");
            assert_eq!(rejected.as_deref(), Some("duplicate"));
        }
        other => panic!("expected duplicate-target rejection, got {other:?}"),
    });
    cx.simulate_mouse_up(occupied_region, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("目标已有关联"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    cx.simulate_mouse_down(wire_midpoint, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(blank, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(blank, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("已保留原连线"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
    });

    app.update_in(cx, |app, _, _| {
        let session = app.session.as_mut().unwrap();
        let mut link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .cloned()
            .unwrap();
        link.note = "review".to_string();
        session.upsert_link(link).unwrap();
    });
    cx.run_until_parked();
    let revision_with_note = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });
    let (_, _, wire_midpoint, _) = canvas_wire_points(&app, &cx, "lnk_noise");
    cx.simulate_mouse_down(wire_midpoint, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(free_region, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Rewire {
            target: Some(super::canvas::CanvasWireEnd::Region(region_id)),
            rejected,
            ..
        }) => {
            assert_eq!(region_id, "reg_free");
            assert_eq!(rejected.as_deref(), Some("note"));
        }
        other => panic!("expected note rejection, got {other:?}"),
    });
    cx.simulate_mouse_up(free_region, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("请先处理备注"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_with_note
        );
    });

    app.update_in(cx, |app, _, _| {
        let session = app.session.as_mut().unwrap();
        let mut link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .cloned()
            .unwrap();
        link.note.clear();
        session.upsert_link(link).unwrap();
        session
            .upsert_evidence(Evidence {
                id: "ev_rewire".to_string(),
                link_id: Some("lnk_noise".to_string()),
                region_id: None,
                path: "experiments/loss.json".to_string(),
                note: "loss".to_string(),
                created_at: String::new(),
            })
            .unwrap();
    });
    cx.run_until_parked();
    let revision_with_evidence = app.read_with(&*cx, |app, _| {
        app.session.as_ref().unwrap().state().registry_revision
    });
    let (_, _, wire_midpoint, _) = canvas_wire_points(&app, &cx, "lnk_noise");
    cx.simulate_mouse_down(wire_midpoint, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(free_region, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Rewire {
            target: Some(super::canvas::CanvasWireEnd::Region(region_id)),
            rejected,
            ..
        }) => {
            assert_eq!(region_id, "reg_free");
            assert_eq!(rejected.as_deref(), Some("evidence"));
        }
        other => panic!("expected evidence rejection, got {other:?}"),
    });
    cx.simulate_mouse_up(free_region, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("请先处理证据"));
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, revision_with_evidence);
        let link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert_eq!(link.region_id.as_deref(), Some("reg_noise"));
    });
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn canvas_rewire_rejects_stale_pdf_region(cx: &mut TestAppContext) {
    let fixture = setup_project();
    fs::create_dir_all(fixture.project.join("papers")).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/flash-attention/papers/flash-attention.pdf");
    fs::copy(source, fixture.project.join("papers/fixture.pdf")).unwrap();
    let mut file = legacy_contract_file();
    file.evidence.clear();
    file.regions[0].theory.path = "papers/fixture.pdf".to_string();
    file.regions[0].theory.start.text = "FlashAttention".to_string();
    file.regions[0].theory.end.text = "FlashAttention".to_string();
    file.regions[0].theory.area = None;
    file.links[0].theory.path = "papers/fixture.pdf".to_string();
    let mut stale = file.regions[0].clone();
    stale.id = "reg_stale".to_string();
    stale.label = "旧区域".to_string();
    stale.summary = String::new();
    stale.theory.area = Some(PageArea {
        page: 1,
        left: 100_000,
        top: 100_000,
        right: 400_000,
        bottom: 200_000,
        digest: "ab".repeat(32),
    });
    file.regions.push(stale);
    file.sort();
    file.schema = file.canonical_schema();
    fs::write(fixture.project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, mut cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    app.update_in(cx, |app, _, cx| {
        app.open_document("papers/fixture.pdf", cx);
    });
    pump_visual_until(&mut cx, &app, |app| {
        app.document
            .as_ref()
            .and_then(|document| document.pdf.as_ref())
            .is_some_and(|pdf| {
                !pdf.pages.is_empty() && app.document.as_ref().unwrap().pdf_digest.is_some()
            })
    });
    click(&mut cx, "btn-canvas-mode");
    cx.run_until_parked();
    let revision_before = app.read_with(&*cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        assert!(!scene.region("reg_noise").unwrap().stale);
        assert!(scene.region("reg_stale").unwrap().stale);
        app.session.as_ref().unwrap().state().registry_revision
    });
    let (_, _, wire_midpoint, _) = canvas_wire_points(&app, &cx, "lnk_noise");
    let stale_region = canvas_region_point(&app, &cx, "reg_stale");
    cx.simulate_mouse_down(wire_midpoint, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(stale_region, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Rewire {
            target: Some(super::canvas::CanvasWireEnd::Region(region_id)),
            rejected,
            ..
        }) => {
            assert_eq!(region_id, "reg_stale");
            assert_eq!(rejected.as_deref(), Some("stale"));
        }
        other => panic!("expected stale rewire preview, got {other:?}"),
    });
    cx.simulate_mouse_up(stale_region, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("PDF 指纹已变化"));
        let session = app.session.as_ref().unwrap();
        assert_eq!(session.state().registry_revision, revision_before);
        let link = session
            .registry()
            .file
            .links
            .iter()
            .find(|link| link.id == "lnk_noise")
            .unwrap();
        assert_eq!(link.region_id.as_deref(), Some("reg_noise"));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn canvas_nested_region_move_moves_children_atomically_and_rejects_escape(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    let mut parent = file.regions[0].clone();
    parent.id = "reg_parent".to_string();
    parent.parent_id = None;
    parent.label = "外框".to_string();
    parent.summary = "外框第一行\n第二行\n第三行\n第四行\n第五行".to_string();
    let mut child = file.regions[0].clone();
    child.id = "reg_child".to_string();
    child.parent_id = Some("reg_parent".to_string());
    child.label = "子区域".to_string();
    child.summary = String::new();
    file.regions = vec![parent, child];
    file.links[0].region_id = Some("reg_child".to_string());
    file.sort();
    file.schema = file.canonical_schema();
    fs::write(fixture.project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, mut cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(&mut cx, "region-reg_child");
    click(&mut cx, "btn-canvas-mode");
    app.update(&mut *cx, |app, cx| {
        let bounds = app.canvas.bounds.get();
        let viewport = super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        };
        let scene = app.canvas_scene(viewport);
        let parent_auto = scene.region("reg_parent").unwrap().auto_rect;
        let child_auto = scene.region("reg_child").unwrap().auto_rect;
        let document_path = app.document.as_ref().unwrap().path.clone();
        let parent_rect = super::canvas::CanvasRect::new(40.0, 220.0, 520.0, parent_auto.height);
        let child_rect = super::canvas::CanvasRect::new(80.0, 250.0, 320.0, child_auto.height);
        let saved_parent = super::canvas::saved_position_from_rect(
            &document_path,
            &super::canvas::CanvasTarget::Region {
                id: "reg_parent".to_string(),
            },
            parent_rect,
            parent_auto,
            viewport,
            0,
            false,
        )
        .unwrap();
        let saved_child = super::canvas::saved_position_from_rect(
            &document_path,
            &super::canvas::CanvasTarget::Region {
                id: "reg_child".to_string(),
            },
            child_rect,
            child_auto,
            viewport,
            0,
            false,
        )
        .unwrap();
        app.session
            .as_mut()
            .unwrap()
            .upsert_canvas_layout(
                None,
                vec![
                    margin_position_from_saved(saved_parent),
                    margin_position_from_saved(saved_child),
                ],
            )
            .unwrap();
        app.sync_canvas_positions();
        cx.notify();
    });
    cx.run_until_parked();
    let (bounds, revision_before, parent_rect, child_rect, select_point, child_corner) = app
        .read_with(&*cx, |app, _| {
            let bounds = app.canvas.bounds.get();
            let viewport = super::canvas::CanvasViewport {
                width: bounds.width.round() as u32,
                height: bounds.height.round() as u32,
            };
            let scene = app.canvas_scene(viewport);
            let parent = scene.region("reg_parent").unwrap().rect;
            let child = scene.region("reg_child").unwrap();
            assert!(super::canvas::rect_contains_rect(parent, child.rect));
            let select_point =
                super::canvas::CanvasPoint::new(parent.x + 20.0, parent.bottom() - 18.0);
            assert!(matches!(
                scene.hit_test(select_point, 0.0),
                super::canvas::CanvasHit::Region { ref id } if id == "reg_parent"
            ));
            (
                bounds,
                app.session.as_ref().unwrap().state().registry_revision,
                parent,
                child.rect,
                select_point,
                super::canvas::CanvasCorner::TopLeft.point(child.rect),
            )
        });

    let corner_window = canvas_window_position(bounds, child_corner, 0.0);
    cx.simulate_mouse_down(corner_window, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        point(corner_window.x - px(50.0), corner_window.y),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    cx.simulate_mouse_up(
        point(corner_window.x - px(50.0), corner_window.y),
        MouseButton::Left,
        Modifiers::none(),
    );
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("子区域需要留在父区域内"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let child_after = scene.region("reg_child").unwrap().rect;
        assert!((child_after.x - child_rect.x).abs() < 0.01);
        assert!(super::canvas::rect_contains_rect(parent_rect, child_after));
    });

    let start = canvas_window_position(bounds, select_point, 0.0);
    let end = point(start.x + px(70.0), start.y + px(30.0));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| match app.canvas.drag.as_ref() {
        Some(super::canvas::CanvasDrag::Move {
            preview_rect,
            followers,
            ..
        }) => {
            assert!((preview_rect.x - (parent_rect.x + 70.0)).abs() < 0.01);
            assert!((preview_rect.y - (parent_rect.y + 30.0)).abs() < 0.01);
            assert_eq!(followers.len(), 1);
            assert_eq!(followers[0].id, "reg_child");
            assert!((followers[0].preview_rect.x - (child_rect.x + 70.0)).abs() < 0.01);
            assert!((followers[0].preview_rect.y - (child_rect.y + 30.0)).abs() < 0.01);
        }
        other => panic!("expected nested region move preview, got {other:?}"),
    });
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 1
        );
        assert!(app.status.message.contains("已保存布局"));
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let parent_after = scene.region("reg_parent").unwrap().rect;
        let child_after = scene.region("reg_child").unwrap().rect;
        assert!((parent_after.x - (parent_rect.x + 70.0)).abs() < 0.5);
        assert!((parent_after.y - (parent_rect.y + 30.0)).abs() < 0.5);
        assert!((child_after.x - (child_rect.x + 70.0)).abs() < 0.5);
        assert!((child_after.y - (child_rect.y + 30.0)).abs() < 0.5);
        assert!(super::canvas::rect_contains_rect(parent_after, child_after));
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    click(&mut cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let parent_after = scene.region("reg_parent").unwrap().rect;
        let child_after = scene.region("reg_child").unwrap().rect;
        assert!((parent_after.x - parent_rect.x).abs() < 0.5);
        assert!((child_after.x - child_rect.x).abs() < 0.5);
    });
    click(&mut cx, "btn-redo");
    app.read_with(&*cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        assert!((scene.region("reg_parent").unwrap().rect.x - (parent_rect.x + 70.0)).abs() < 0.5);
        assert!((scene.region("reg_child").unwrap().rect.x - (child_rect.x + 70.0)).abs() < 0.5);
    });
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });

    let (reopened, cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    reopened.read_with(&*cx, |app, _| {
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .margin_position("theory/ddpm.md", "reg_parent")
            .is_some());
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .margin_position("theory/ddpm.md", "reg_child")
            .is_some());
    });
    reopened.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn canvas_long_note_scroll_stays_under_pointer_until_cursor_moves(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    file.links[0].note = (1..=36)
        .map(|line| format!("第 {line:02} 行：长批注滚动测试内容"))
        .collect::<Vec<_>>()
        .join("\n");
    file.schema = file.canonical_schema();
    fs::write(fixture.project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    let (app, mut cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(&mut cx, "region-reg_noise");
    click(&mut cx, "btn-canvas-mode");
    let edit_point = app.read_with(&*cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let note = scene.notes.first().expect("link note card");
        canvas_window_position(bounds, note.edit_button.center(), app.canvas.scroll_y)
    });
    cx.simulate_click(edit_point, Modifiers::none());
    cx.run_until_parked();
    let (before, max_scroll, note_bounds) = app.read_with(&*cx, |app, _| {
        let edit = app.canvas.note_edit.as_ref().expect("note editor open");
        assert!(edit.text.lines().count() >= 36);
        let bounds = app.canvas.note_last_bounds.expect("note element bounds");
        assert!(app.canvas.note_max_scroll > 200.0);
        assert!(app.canvas.note_scroll_y > 100.0);
        (app.canvas.note_scroll_y, app.canvas.note_max_scroll, bounds)
    });
    cx.simulate_event(gpui::ScrollEvent {
        position: point(
            note_bounds.origin.x + px(40.0),
            note_bounds.origin.y + px(30.0),
        ),
        delta: gpui::ScrollDelta::Pixels(point(px(0.0), px(120.0))),
        modifiers: Modifiers::none(),
        touch_phase: gpui::TouchPhase::Moved,
        source: gpui::ScrollSource::Pointer,
    });
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.canvas.note_max_scroll, max_scroll);
        assert!(
            app.canvas.note_scroll_y < before - 100.0,
            "user scroll was pulled back to {:.1} from {:.1}",
            app.canvas.note_scroll_y,
            before
        );
    });
    let scrolled_up = app.read_with(&*cx, |app, _| app.canvas.note_scroll_y);
    cx.simulate_input("续");
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        let edit = app.canvas.note_edit.as_ref().expect("note editor open");
        assert!(edit.text.ends_with('续'));
        assert!(
            app.canvas.note_scroll_y > scrolled_up + 100.0,
            "typing did not reveal the cursor: {:.1} -> {:.1}",
            scrolled_up,
            app.canvas.note_scroll_y
        );
    });
    click(&mut cx, "canvas-note-cancel");
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn canvas_two_dimensional_resize_persists_height_across_restart(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let yaml_before = fs::read(fixture.project.join(LINKS_PATH)).unwrap();
    let (app, mut cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(&mut cx, "region-reg_noise");
    click(&mut cx, "btn-canvas-mode");

    let (bounds, project_key, revision_before, region_rect, region_handle) =
        app.read_with(&*cx, |app, _| {
            let bounds = app.canvas.bounds.get();
            let viewport = super::canvas::CanvasViewport {
                width: bounds.width.round() as u32,
                height: bounds.height.round() as u32,
            };
            let scene = app.canvas_scene(viewport);
            let region = scene.region("reg_noise").expect("region card");
            let corner = super::canvas::CanvasCorner::BottomRight.point(region.rect);
            assert!(matches!(
                scene.hit_test(corner.shifted(0.0, -app.canvas.scroll_y), app.canvas.scroll_y),
                super::canvas::CanvasHit::ResizeHandle {
                    target: super::canvas::CanvasTarget::Region { ref id },
                    corner: super::canvas::CanvasCorner::BottomRight,
                } if id == "reg_noise"
            ));
            (
                bounds,
                app.session.as_ref().unwrap().project_key().to_string(),
                app.session.as_ref().unwrap().state().registry_revision,
                region.rect,
                canvas_window_position(bounds, corner, app.canvas.scroll_y),
            )
        });

    let region_end = point(region_handle.x + px(42.0), region_handle.y + px(36.0));
    cx.simulate_mouse_down(region_handle, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(region_end, Some(MouseButton::Left), Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        assert!(app.session.as_ref().unwrap().margin_positions().is_empty());
        match app.canvas.drag.as_ref() {
            Some(super::canvas::CanvasDrag::Resize { preview_rect, .. }) => {
                assert!((preview_rect.width - (region_rect.width + 42.0)).abs() < 0.5);
                assert!((preview_rect.height - (region_rect.height + 36.0)).abs() < 0.5);
            }
            other => panic!("expected resize preview, got {other:?}"),
        }
    });
    cx.simulate_mouse_up(region_end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let (saved_region, region_after) = app.read_with(&*cx, |app, _| {
        let revision = app.session.as_ref().unwrap().state().registry_revision;
        assert_eq!(revision, revision_before + 1);
        assert!(app.status.message.contains("已保存布局"));
        let saved = app
            .session
            .as_ref()
            .unwrap()
            .margin_position("theory/ddpm.md", "reg_noise")
            .expect("saved region position")
            .clone();
        assert!(saved.height.is_some());
        let viewport = super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        };
        let scene = app.canvas_scene(viewport);
        (saved, scene.region("reg_noise").unwrap().rect)
    });
    assert!((region_after.width - (region_rect.width + 42.0)).abs() < 1.0);
    assert!((region_after.height - (region_rect.height + 36.0)).abs() < 1.0);

    let note_select = app.read_with(&*cx, |app, _| {
        let bounds = app.canvas.bounds.get();
        let viewport = super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        };
        let scene = app.canvas_scene(viewport);
        let note = scene.note("link-note:lnk_noise").expect("link note card");
        let candidates = [
            super::canvas::CanvasPoint::new(
                note.rect.x + note.rect.width * 0.5,
                note.rect.y + note.rect.height * 0.5,
            ),
            super::canvas::CanvasPoint::new(
                note.rect.x + note.rect.width - 24.0,
                note.rect.y + 26.0,
            ),
            super::canvas::CanvasPoint::new(note.rect.x + 96.0, note.rect.y + 26.0),
        ];
        let chosen = candidates
            .into_iter()
            .find(|candidate| {
                matches!(
                    scene.hit_test(
                        candidate.shifted(0.0, -app.canvas.scroll_y),
                        app.canvas.scroll_y
                    ),
                    super::canvas::CanvasHit::LinkNote { ref link_id } if link_id == "lnk_noise"
                )
            })
            .expect("a selectable note card point");
        let corner = super::canvas::CanvasCorner::BottomRight.point(note.rect);
        assert!(matches!(
            scene.hit_test(corner.shifted(0.0, -app.canvas.scroll_y), app.canvas.scroll_y),
            super::canvas::CanvasHit::ResizeHandle {
                target: super::canvas::CanvasTarget::LinkNote { ref link_id },
                corner: super::canvas::CanvasCorner::BottomRight,
            } if link_id == "lnk_noise"
        ));
        (
            canvas_window_position(bounds, chosen, app.canvas.scroll_y),
            canvas_window_position(bounds, corner, app.canvas.scroll_y),
            note.rect,
        )
    });
    cx.simulate_click(note_select.0, Modifiers::none());
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.selected_link.as_deref(), Some("lnk_noise"));
    });
    let note_end = point(note_select.1.x + px(18.0), note_select.1.y + px(40.0));
    cx.simulate_mouse_down(note_select.1, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(note_end, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(note_end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let (note_saved, note_after) = app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 2
        );
        let saved = app
            .session
            .as_ref()
            .unwrap()
            .margin_position("theory/ddpm.md", "link-note:lnk_noise")
            .expect("saved note position")
            .clone();
        assert!(saved.height.is_some());
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        (saved, scene.note("link-note:lnk_noise").unwrap().rect)
    });
    assert!((note_after.width - (note_select.2.width + 18.0)).abs() < 1.0);
    assert!((note_after.height - (note_select.2.height + 40.0)).abs() < 1.0);

    let database = heron_store::Database::open(fixture.data.join("heron.db")).unwrap();
    let stored = database.load_margin_positions(&project_key).unwrap();
    assert_eq!(stored.len(), 2);
    assert_eq!(
        stored
            .iter()
            .find(|position| position.note_key == "reg_noise")
            .unwrap()
            .height,
        saved_region.height
    );
    assert_eq!(
        stored
            .iter()
            .find(|position| position.note_key == "link-note:lnk_noise")
            .unwrap()
            .height,
        note_saved.height
    );
    drop(database);

    click(&mut cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 3
        );
        assert!(app
            .session
            .as_ref()
            .unwrap()
            .margin_position("theory/ddpm.md", "link-note:lnk_noise")
            .is_none());
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let note = scene.note("link-note:lnk_noise").unwrap();
        assert!((note.rect.height - note.auto_rect.height).abs() < 0.5);
    });
    click(&mut cx, "btn-redo");
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 4
        );
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let note = scene.note("link-note:lnk_noise").unwrap();
        assert!((note.rect.height - note_after.height).abs() < 1.0);
    });
    assert_eq!(
        fs::read(fixture.project.join(LINKS_PATH)).unwrap(),
        yaml_before
    );
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });

    let (reopened, mut cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(&mut cx, "region-reg_noise");
    click(&mut cx, "btn-canvas-mode");
    reopened.read_with(&*cx, |app, _| {
        assert_eq!(app.session.as_ref().unwrap().margin_positions().len(), 2);
        let bounds = app.canvas.bounds.get();
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let region = scene.region("reg_noise").unwrap();
        let note = scene.note("link-note:lnk_noise").unwrap();
        assert!((region.rect.width - region_after.width).abs() < 1.0);
        assert!((region.rect.height - region_after.height).abs() < 1.0);
        assert!((note.rect.width - note_after.width).abs() < 1.0);
        assert!((note.rect.height - note_after.height).abs() < 1.0);
    });
    reopened.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[gpui::test]
fn canvas_nested_region_resize_requires_vertical_containment(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let mut file = legacy_contract_file();
    let mut parent = file.regions[0].clone();
    parent.id = "reg_parent".to_string();
    parent.parent_id = None;
    parent.label = "外框".to_string();
    parent.summary = "外框第一行\n第二行\n第三行\n第四行\n第五行".to_string();
    let mut child = file.regions[0].clone();
    child.id = "reg_child".to_string();
    child.parent_id = Some("reg_parent".to_string());
    child.label = "子区域".to_string();
    child.summary = String::new();
    file.regions = vec![parent, child];
    file.links[0].region_id = Some("reg_child".to_string());
    file.sort();
    file.schema = file.canonical_schema();
    fs::write(fixture.project.join(LINKS_PATH), links_yaml(&file).unwrap()).unwrap();
    let (app, mut cx) = cx.add_window_view({
        let project = fixture.project.clone();
        let data = fixture.data.clone();
        move |_, cx| HeronApp::new(Some(project), data, cx)
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    click(&mut cx, "region-reg_child");
    click(&mut cx, "btn-canvas-mode");
    app.update(&mut *cx, |app, cx| {
        let bounds = app.canvas.bounds.get();
        let viewport = super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        };
        let scene = app.canvas_scene(viewport);
        let parent_auto = scene.region("reg_parent").unwrap().auto_rect;
        let child_auto = scene.region("reg_child").unwrap().auto_rect;
        let document_path = app.document.as_ref().unwrap().path.clone();
        let parent_rect = super::canvas::CanvasRect::new(40.0, 220.0, 520.0, parent_auto.height);
        let child_rect = super::canvas::CanvasRect::new(80.0, 250.0, 320.0, child_auto.height);
        let saved_parent = super::canvas::saved_position_from_rect(
            &document_path,
            &super::canvas::CanvasTarget::Region {
                id: "reg_parent".to_string(),
            },
            parent_rect,
            parent_auto,
            viewport,
            0,
            false,
        )
        .unwrap();
        let saved_child = super::canvas::saved_position_from_rect(
            &document_path,
            &super::canvas::CanvasTarget::Region {
                id: "reg_child".to_string(),
            },
            child_rect,
            child_auto,
            viewport,
            0,
            false,
        )
        .unwrap();
        app.session
            .as_mut()
            .unwrap()
            .upsert_canvas_layout(
                None,
                vec![
                    margin_position_from_saved(saved_parent),
                    margin_position_from_saved(saved_child),
                ],
            )
            .unwrap();
        app.sync_canvas_positions();
        cx.notify();
    });
    cx.run_until_parked();
    let (bounds, revision_before, parent_rect, child_rect, parent_handle, child_handle) = app
        .read_with(&*cx, |app, _| {
            let bounds = app.canvas.bounds.get();
            let scene = app.canvas_scene(super::canvas::CanvasViewport {
                width: bounds.width.round() as u32,
                height: bounds.height.round() as u32,
            });
            let parent = scene.region("reg_parent").unwrap().rect;
            let child = scene.region("reg_child").unwrap().rect;
            assert!(super::canvas::rect_contains_rect(parent, child));
            assert!(parent.bottom() - child.bottom() >= 20.0);
            let parent_corner = super::canvas::CanvasCorner::BottomRight.point(parent);
            let child_corner = super::canvas::CanvasCorner::BottomRight.point(child);
            (
                bounds,
                app.session.as_ref().unwrap().state().registry_revision,
                parent,
                child,
                canvas_window_position(bounds, parent_corner, app.canvas.scroll_y),
                canvas_window_position(bounds, child_corner, app.canvas.scroll_y),
            )
        });

    let child_end = point(child_handle.x, child_handle.y + px(90.0));
    cx.simulate_mouse_down(child_handle, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(child_end, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(child_end, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("子区域需要留在父区域内"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let child_after = scene.region("reg_child").unwrap().rect;
        assert!((child_after.y - child_rect.y).abs() < 0.5);
        assert!((child_after.height - child_rect.height).abs() < 0.5);
    });

    let parent_shrink_end = point(parent_handle.x, parent_handle.y - px(70.0));
    cx.simulate_mouse_down(parent_handle, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        parent_shrink_end,
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    cx.simulate_mouse_up(parent_shrink_end, MouseButton::Left, Modifiers::none());
    app.read_with(&*cx, |app, _| {
        assert!(app.status.message.contains("外框需要包含所有子区域"));
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before
        );
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let parent_after = scene.region("reg_parent").unwrap().rect;
        assert!((parent_after.y - parent_rect.y).abs() < 0.5);
        assert!((parent_after.height - parent_rect.height).abs() < 0.5);
    });

    let parent_grow_end = point(parent_handle.x, parent_handle.y + px(46.0));
    cx.simulate_mouse_down(parent_handle, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(parent_grow_end, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(parent_grow_end, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    app.read_with(&*cx, |app, _| {
        assert_eq!(
            app.session.as_ref().unwrap().state().registry_revision,
            revision_before + 1
        );
        let saved = app
            .session
            .as_ref()
            .unwrap()
            .margin_position("theory/ddpm.md", "reg_parent")
            .unwrap();
        assert!(saved.height.is_some());
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let parent_after = scene.region("reg_parent").unwrap().rect;
        let child_after = scene.region("reg_child").unwrap().rect;
        assert!((parent_after.height - (parent_rect.height + 46.0)).abs() < 1.0);
        assert!(super::canvas::rect_contains_rect(parent_after, child_after));
    });
    click(&mut cx, "btn-undo");
    app.read_with(&*cx, |app, _| {
        let scene = app.canvas_scene(super::canvas::CanvasViewport {
            width: bounds.width.round() as u32,
            height: bounds.height.round() as u32,
        });
        let parent_after = scene.region("reg_parent").unwrap().rect;
        assert!((parent_after.height - parent_rect.height).abs() < 1.0);
    });
    click(&mut cx, "btn-redo");
    app.update(&mut *cx, |app, _| {
        app.session.take().unwrap().close().unwrap();
    });
}

#[track_caller]
fn pump_mcp_until(
    cx: &mut VisualTestContext,
    app: &Entity<HeronApp>,
    mut predicate: impl FnMut(&HeronApp) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        cx.run_until_parked();
        if app.read_with(&*cx, |app, _| predicate(app)) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for MCP desktop channel work"
        );
        cx.executor().advance_clock(Duration::from_millis(120));
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn wait_mcp_result(server: &heron_mcp::server::Server, request_id: &str) -> serde_json::Value {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(result) = server.channel().result(request_id) {
            return result;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for MCP server to accept the approved result"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[gpui::test]
fn mcp_desktop_pairing_approval_decline_audit_and_disconnect(cx: &mut TestAppContext) {
    let fixture = setup_project();
    let (app, cx) = open_experiment_window(cx, &fixture);
    let server = heron_mcp::server::Server::new(fixture.project.clone(), &fixture.data, false)
        .expect("start in-process MCP server");
    let receipt = serde_json::to_string(
        &server
            .channel()
            .pair(server.identity())
            .expect("create pairing receipt"),
    )
    .unwrap();

    click(cx, "btn-agent");
    click(cx, "mcp-toggle");
    assert!(cx.debug_bounds("mcp-access").is_some());
    click_inside(cx, "mcp-receipt-input", "agent-config-panel");
    app.update_in(cx, |app, window, cx| {
        app.replace_text_in_range(Some(0..0), "{}", window, cx);
    });
    cx.run_until_parked();
    click_inside(cx, "mcp-identify", "agent-config-panel");
    pump_mcp_until(cx, &app, |app| app.mcp_ui.error.is_some());
    app.read_with(&*cx, |app, _| {
        assert!(app.mcp_ui.checked.is_none());
        assert!(app.mcp_ui.error.as_deref().unwrap().contains("配对凭据"));
    });

    click_inside(cx, "mcp-receipt-input", "agent-config-panel");
    app.update_in(cx, |app, window, cx| {
        let length = app.mcp_ui.receipt.len();
        app.agent_replace_input_range(Some(0..length), "", window, cx);
        app.replace_text_in_range(Some(0..0), &receipt, window, cx);
    });
    cx.run_until_parked();
    click_inside(cx, "mcp-identify", "agent-config-panel");
    pump_mcp_until(cx, &app, |app| app.mcp_ui.checked.is_some());
    app.read_with(&*cx, |app, _| {
        let checked = app.mcp_ui.checked.as_ref().unwrap();
        assert_eq!(checked.fingerprint.len(), 64);
        assert!(!checked.persistent);
        assert!(app.mcp_ui.error.is_none());
    });

    click_inside(cx, "mcp-name-input", "agent-config-panel");
    app.update_in(cx, |app, window, cx| {
        app.replace_text_in_range(Some(0..0), "测试客户端", window, cx);
    });
    cx.run_until_parked();
    click_inside(cx, "mcp-connect", "agent-config-panel");
    pump_mcp_until(cx, &app, |app| {
        app.mcp_ui.connected.is_some() && app.mcp_ui.heartbeat > 0
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.mcp_ui.connected.as_ref().unwrap().label, "测试客户端");
        assert!(app.mcp_ui.has_worker());
    });

    let request = server
        .channel()
        .request("噪声", "keyword", None)
        .expect("create library request");
    let request_id = request["requestId"].as_str().unwrap().to_string();
    pump_mcp_until(cx, &app, |app| {
        app.mcp_ui
            .request
            .as_ref()
            .is_some_and(|request| request.id == request_id)
    });
    click_inside(cx, "mcp-review", "agent-config-panel");
    pump_mcp_until(cx, &app, |app| app.mcp_ui.choices.is_some());
    app.read_with(&*cx, |app, _| {
        let choices = app.mcp_ui.choices.as_ref().unwrap();
        assert!(!choices.dictionary);
        assert_eq!(choices.rows.len(), 1);
        assert_eq!(choices.rows[0].title, "预测噪声");
        assert_eq!(choices.rows[0].source, "theory/ddpm.md");
    });
    click_inside(cx, "mcp-material-0", "agent-config-panel");
    app.read_with(&*cx, |app, _| assert_eq!(app.mcp_ui.selected_count(), 1));
    click_inside(cx, "mcp-share", "agent-config-panel");
    pump_mcp_until(cx, &app, |app| {
        app.mcp_ui.request.is_none()
            && app
                .mcp_ui
                .status
                .as_deref()
                .is_some_and(|status| status.contains("提供 1 张卡片"))
    });
    let shared = wait_mcp_result(&server, &request_id);
    assert_eq!(shared["materials"][0]["title"], "预测噪声");
    assert_eq!(shared["materials"][0]["text"], "");
    assert!(server.channel().result(&request_id).is_err());

    server
        .channel()
        .record("heron_search", &["theory/ddpm.md".to_string()]);
    pump_mcp_until(cx, &app, |app| {
        app.mcp_ui
            .audit
            .iter()
            .any(|entry| entry.tool == "heron_search" && entry.client == "测试客户端")
    });

    let declined = server
        .channel()
        .request("其他内容", "keyword", None)
        .expect("create second library request");
    let declined_id = declined["requestId"].as_str().unwrap().to_string();
    pump_mcp_until(cx, &app, |app| {
        app.mcp_ui
            .request
            .as_ref()
            .is_some_and(|request| request.id == declined_id)
    });
    click_inside(cx, "mcp-decline", "agent-config-panel");
    pump_mcp_until(cx, &app, |app| {
        app.mcp_ui.request.is_none() && app.mcp_ui.status.as_deref() == Some("本次未分享资料。")
    });
    assert!(server.channel().result(&declined_id).is_err());

    click_inside(cx, "mcp-disconnect", "agent-config-panel");
    pump_mcp_until(cx, &app, |app| {
        app.mcp_ui.connected.is_none() && !app.mcp_ui.has_worker()
    });
    app.read_with(&*cx, |app, _| {
        assert_eq!(app.mcp_ui.status.as_deref(), Some("已断开资料连接。"));
        assert!(app.mcp_ui.audit.len() >= 1);
    });
    assert!(server.channel().result(&request_id).is_err());
    close_agent_app(cx, &app);
}
