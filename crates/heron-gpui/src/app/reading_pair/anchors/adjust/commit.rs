use super::*;
use heron_app::session::PdfAreaReceipt;

impl HeronApp {
    pub(super) fn verify_frame_change(
        &mut self,
        id: Arc<str>,
        mut plan: PdfAreaEdit,
        target: PageArea,
        cx: &mut Context<Self>,
    ) {
        let Some(pdf) = self
            .document
            .as_ref()
            .and_then(|document| document.pdf.as_ref())
        else {
            self.clear_paper_box();
            return;
        };
        let page = pdf.current_page;
        let generation = self.pdf_generation;
        let document = pdf.document.clone();
        let text = pdf.texts.get(&page).cloned();
        let task = cx.background_executor().spawn(async move {
            let text = text.or_else(|| document.page_text(page).ok().map(Arc::new));
            plan.verify_pdf().map(|_| (plan, text))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let Ok(Some(write)) = this.update(cx, |app, cx| {
                let pair = app.reading_pair.as_mut()?;
                let mut edit = pair.anchors.adjustment.take_if(|edit| {
                    matches!(edit.phase, Phase::Verifying) && Arc::ptr_eq(&edit.region, &id)
                })?;
                cx.notify();
                let session = app.session.as_ref()?;
                let document = app.document.as_mut()?;
                let pdf = document.pdf.as_mut()?;
                if generation != app.pdf_generation
                    || page != pdf.current_page
                    || page + 1 != target.page as usize
                    || !document
                        .pdf_digest
                        .as_deref()
                        .is_some_and(|digest| digest.eq_ignore_ascii_case(&target.digest))
                {
                    return None;
                }
                let prepared = result.and_then(|(plan, text)| {
                    session
                        .prepare_pdf_area_write(&plan, &target)
                        .map(|write| (write, text))
                });
                let (write, text) = match prepared {
                    Ok(prepared) => prepared,
                    Err(error) => {
                        app.status = Status {
                            tone: Tone::Warn,
                            message: error.to_string(),
                        };
                        return None;
                    }
                };
                if let Some(value) = &text {
                    pdf.insert_text(page, value.clone());
                }
                edit.phase = Phase::Saving;
                pair.anchors.adjustment = Some(edit);
                Some(cx.background_executor().spawn(async move {
                    write.run(|area| {
                        if area.page != target.page
                            || !area.digest.eq_ignore_ascii_case(&target.digest)
                        {
                            return None;
                        }
                        extract_text(text.as_deref()?, area)
                    })
                }))
            }) else {
                return;
            };
            let result = write.await;
            let _ = this.update(cx, |app, cx| app.finish_frame_change(&id, result, cx));
        })
        .detach();
    }

    fn finish_frame_change(
        &mut self,
        id: &Arc<str>,
        result: Result<PdfAreaReceipt, heron_app::AppError>,
        cx: &mut Context<Self>,
    ) {
        let saved = result.and_then(|receipt| {
            self.session
                .as_mut()
                .ok_or_else(|| heron_app::AppError::Validation("选框已保存，项目已关闭。".into()))?
                .finish_pdf_area_write(receipt)
        });
        cx.notify();
        let Some(pair) = &mut self.reading_pair else {
            return;
        };
        let Some(edit) = pair
            .anchors
            .adjustment
            .take_if(|edit| edit.saving() && Arc::ptr_eq(&edit.region, id))
        else {
            return;
        };
        self.status = match saved {
            Ok(_) => {
                self.sync_pdf_selection_inner(cx, false);
                if !cx.reduce_motion() && self.selected_region.as_deref() == Some(id.as_ref()) {
                    if let Some(pair) = &mut self.reading_pair {
                        pair.anchors.motion.confirm_frame(
                            edit.epoch,
                            edit.region,
                            cx.background_executor().now(),
                        );
                    }
                }
                Status {
                    tone: Tone::Success,
                    message: "已调整选框 · 可撤销".into(),
                }
            }
            Err(error) => Status {
                tone: Tone::Warn,
                message: error.to_string(),
            },
        };
    }
}
