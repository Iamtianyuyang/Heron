use super::{EditorDocument, EditorError, Rope};

pub struct ComponentEdit {
    pub start: (usize, usize),
    pub end: (usize, usize),
    pub replacement: String,
}

#[derive(Clone)]
pub(super) struct Mirror {
    pub(super) crlf: bool,
    saved: Rope,
    unchanged_prefix: usize,
    unchanged_suffix: usize,
}

impl Mirror {
    fn new(text: &Rope, crlf: bool) -> Self {
        Self {
            crlf,
            saved: text.clone(),
            unchanged_prefix: text.len_chars(),
            unchanged_suffix: text.len_chars(),
        }
    }

    pub(super) fn record(&mut self, prefix: usize, suffix: usize) {
        self.unchanged_prefix = self.unchanged_prefix.min(prefix);
        self.unchanged_suffix = self.unchanged_suffix.min(suffix);
    }

    pub(super) fn mark_saved(&mut self, text: &Rope) {
        *self = Self::new(text, self.crlf);
    }

    fn matches_saved(&self, text: &Rope) -> bool {
        if self.saved.len_bytes() != text.len_bytes() || self.saved.len_chars() != text.len_chars()
        {
            return false;
        }
        let end = text.len_chars() - self.unchanged_suffix;
        self.unchanged_prefix >= end
            || self.saved.slice(self.unchanged_prefix..end)
                == text.slice(self.unchanged_prefix..end)
    }
}

fn special_break(character: char) -> bool {
    matches!(
        character,
        '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

fn supported(text: &Rope, crlf: bool) -> bool {
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        match character {
            '\r' if !crlf || characters.next() != Some('\n') => return false,
            '\n' if crlf => return false,
            value if special_break(value) => return false,
            _ => {}
        }
    }
    true
}

impl EditorDocument {
    pub fn enable_component_mirror(&mut self) -> bool {
        if self.mirror.is_some() {
            return true;
        }
        if self.dirty()
            || self.active_group.is_some()
            || !self.undo.is_empty()
            || !self.redo.is_empty()
            || !supported(&self.text, self.contains_crlf)
        {
            return false;
        }
        self.mirror = Some(Mirror::new(&self.text, self.contains_crlf));
        true
    }

    pub fn apply_component_edits(
        &mut self,
        edits: impl IntoIterator<Item = ComponentEdit>,
    ) -> Result<(), EditorError> {
        let before = self.mirror.clone().ok_or(EditorError::HistoryOwner)?;
        let original = self.text.clone();
        let selection = self.selection;
        let revision = self.revision;
        let position = self.position_id;
        let changed = self.replaced_lines.clone();
        for edit in edits {
            if let Err(error) = self.apply_component_edit(edit) {
                self.mirror = Some(before);
                self.text = original;
                self.selection = selection;
                self.revision = revision;
                self.position_id = position;
                self.replaced_lines = changed;
                return Err(error);
            }
        }
        if let Some(mirror) = &mut self.mirror {
            if mirror.matches_saved(&self.text) {
                self.position_id = self.saved_position_id;
                mirror.mark_saved(&self.text);
            }
        }
        Ok(())
    }

    fn apply_component_edit(&mut self, edit: ComponentEdit) -> Result<(), EditorError> {
        if edit
            .replacement
            .chars()
            .any(|character| character == '\r' || special_break(character))
        {
            return Err(EditorError::UnsupportedLineEnding);
        }
        let range = self.range_from_utf8(edit.start, edit.end)?;
        self.replace_lf(range, &edit.replacement)
    }
}
