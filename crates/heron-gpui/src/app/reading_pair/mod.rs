use super::*;

mod anchors;
mod canvas_return;
pub(in crate::app) use anchors::{sort_band, PaperDraftSnapshot};
pub(super) use canvas_return::CanvasPair;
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

pub(super) struct ReadingPair {
    pub(super) path: String,
    pub(super) sidebar_open: bool,
    split: split::Split,
    paper_editor: Option<EditorDocument>,
    paper_crlf: bool,
    source_document: Option<Box<DocumentState>>,
    anchors: anchors::PageAnchors,
    navigator: navigator::Navigator,
    pub(super) margins: margins::MarginCards,
}

pub(super) fn line_range((start, end): (u32, u32)) -> String {
    if start == end {
        format!("L{start}")
    } else {
        format!("L{start}–{end}")
    }
}

fn legacy_source_line(link: &Link) -> Option<u32> {
    let digest = link.code.hash.strip_prefix("sha256:");
    let complete = digest.is_some_and(|value| {
        value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
    });
    (!complete).then_some(link.code.start)
}

impl ReadingPair {
    /// The in-progress paper rectangle, for the read-only MCP selection
    /// sampler. This module owns the drafting state; the snapshot is geometry
    /// plus two lifecycle flags and nothing else.
    pub(in crate::app) fn draft_snapshot(&self) -> Option<PaperDraftSnapshot> {
        self.anchors.draft_snapshot()
    }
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

    /// 启动即进入阅读台：论文旁边有可用源码时直接左右对照，没有才落回工作台外壳。
    pub(super) fn open_initial_pair(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.initial_pair_source() else {
            return;
        };
        match source {
            StartupSource::Located(id, code) => {
                if self
                    .switch_checked_source(
                        &code.path,
                        drafts::Request::Linked(None),
                        Some(resume::Baseline::Link(&code)),
                        cx,
                    )
                    .is_some()
                    && self.select_link_in_memory(&id, cx)
                {
                    // A fresh import can begin with several pages of
                    // front matter. Only a verified source may change the
                    // opening page. A saved page always wins on resume.
                    if self.document.as_ref().is_some_and(|paper| {
                        paper.pending_pdf_page.is_none()
                            && paper.pdf.as_ref().is_some_and(|pdf| {
                                pdf.linked_page.is_some_and(|page| page != pdf.current_page)
                            })
                    }) {
                        self.sync_pdf_selection_inner(cx, true);
                    }
                    self.restore_tree_target(cx);
                    self.open_relation_sidebar(cx);
                }
            }
            StartupSource::Link { id, path } => {
                if self.load_paired_source(&path, None, cx) {
                    self.restore_pair_sidebar();
                    self.focus_pdf_target(&id, None, cx);
                }
            }
            StartupSource::Code(code) => {
                if self.load_paired_source(&code.path, None, cx) {
                    self.restore_pair_sidebar();
                    if self.matches_code_anchor(&code) {
                        self.jump_to_source_line(code.start, cx);
                    }
                }
            }
            StartupSource::Path(path) => {
                if self
                    .switch_checked_source(&path, drafts::Request::Linked(None), None, cx)
                    .is_some()
                {
                    self.restore_pair_sidebar();
                }
            }
        }
    }

    fn open_relation_sidebar(&mut self, cx: &mut Context<Self>) {
        self.set_sidebar_mode(SidebarMode::Relations, cx);
        if let Some(pair) = &mut self.reading_pair {
            pair.sidebar_open = self.sidebar.reading_open.unwrap_or(true);
        }
    }

    // A first visit without a verified selection leaves room for the
    // documents. Honour the reader's explicit choice on subsequent visits,
    // including pages with no current link and unpaired blocks.
    fn restore_pair_sidebar(&mut self) {
        if let Some(pair) = &mut self.reading_pair {
            pair.sidebar_open = self.sidebar.reading_open.unwrap_or(false);
        }
    }

