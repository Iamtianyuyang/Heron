use super::*;
use std::fs::File;
use std::time::SystemTime;

struct LoadedPdf {
    file: File,
    modified: SystemTime,
    document: PdfDocument,
    digest: String,
    chapters: sidebar::paper::Chapters,
}

impl LoadedPdf {
    fn read(file: File) -> Result<Self, String> {
        let metadata = file.metadata().map_err(|e| e.to_string())?;
        if metadata.len() > heron_pdf::DEFAULT_MAX_FILE_BYTES {
            return Err("PDF 文件超过大小限制".to_owned());
        }
        let modified = metadata.modified().map_err(|e| e.to_string())?;
        let mut bytes = Vec::with_capacity(metadata.len() as usize);
        (&file)
            .take(heron_pdf::DEFAULT_MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        let document = PdfDocument::from_bytes(bytes).map_err(|e| e.to_string())?;
        let digest = heron_store::sha256_hex(document.source_bytes());
        let chapters = sidebar::paper::Chapters::pdf(&document);
        Ok(Self {
            file,
            modified,
            document,
            digest,
            chapters,
        })
    }

    fn verify(
        &self,
        session: &ProjectSession,
        path: &str,
        region: Option<&str>,
    ) -> Result<(), String> {
        session
            .directory_context()
            .verify_editor_target(path, &self.file)
            .map_err(|e| e.to_string())?;
        let current = self.file.metadata().map_err(|e| e.to_string())?;
        if current.modified().ok() != Some(self.modified)
            || current.len() != self.document.source_bytes().len() as u64
        {
            return Err(format!("文件已更改，请重新打开 {path}"));
        }
        if let Some(id) = region {
            if !session
                .registry()
                .file
                .regions
                .iter()
                .any(|item| item.id == id && same_source(&item.theory.path, path))
            {
                return Err("原文区域已更改，请重新搜索".into());
            }
        }
        Ok(())
    }
}

impl HeronApp {
    pub(super) fn stage_draft_pdf(
        &mut self,
        path: &str,
        region: Option<&str>,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let session = self.session.as_ref().ok_or("尚未打开项目")?;
        let generation = session.generation();
        let revision = self.editor.as_ref().map(EditorDocument::revision);
        let (resolved, file) = session
            .directory_context()
            .open_editor_file(path)
            .map_err(|e| e.to_string())?;
        let relative = relative_path(session.root(), &resolved);
        if !same_source(&relative, path) {
            return Err(format!("文件路径已变化，未切换到 {path}"));
        }
        let region = region.map(str::to_owned);
        let task = cx
            .background_executor()
            .spawn(async move { LoadedPdf::read(file) });
        let finish = move |app: &mut Self,
                           window: Option<&mut Window>,
                           cx: &mut Context<Self>,
                           result: Result<LoadedPdf, String>| {
            app.pending_draft_pdf = None;
            cx.notify();
            if app.session.as_ref().map(ProjectSession::generation) != Some(generation)
                || app.editor.as_ref().map(EditorDocument::revision) != revision
                || !app.draft_paper_origin()
                || !app.can_leave_for_paper(cx)
            {
                return;
            }
            let checked = result.and_then(|pdf| {
                pdf.verify(
                    app.session.as_ref().expect("checked session"),
                    &relative,
                    region.as_deref(),
                )?;
                Ok(pdf)
            });
            match checked {
                Ok(pdf) => {
                    app.commit_draft_paper(&relative);
                    app.begin_pdf_view(&relative, cx);
                    let navigate =
                        app.install_pdf(&relative, pdf.document, pdf.digest, pdf.chapters, cx);
                    if let Some(id) = region {
                        app.select_region(&id, cx);
                    } else {
                        app.sync_pdf_selection_inner(cx, navigate);
                    }
                    app.save_current_reading_position(true, cx);
                    if let Some(window) = window {
                        window.focus(&app.root_focus, cx);
                    }
                }
                Err(message) => {
                    app.status = Status {
                        tone: Tone::Error,
                        message,
                    }
                }
            }
        };
        // Cancel superseded navigation even when two requests name the same file.
        self.pending_draft_pdf = Some(if let Some(window) = window {
            cx.spawn_in(window, async move |this, cx| {
                let result = task.await;
                let _ = this.update_in(cx, |app, window, cx| finish(app, Some(window), cx, result));
            })
        } else {
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |app, cx| finish(app, None, cx, result));
            })
        });
        Ok(())
    }
}
