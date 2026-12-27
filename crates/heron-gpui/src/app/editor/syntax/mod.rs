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
        let extension = editor.path()?.extension()?.to_str()?;
        match extension.to_ascii_lowercase().as_str() {
            "py" | "pyi" => Some("python"),
            "c" if extension != "C" => Some("c"),
            "h" | "hh" | "hpp" | "hxx" | "c" | "cc" | "cpp" | "cxx" | "cu" | "cuh" => Some("cpp"),
            _ => None,
        }
    }

    pub(in crate::app) fn enabled(editor: &EditorDocument) -> bool {
        Self::language(editor).is_some()
    }

    // Keep standalone file-open and IME behaviour independent of the syntax palette.
    pub(in crate::app) fn uses_component(editor: &EditorDocument) -> bool {
        Self::language(editor) == Some("python")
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
