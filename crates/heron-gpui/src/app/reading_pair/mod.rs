use super::*;

mod anchors;
pub(in crate::app) mod annotate;
mod drafts;
mod excerpt;
#[cfg(test)]
pub(super) use anchors::tests::{drag_box, page_loaded};
pub(super) use drafts::{same_source, CloseDraft, Drafts, SourceRecovery};
mod margins;
mod navigator;
pub(super) use navigator::Desk;
mod notes;
pub(super) use notes::stickies::State as StickyState;
mod pane;
mod preferences;
mod resume;
mod split;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PdfTool {
    Wire,
    Box,
    Text,
}

pub(super) struct ReadingPair {
    pub(super) path: String,
    pub(super) sidebar_open: bool,
    pub(super) tool: PdfTool,
    wire_return: Option<PdfTool>,
    split: split::Split,
    paper_editor: Option<EditorDocument>,
    paper_crlf: bool,
    source_document: Option<Box<DocumentState>>,
    anchors: anchors::PageAnchors,
    navigator: navigator::Navigator,
    pub(super) margins: margins::MarginCards,
}

impl ReadingPair {
    pub(super) fn set_tool(&mut self, tool: PdfTool) {
        if tool == PdfTool::Wire {
            if self.tool != PdfTool::Wire {
                self.wire_return = Some(self.tool);
            }
        } else if self.tool == PdfTool::Wire {
            self.wire_return = None;
        }
        self.tool = tool;
    }

    pub(super) fn leave_wire(&mut self) {
        self.tool = self.wire_return.take().unwrap_or(PdfTool::Box);
    }
}

fn legacy_source_line(link: &Link) -> Option<u32> {
    let digest = link.code.hash.strip_prefix("sha256:");
    let complete = digest.is_some_and(|value| {
        value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
    });
    (!complete).then_some(link.code.start)
}

impl HeronApp {
    pub(super) fn can_pair_source(&self) -> bool {
        self.center_view == CenterView::Document
            && !self.canvas.active
            && (!self.editing || self.reading_pair.is_some())
            && self.document.as_ref().is_some_and(|document| {
                document.error.is_none() && (document.is_pdf || document.markdown.is_some())
            })
    }

    pub(super) fn editable_document_mut(&mut self) -> Option<&mut DocumentState> {
        if self.center_view != CenterView::Document || self.reading_pair.is_some() {
            return None;
        }
        self.document.as_mut()
    }

    pub(super) fn guard_source_draft(&mut self, cx: &mut Context<Self>) -> bool {
        if self.guard_paper_box(cx)
            || self.guard_paper_note("离开当前对照", cx)
            || self.guard_parked_source_drafts(cx)
        {
            return true;
        }
        if self.reading_pair.is_some() && self.editor_marked_range.is_some() {
            self.status = Status {
                tone: Tone::Warn,
                message: "请先完成输入法选字，或按 Esc 取消选字".into(),
            };
            cx.notify();
            return true;
        }
        if self.reading_pair.is_none()
            || self.center_view == CenterView::Writing
            || !self.editor.as_ref().is_some_and(EditorDocument::dirty)
        {
            return false;
        }
        self.status = Status {
            tone: Tone::Warn,
            message: "源码有未保存修改，请先保存（Ctrl+S）".to_string(),
        };
        cx.notify();
        true
    }

    pub(super) fn restore_paper_editor(&mut self, cx: &mut Context<Self>) {
        if self.guard_parked_source_drafts(cx) {
            return;
        }
        let Some(pair) = self.reading_pair.take() else {
            return;
        };
        self.reset_shared_editor_state();
        self.editor = pair.paper_editor;
        self.editor_crlf = pair.paper_crlf;
        self.editing = false;
        if self
            .excerpt
            .as_ref()
            .is_some_and(|item| item.checked_link.is_some())
        {
            self.refresh_excerpt();
        }
        self.reveal_current_file(cx);
        self.clear_code_outline_for_document();
        self.reload_code_outline(cx);
    }

    pub(super) fn open_initial_pair(&mut self, cx: &mut Context<Self>) {
        let (Some(session), Some(paper)) = (&self.session, &self.document) else {
            return;
        };
        if !self.can_pair_source()
            || !session.registry().file.regions.is_empty()
            || session.has_reading_choice(&paper.path)
        {
            return;
        }
        let Ok(listing) = session.list_directory("code") else {
            return;
        };
        if listing.truncated {
            return;
        }
        let sources: Vec<_> = listing
            .entries
            .iter()
            .filter(|entry| !entry.is_dir && heron_app::has_cbm_source_extension(&entry.path))
            .collect();
        let stem = Path::new(&paper.path).file_stem();
        let mut matches = sources
            .iter()
            .filter(|entry| sources.len() == 1 || Path::new(&entry.path).file_stem() == stem);
        if let (Some(source), None) = (matches.next(), matches.next()) {
            self.switch_checked_source(&source.path, drafts::Request::Linked(None), None, cx);
        }
    }

    pub(super) fn open_paired_source(
        &mut self,
        path: &str,
        line: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.activate_source(path, drafts::Request::Linked(line), window, cx)
    }

    pub(super) fn load_paired_source(
        &mut self,
        path: &str,
        line: Option<u32>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.switch_source(path, drafts::Request::Linked(line), cx)
            .is_some()
    }

    pub(super) fn jump_to_source_line(&mut self, line: u32, cx: &mut Context<Self>) {
        self.end_editor_typing_group();
        let Some(editor) = &mut self.editor else {
            return;
        };
        let line = (line.saturating_sub(1) as usize).min(editor.len_lines().saturating_sub(1));
        let _ = editor.set_selection(TextRange::cursor(Position { line, column: 0 }));
        if let Some(component) = &self.component {
            component.jump(line, cx);
        }
        self.editor_anchor = None;
        self.editor_marked_range = None;
        self.ensure_editor_line_visible(line);
        cx.notify();
    }
}

fn read_source(
    session: &ProjectSession,
    path: &str,
    paper: &str,
) -> Result<(String, EditorDocument, bool), String> {
    let (relative, editor) = editor::open_file(session, path)?;
    if !same_source(&relative, path) {
        return Err(format!("文件路径已变化，未切换到 {path}"));
    }
    if same_source(&relative, paper) {
        return Err("不能将原文作为自己的对照源码".to_string());
    }
    let crlf = editor.contains_crlf();
    Ok((relative, editor, crlf))
}
