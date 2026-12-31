use super::*;
use gpui_component::highlighter::{HighlightTheme, SyntaxHighlighter};
use gpui_component::{Rope, RopeExt};
use tree_sitter::{InputEdit, Point};

mod guides;
mod parser;
#[cfg(test)]
mod tests;
mod theme;

pub(in crate::app) use guides::Guides;
use parser::Parser;
pub(super) use theme::editor_theme;

#[derive(Default)]
pub(in crate::app) struct Syntax {
    parser: Option<Parser>,
    styles: Option<Styles>,
    pending: Option<Arc<()>>,
}

struct Styles {
    revision: u64,
    bytes: Range<usize>,
    colors: Vec<(Range<usize>, gpui::Hsla)>,
}

impl Syntax {
    pub(in crate::app) fn language(editor: &EditorDocument) -> Option<&'static str> {
        let path = editor.path()?;
        language_for_path(path)
    }

    pub(in crate::app) fn enabled(editor: &EditorDocument) -> bool {
        Self::language(editor).is_some()
    }

    pub(in crate::app) fn is_python(editor: &EditorDocument) -> bool {
        Self::language(editor) == Some("python")
    }

    // Keep standalone file-open and IME behaviour independent of the syntax palette.
    pub(in crate::app) fn uses_component(editor: &EditorDocument) -> bool {
        Self::is_python(editor)
    }

    pub(super) fn ready_range(&self, editor: &EditorDocument) -> Option<Range<usize>> {
        if !Self::enabled(editor) {
            return Some(0..usize::MAX);
        }
        self.styles
            .as_ref()
            .filter(|styles| self.pending.is_none() && styles.revision == editor.revision())
            .map(|styles| styles.bytes.clone())
    }

    pub(in crate::app) fn request(
        &mut self,
        editor: &EditorDocument,
        visible: Range<usize>,
        cx: &mut Context<HeronApp>,
    ) {
        let Some(language) = Self::language(editor) else {
            return;
        };
        if self.pending.is_some() || visible.is_empty() {
            return;
        }
        let revision = editor.revision();
        if self.styles.as_ref().is_some_and(|styles| {
            styles.revision == revision
                && styles.bytes.start <= visible.start
                && styles.bytes.end >= visible.end
        }) {
            return;
        }
        let parser = self.parser.take();
        let replaced = parser
            .as_ref()
            .and_then(|parser| editor.replaced_lines_since(parser.revision));
        let snapshot = editor.snapshot();
        let ticket = Arc::new(());
        self.pending = Some(ticket.clone());
        let task = cx.background_executor().spawn(async move {
            let parser = Parser::update(parser, snapshot, revision, replaced, language);
            let styles = parser.styles(visible);
            (parser, styles)
        });
        cx.spawn(async move |this, cx| {
            let (parser, styles) = task.await;
            let _ = this.update(cx, |app, cx| {
                let syntax = &mut app.editor_syntax;
                if !syntax
                    .pending
                    .as_ref()
                    .is_some_and(|token| Arc::ptr_eq(token, &ticket))
                {
                    return;
                }
                syntax.pending = None;
                syntax.parser = Some(parser);
                if app
                    .editor
                    .as_ref()
                    .is_some_and(|editor| editor.revision() == revision)
                {
                    syntax.styles = Some(styles);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(in crate::app) fn runs(&self, revision: u64, start: usize, plain: TextRun) -> Vec<TextRun> {
        let Some(styles) = self
            .styles
            .as_ref()
            .filter(|styles| styles.revision == revision)
        else {
            return vec![plain];
        };
        let end = start + plain.len;
        let first = styles
            .colors
            .partition_point(|(range, _)| range.end <= start);
        let mut cursor = start;
        let mut runs = Vec::new();
        for (range, color) in &styles.colors[first..] {
            if range.start >= end {
                break;
            }
            if cursor < range.start {
                runs.push(TextRun {
                    len: range.start - cursor,
                    ..plain.clone()
                });
                cursor = range.start;
            }
            let stop = range.end.min(end);
            if stop > cursor {
                runs.push(TextRun {
                    len: stop - cursor,
                    color: *color,
                    ..plain.clone()
                });
                cursor = stop;
            }
        }
        if cursor < end || runs.is_empty() {
            runs.push(TextRun {
                len: end - cursor,
                ..plain
            });
        }
        runs
    }
}

/// Single source of truth for extension and special-file-name matching.
/// Returns a gpui-component language id, or `None` for plain text.
fn language_for_path(path: impl AsRef<std::path::Path>) -> Option<&'static str> {
    let path = path.as_ref();
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    match name.as_str() {
        "makefile" | "gnumakefile" => return Some("make"),
        "cmakelists.txt" => return Some("cmake"),
        _ => {}
    }
    let extension = path.extension()?.to_str()?;
    // `.C` is the conventional C++ suffix; other suffixes match case-insensitively.
    if extension == "C" {
        return Some("cpp");
    }
    Some(match extension.to_ascii_lowercase().as_str() {
        "py" | "pyi" => "python",
        "rs" => "rust",
        "go" => "go",
        "java" => "java",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "json" | "jsonc" => "json",
        "sh" | "bash" | "zsh" => "bash",
        "c" => "c",
        "h" | "hh" | "hpp" | "hxx" | "cc" | "cpp" | "cxx" | "cu" | "cuh" => "cpp",
        "cs" => "csharp",
        "html" | "htm" => "html",
        "css" | "scss" => "css",
        "sql" => "sql",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "rb" => "ruby",
        "lua" => "lua",
        "php" | "php3" | "php4" | "php5" | "phtml" => "php",
        "kt" | "kts" | "ktm" => "kotlin",
        "swift" => "swift",
        "scala" | "sc" => "scala",
        "cmake" => "cmake",
        "mk" | "mak" | "make" => "make",
        _ => return None,
    })
}

#[cfg(test)]
mod language_tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn maps_supported_files_to_language_ids() {
        let cases: &[(&str, Option<&str>)] = &[
            ("main.py", Some("python")),
            ("stub.pyi", Some("python")),
            ("lib.rs", Some("rust")),
            ("main.go", Some("go")),
            ("App.java", Some("java")),
            ("index.js", Some("javascript")),
            ("index.jsx", Some("javascript")),
            ("module.mjs", Some("javascript")),
            ("view.ts", Some("typescript")),
            ("view.tsx", Some("tsx")),
            ("data.json", Some("json")),
            ("data.jsonc", Some("json")),
            ("run.sh", Some("bash")),
            ("main.c", Some("c")),
            ("legacy.C", Some("cpp")),
            ("header.h", Some("cpp")),
            ("kernel.cu", Some("cpp")),
            ("Program.cs", Some("csharp")),
            ("page.html", Some("html")),
            ("style.css", Some("css")),
            ("query.sql", Some("sql")),
            ("Cargo.toml", Some("toml")),
            ("config.yml", Some("yaml")),
            ("app.rb", Some("ruby")),
            ("init.lua", Some("lua")),
            ("index.php", Some("php")),
            ("Main.kt", Some("kotlin")),
            ("App.swift", Some("swift")),
            ("build.scala", Some("scala")),
            ("rules.cmake", Some("cmake")),
            ("rules.mk", Some("make")),
            ("Makefile", Some("make")),
            ("GNUmakefile", Some("make")),
            ("CMakeLists.txt", Some("cmake")),
            ("README.txt", None),
            ("archive.bin", None),
        ];
        for (path, expected) in cases {
            assert_eq!(language_for_path(Path::new(path)), *expected, "{path}");
        }
    }

    #[test]
    fn highlights_a_representative_sample_in_every_supported_language() {
        let samples: &[(&str, &str)] = &[
            ("python", "import os\ndef f(x):\n    return x\n"),
            ("cpp", "#include <stdio.h>\nint main() { return 0; }\n"),
            ("c", "#include <stdio.h>\nint main(void) { return 0; }\n"),
            ("rust", "fn main() { let x: i32 = 1; }\n"),
            ("go", "package main\n\nfunc main() {}\n"),
            ("java", "public class A { private int x = 1; }\n"),
            ("javascript", "const x = 42;\n"),
            ("typescript", "const x: number = 42;\n"),
            ("tsx", "const x = <div className=\"a\" />;\n"),
            ("json", "{\"key\": true, \"n\": 1}\n"),
            ("bash", "if true; then echo \"hi\"; fi\n"),
            ("csharp", "public class A { private int x = 1; }\n"),
            ("html", "<div class=\"a\">hi</div>\n"),
            ("css", ".a { color: red; }\n"),
            ("sql", "SELECT id FROM t WHERE n = 1;\n"),
            ("toml", "# comment\na = 1\n"),
            ("yaml", "# comment\na: 1\n"),
            ("ruby", "def f; 1; end\n"),
            ("lua", "local x = 1\n"),
            ("php", "<?php echo 1; ?>\n"),
            ("kotlin", "fun main() { val x = 1 }\n"),
            ("swift", "let x: Int = 1\n"),
            ("scala", "object A { val x: Int = 1 }\n"),
            ("cmake", "# comment\nproject(x)\n"),
            ("make", "# comment\nall:\n\techo hi\n"),
        ];
        for (language, sample) in samples {
            let mut highlighter = SyntaxHighlighter::new(language);
            highlighter.update(None, &Rope::from((*sample).to_string()), None);
            let colored = highlighter
                .styles(&(0..(*sample).len()), editor_theme().as_ref())
                .into_iter()
                .filter(|(_, style)| style.color.is_some())
                .count();
            assert!(colored > 0, "{language} produced no colored runs");
        }
    }
}
