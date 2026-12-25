use super::*;

impl DocumentState {
    pub(in crate::app) fn reading_meta(&self) -> String {
        format!(
            "{} 行 · {} · {} 字节",
            self.lines.len(),
            self.encoding,
            self.bytes
        )
    }
}

impl HeronApp {
    pub(in crate::app) fn preview_line_color(&self, number: usize) -> u32 {
        if self
            .highlight
            .is_some_and(|(start, end)| (start..=end).contains(&number))
        {
            return HIGHLIGHT;
        }
        if !self.editing
            && self.document.as_ref().is_some_and(|document| {
                number == document.line as usize && (1..=document.lines.len()).contains(&number)
            })
            && self.standalone_source()
        {
            return EDITOR_CURRENT_LINE;
        }
        PANEL
    }
}
