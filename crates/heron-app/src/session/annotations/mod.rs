use super::registry_write::RegistryWrite;
use super::*;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnnotationStamp {
    key: String,
    generation: u64,
    revision: u64,
}

#[must_use]
pub struct AnnotationWrite {
    target: RegistryWrite,
    before: Option<PdfAnnotation>,
    change: AnnotationChange,
}

#[must_use]
pub struct AnnotationReceipt {
    target: RegistryWrite,
    state: ProjectState,
    id: String,
    after: Option<PdfAnnotation>,
}

impl ProjectSession {
    pub fn annotations(&self) -> &[PdfAnnotation] {
        &self.annotations
    }

    pub fn pdf_annotation(&self, id: &str) -> Option<&PdfAnnotation> {
        let index = self
            .annotations
            .binary_search_by(|note| note.id.as_str().cmp(id))
            .ok()?;
        self.annotations.get(index)
    }

    pub fn annotation_stamp(&self) -> AnnotationStamp {
        AnnotationStamp {
            key: self.project_key.clone(),
            generation: self.generation,
            revision: self.state.registry_revision,
        }
    }

    pub fn prepare_annotation_change(
        &self,
        stamp: &AnnotationStamp,
        change: AnnotationChange,
    ) -> Result<AnnotationWrite, AppError> {
        self.accept_generation(stamp.generation)?;
        if stamp.key != self.project_key || stamp.revision != self.state.registry_revision {
            return Err(AppError::Validation(
                "项目或 PDF 标注已变化，请重新操作。".into(),
            ));
        }
        change.validate()?;
        let before = change
            .id()
            .map(|id| {
                self.pdf_annotation(id)
                    .cloned()
                    .ok_or_else(|| AppError::Validation("PDF 标注已不存在。".into()))
            })
            .transpose()?;
        Ok(AnnotationWrite {
            target: RegistryWrite::new(self)?,
            before,
            change,
        })
    }

    pub fn finish_annotation_write(
        &mut self,
        receipt: AnnotationReceipt,
    ) -> Result<String, AppError> {
        receipt.target.check_receipt(self)?;
        if let Some(note) = receipt.after {
            upsert_sorted(
                &mut self.annotations,
                note,
                |item| &item.id,
                |left, right| left.id.cmp(&right.id),
            );
        } else {
            self.annotations.retain(|item| item.id != receipt.id);
        }
        self.finish_mutation(receipt.state);
        Ok(receipt.id)
    }
}

impl AnnotationWrite {
    pub fn run(self) -> Result<AnnotationReceipt, AppError> {
        let target = self.target;
        target.check_live()?;
        let (state, id, after) = target.database.write_annotation(
            &target.key,
            target.revision,
            self.before.as_ref(),
            self.change,
            || target.check_live(),
        )?;
        Ok(AnnotationReceipt {
            target,
            state,
            id,
            after,
        })
    }
}
