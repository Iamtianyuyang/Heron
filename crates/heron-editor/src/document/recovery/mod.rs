use super::{EditorDocument, EditorError};

#[cfg(test)]
mod tests;

impl EditorDocument {
    pub fn guard_recovered_source(&mut self, base_hash: String, encoding: String) {
        self.recovered_conflict = Some((base_hash, encoding));
    }

    pub fn recovered_source_conflict(&self) -> Option<(&str, &str)> {
        self.recovered_conflict
            .as_ref()
            .map(|(hash, encoding)| (hash.as_str(), encoding.as_str()))
    }

    pub fn dirty_before_conflict(&self) -> bool {
        self.position_id != self.saved_position_id
    }

    pub(super) fn check_recovered_source(&self) -> Result<(), EditorError> {
        if let Some((expected, _)) = self.recovered_source_conflict() {
            return Err(EditorError::FileChanged {
                path: self.path.clone().ok_or(EditorError::NoPath)?,
                expected: expected.to_owned(),
                actual: self.original_hash.clone(),
            });
        }
        Ok(())
    }
}
