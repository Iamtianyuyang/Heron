use super::*;
use gpui::Point;
use heron_domain::paths::relative_path;
use std::io::Read;

mod close;
pub(in crate::app) use close::CloseDraft;
mod paper;
mod recovery;
pub(in crate::app) use recovery::SourceRecovery;
mod search;
mod standalone;
mod switch;
#[cfg(test)]
mod tests;
mod view;

const LIMIT: usize = 8;

#[derive(Clone, Copy)]
pub(super) enum Request<'a> {
    Tree,
    Linked(Option<u32>),
    Search(&'a SearchHit),
}

#[derive(Default)]
pub(in crate::app) struct Drafts(VecDeque<Buffer>);

struct Buffer {
    path: String,
    document: Option<Box<DocumentState>>,
    component: Option<editor::Component>,
    editor: EditorDocument,
    crlf: bool,
    error: Option<String>,
    anchor: Option<Position>,
    offset: Point<Pixels>,
    wrap: editor::WrapMap,
}

fn source_key(path: &str) -> Option<String> {
    heron_store::SourceDraftPath::parse(path)
        .ok()
        .map(|path| path.key().to_owned())
}

pub(in crate::app) fn same_source(left: &str, right: &str) -> bool {
    source_key(left).is_some_and(|key| source_key(right).as_ref() == Some(&key))
}

impl Drafts {
    fn index(&self, path: &str) -> Option<usize> {
        self.0
            .iter()
            .position(|draft| same_source(&draft.path, path))
    }
}

impl Buffer {
    fn clean_conflict(&self) -> bool {
        self.error.is_some() && !self.editor.dirty()
    }

    fn read(session: &ProjectSession, path: &str, paper: &str) -> Result<Self, String> {
        let (path, editor, crlf) = read_source(session, path, paper)?;
        Ok(Self {
            path,
            document: None,
            component: None,
            editor,
            crlf,
            error: None,
            anchor: None,
            offset: Point::default(),
            wrap: Default::default(),
        })
    }

    fn check_disk(&mut self, session: &ProjectSession) -> Status {
        if self.error.is_none() && !self.disk_matches(session) {
            self.error = Some("磁盘文件已更改或无法读取，已保留内存草稿".into());
        }
        Status {
            tone: if self.error.is_some() {
                Tone::Warn
            } else {
                Tone::Info
            },
            message: if self.clean_conflict() {
                format!("文件状态待核对 · {}", self.path)
            } else {
                format!("已取回未保存草稿 · {}", self.path)
            },
        }
    }

    fn disk_matches(&self, session: &ProjectSession) -> bool {
        let Ok((_, file)) = session.directory_context().open_editor_file(&self.path) else {
            return false;
        };
        let size = self.editor.byte_len();
        if !file.metadata().is_ok_and(|metadata| metadata.len() == size) {
            return false;
        }
        let mut bytes = Vec::with_capacity(size as usize);
        file.take(size + 1).read_to_end(&mut bytes).is_ok()
            && bytes.len() as u64 == size
            && self.editor.file_hash().strip_prefix("sha256:")
                == Some(heron_store::sha256_hex(&bytes).as_str())
    }
}

impl HeronApp {
    fn paired_pdf_open_failed(&self) -> bool {
        self.center_view == CenterView::Document
            && !self.canvas.active
            && self.reading_pair.is_some()
            && self.pdf_open_error().is_some()
    }

    fn can_access_source(&self, path: &str, request: Request<'_>) -> bool {
        if self.can_pair_source() {
            return true;
        }
        self.paired_pdf_open_failed()
            && matches!(request, Request::Tree | Request::Search(_))
            && (self.has_parked_source_draft(path)
                || self
                    .reading_pair
                    .as_ref()
                    .is_some_and(|pair| same_source(&pair.path, path)))
    }

    fn should_park_source(&self) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|editor| editor.dirty() || self.editor_error.is_some())
    }

    fn has_standalone_draft(&self) -> bool {
        self.source_drafts
            .0
            .iter()
            .any(|draft| draft.document.is_some())
            || self
                .reading_pair
                .as_ref()
                .is_some_and(|pair| pair.source_document.is_some())
    }

    // Move the editor together with its mirror and subscriptions. A paper's own
    // Markdown editor belongs to the paper and never occupies a source slot.
    fn park_source(&mut self) {
        let (path, document) = if let Some(pair) = &mut self.reading_pair {
            (pair.path.clone(), pair.source_document.take())
        } else {
            let document = self.document.take().expect("standalone document");
            (document.path.clone(), Some(Box::new(document)))
        };
        debug_assert!(self.source_drafts.index(&path).is_none());
        debug_assert!(self.source_drafts.0.len() < LIMIT);
        self.source_drafts.0.push_back(Buffer {
            path,
            document,
            component: self.component.take(),
            editor: self.editor.take().expect("source editor"),
            crlf: self.editor_crlf,
            error: self.editor_error.take(),
            anchor: self.editor_anchor,
            offset: self.editor_scroll.offset(),
            wrap: std::mem::take(&mut self.editor_wrap),
        });
    }

    pub(in crate::app) fn has_parked_source_drafts(&self) -> bool {
        !self.source_drafts.0.is_empty()
    }

    pub(in crate::app) fn has_parked_source_draft(&self, path: &str) -> bool {
        self.source_drafts.index(path).is_some()
    }

    pub(in crate::app) fn guard_parked_source_drafts(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.has_parked_source_drafts()
            || (self.reading_pair.is_some()
                && !self.has_standalone_draft()
                && self.source_drafts.0.iter().all(Buffer::clean_conflict))
        {
            return false;
        }
        self.status = Status {
            tone: Tone::Warn,
            message: "其他源码有未保存修改，请点「草稿」切回并逐个保存（Ctrl+S）".into(),
        };
        cx.notify();
        true
    }
}