    /// 启动时右侧源码的候选顺序，全部取自已有数据：已保存的对照与最近阅读选中的关联
    /// 交给 `restore_pdf_choice` / `resume_pdf_pair` 恢复（它们还会跳到对应代码行），
    /// 这里只补它们不覆盖的情况 —— 这篇论文的第一条关联、已有代码块，
    /// 最后才是 `code/` 目录里的唯一同名源码。
    fn initial_pair_source(&mut self) -> Option<StartupSource> {
        let (session, paper) = (self.session.as_ref()?, self.document.as_ref()?);
        if !self.can_pair_source()
            || self.reading_pair.is_some()
            || session.has_reading_choice(&paper.path)
        {
            return None;
        }
        let file = &session.registry().file;
        if !paper.is_pdf {
            if !file.regions.is_empty() {
                return None;
            }
            return directory_sources(session, &paper.path)
                .into_iter()
                .find(|path| session.root().join(path).is_file())
                .map(StartupSource::Path);
        }
        let region_of = |region_id: Option<&String>| {
            file.regions.iter().any(|region| {
                Some(&region.id) == region_id && !region.muted && region.theory.path == paper.path
            })
        };
        if file.links.iter().any(|link| {
            self.selected_link.as_ref() == Some(&link.id)
                && !link.muted
                && region_of(link.region_id.as_ref())
        }) {
            return None;
        }
        if self.pending_reading_selection.is_none()
            && file.regions.iter().any(|r| {
                !r.muted
                    && r.theory.path == paper.path
                    && r.theory.area.as_ref().is_some_and(|area| {
                        paper
                            .pending_pdf_page
                            .is_none_or(|page| area.page as usize == page + 1)
                    })
            })
        {
            paper.pdf.as_ref()?;
            if let Some(hit) = self.first_paper_hit(None) {
                let (link, _) = hit.resolve(self.session.as_ref()?)?;
                return Some(StartupSource::Located(link.id.clone(), link.code.clone()));
            }
        }
        self.fallback_pdf_source()
    }

    fn fallback_pdf_source(&self) -> Option<StartupSource> {
        let (session, paper) = (self.session.as_ref()?, self.document.as_ref()?);
        let file = &session.registry().file;
        let readable = |path: &String| session.root().join(path).is_file();
        let region_of = |region_id: Option<&String>| {
            file.regions.iter().any(|region| {
                Some(&region.id) == region_id && !region.muted && region.theory.path == paper.path
            })
        };
        if let Some(link) = file.links.iter().find(|link| {
            !link.muted && region_of(link.region_id.as_ref()) && readable(&link.code.path)
        }) {
            return Some(StartupSource::Link {
                id: link.id.clone(),
                path: link.code.path.clone(),
            });
        }
        if let Some(code) = file
            .code_blocks
            .iter()
            .map(|block| block.code.clone())
            .find(|code| readable(&code.path))
        {
            return Some(StartupSource::Code(code));
        }
        directory_sources(session, &paper.path)
            .into_iter()
            .find(|path| session.root().join(path).is_file())
            .map(StartupSource::Path)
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

/// 启动时选中的右侧源码：已有保存在论文上的关联、已有代码块，或 `code/` 目录推断出的文件。
enum StartupSource {
    Located(String, heron_domain::links::CodeAnchor),
    Link { id: String, path: String },
    Code(heron_domain::links::CodeAnchor),
    Path(String),
}

/// `code/` 目录里唯一可读的源码（同名优先）；没有把握时返回空。
fn directory_sources(session: &ProjectSession, paper: &str) -> Vec<String> {
    let Ok(listing) = session.list_directory("code") else {
        return Vec::new();
    };
    if listing.truncated {
        return Vec::new();
    }
    let sources: Vec<_> = listing
        .entries
        .iter()
        .filter(|entry| !entry.is_dir && heron_app::has_cbm_source_extension(&entry.path))
        .collect();
    let stem = Path::new(paper).file_stem();
    let matches: Vec<_> = sources
        .iter()
        .filter(|entry| sources.len() == 1 || Path::new(&entry.path).file_stem() == stem)
        .collect();
    match matches.as_slice() {
        [only] => vec![only.path.clone()],
        _ => Vec::new(),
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
