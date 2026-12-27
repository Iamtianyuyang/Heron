use super::*;
use crate::app::tests::{click, setup_project};
use gpui::TestAppContext;
use std::fs;

const SOURCE: &str =
    "def compute(argument):\r\n    label = '中文😀'\r\n    return argument + 23\r\n";

#[test]
fn incremental_and_coalesced_edits_match_a_fresh_python_parse() {
    let mut editor = EditorDocument::from_bytes(SOURCE.as_bytes()).unwrap();
    let mut parser = Parser::update(None, editor.snapshot(), editor.revision(), None, "python");
    let check = |parser: &Parser, editor: &EditorDocument| {
        let baseline = Parser::update(None, editor.snapshot(), editor.revision(), None, "python");
        let end = editor.snapshot().len_bytes();
        let actual = parser.styles(0..end).colors;
        assert!(actual.len() > 4);
        assert_eq!(actual, baseline.styles(0..end).colors);
    };
    editor.insert_at(Position::default(), "# 头部\r\n").unwrap();
    let changes = editor.replaced_lines_since(parser.revision);
    assert!(changes.is_some());
    parser = Parser::update(
        Some(parser),
        editor.snapshot(),
        editor.revision(),
        changes,
        "python",
    );
    check(&parser, &editor);
    editor
        .insert_at(Position { line: 1, column: 4 }, "new_")
        .unwrap();
    editor
        .insert_at(Position { line: 2, column: 4 }, "😀")
        .unwrap();
    parser = Parser::update(
        Some(parser),
        editor.snapshot(),
        editor.revision(),
        None,
        "python",
    );
    check(&parser, &editor);
    editor.undo().unwrap();
    parser = Parser::update(
        Some(parser),
        editor.snapshot(),
        editor.revision(),
        None,
        "python",
    );
    check(&parser, &editor);
}

impl HeronApp {
    pub(in crate::app) fn assert_source_styles(&self, language: &str) {
        assert_eq!(
            Syntax::language(self.editor.as_ref().unwrap()),
            Some(language)
        );
        check_styles(self);
    }
}

fn check_styles(app: &HeronApp) {
    let editor = app.editor.as_ref().unwrap();
    let syntax = &app.editor_syntax;
    assert!(syntax.pending.is_none());
    let styles = syntax.styles.as_ref().expect("visible source styles");
    assert_eq!(styles.revision, editor.revision());
    let mut shades = HashSet::new();
    for (row, layout) in &app.editor_visible_layouts {
        let line = app.editor_wrap.row(*row);
        let start = editor.snapshot().line_to_byte(line.start.line) + line.start_byte;
        let base = TextRun {
            len: layout.text.len(),
            font: gpui::font(code_font()),
            color: rgb(TEXT).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = syntax.runs(editor.revision(), start, base);
        let mut bytes = 0;
        for run in runs {
            bytes += run.len;
            assert!(layout.text.is_char_boundary(bytes));
            assert!(run.color.l <= 0.38);
            shades.insert(run.color.h.to_bits());
        }
        assert_eq!(bytes, layout.text.len());
    }
    assert!(shades.len() >= 3);
}

#[gpui::test]
fn paired_and_standalone_editors_share_python_styles_without_changing_file_bytes(
    cx: &mut TestAppContext,
) {
    let fixture = setup_project();
    let source = fixture.project.join("src/train.py");
    let code = SOURCE.replace("中文😀", &"中文😀".repeat(28));
    fs::write(&source, &code).unwrap();
    let (app, view) =
        cx.add_window_view(move |_, cx| HeronApp::new(Some(fixture.project), fixture.data, cx));
    view.simulate_resize(size(px(960.), px(640.)));
    view.run_until_parked();
    click(view, "tree-src");
    click(view, "tree-src/train.py");
    app.read_with(&*view, |app, _| {
        assert!(app.reading_pair.is_some());
        assert!(app.editor_wrap.row_count(4) > 4);
        check_styles(app);
    });
    app.update_in(view, |app, window, cx| {
        app.replace_text_in_range(None, "# 标注", window, cx);
        app.replace_text_in_range(None, "\r\n", window, cx);
    });
    view.run_until_parked();
    app.read_with(&*view, |app, _| check_styles(app));
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    app.read_with(&*view, |app, _| {
        let editor = app.editor.as_ref().unwrap();
        assert_eq!(editor.snapshot().to_string(), format!("# 标注{code}"));
        check_styles(app);
    });
    view.simulate_keystrokes("ctrl-z");
    view.run_until_parked();
    click(view, "btn-save");
    assert_eq!(fs::read(&source).unwrap(), code.as_bytes());
    app.update_in(view, |app, _, cx| app.open_document("src/train.py", cx));
    view.run_until_parked();
    click(view, "btn-edit");
    app.read_with(&*view, |app, cx| {
        assert!(app.reading_pair.is_none());
        let component = app.component.as_ref().unwrap();
        assert_eq!(component.state.read(cx).value(), code.replace("\r\n", "\n"));
        assert_eq!(
            gpui_component::Theme::global(cx).highlight_theme,
            *editor_theme()
        );
    });
}
