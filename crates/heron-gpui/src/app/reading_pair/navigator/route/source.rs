use super::*;
use heron_domain::links::CodeAnchor;

pub(super) enum LinkSource {
    Located((u32, u32)),
    Blocked,
    Changed,
}

fn source_slice(editor: &EditorDocument, code: &CodeAnchor) -> Option<String> {
    let first = code.start.checked_sub(1)? as usize;
    let last = code.end.checked_sub(1)? as usize;
    if first > last || last >= editor.len_lines() {
        return None;
    }
    let offset = |line, column: Option<usize>| {
        let start = editor.utf16_offset_at(Position { line, column: 0 }).ok()?;
        let width = editor.line_text(line)?.encode_utf16().count();
        let index = column.unwrap_or(width);
        (index <= width).then_some(start + index)
    };
    let left = code.start_column.unwrap_or(1).checked_sub(1)? as usize;
    let right = match code.end_column {
        None | Some(1) => None,
        Some(end) => Some(end.checked_sub(1)? as usize),
    };
    let range = offset(first, Some(left))?..offset(last, right)?;
    editor
        .slice_utf16(range)
        .ok()
        .map(|text| text.replace("\r\n", "\n").replace('\r', "\n"))
}

impl HeronApp {
    fn checked_source_editor(&self, id: &str) -> Option<&EditorDocument> {
        let editor = self.editor.as_ref()?;
        if editor.dirty()
            || self.editor_error.is_some()
            || self.editor_marked_range.is_some()
            || self.snapshot_ui.checkpoint_blocks(id)
            || self.stale_parameter(id)
        {
            return None;
        }
        Some(editor)
    }

    pub(in crate::app::reading_pair::navigator) fn verified_search_location(
        &self,
    ) -> Option<(&str, (u32, u32))> {
        let id = self.snapshot_ui.checkpoint_link_id()?;
        let editor = self.checked_source_editor(id)?;
        let path = &self.reading_pair.as_ref()?.path;
        let (lines, verified) = self
            .snapshot_ui
            .checkpoint_source(id, path, editor.file_hash())?;
        verified.then_some((id, lines))
    }

    pub(super) fn link_source(&self, link: &Link) -> LinkSource {
        let Some(editor) = self.checked_source_editor(&link.id) else {
            return LinkSource::Blocked;
        };
        let code = &link.code;
        if let Some((lines, verified)) =
            self.snapshot_ui
                .checkpoint_source(&link.id, &code.path, editor.file_hash())
        {
            return if verified {
                LinkSource::Located(lines)
            } else {
                LinkSource::Blocked
            };
        }
        if self.parameter_mark(&link.id).is_some() || self.cached_code_match(&link.id, code) {
            LinkSource::Located((code.start, code.end))
        } else {
            LinkSource::Changed
        }
    }

    pub(in crate::app::reading_pair) fn margin_source_line(&self, link: &Link) -> Option<u32> {
        match self.link_source(link) {
            LinkSource::Located((start, _)) => Some(start),
            LinkSource::Changed if self.showing_copy_edit(&link.id) => Some(link.code.start),
            LinkSource::Changed => legacy_source_line(link),
            LinkSource::Blocked => None,
        }
    }

    pub(in crate::app::reading_pair) fn matches_code_anchor(&self, code: &CodeAnchor) -> bool {
        self.editor_error.is_none()
            && self
                .editor
                .as_ref()
                .is_some_and(|editor| !editor.dirty() && Self::code_anchor_matches(editor, code))
    }

    pub(in crate::app::reading_pair) fn code_anchor_matches(
        editor: &EditorDocument,
        code: &CodeAnchor,
    ) -> bool {
        source_slice(editor, code).is_some_and(|text| {
            !text.trim().is_empty()
                && format!("sha256:{}", heron_store::sha256_hex(text.trim().as_bytes()))
                    == code.hash
        })
    }

    /// A verified checkpoint can move a range without changing its original
    /// anchor. All navigation surfaces must use the same file and edit guards.
    pub(in crate::app::reading_pair::navigator) fn verified_source_lines(
        &self,
        link: &Link,
    ) -> Option<(u32, u32)> {
        if self.reading_pair.as_ref()?.path != link.code.path {
            return None;
        }
        match self.link_source(link) {
            LinkSource::Located(lines) => Some(lines),
            _ => None,
        }
    }

    pub(in crate::app::reading_pair::navigator) fn route_symbol(
        &self,
        link: &Link,
        (start, end): (u32, u32),
    ) -> Option<&str> {
        let outline = &self.code_outline;
        if outline.stale || outline.dirty || outline.source_path.as_deref() != Some(&link.code.path)
        {
            return None;
        }
        let function = [
            outline.memory_report.as_ref(),
            outline.local_report.as_ref(),
        ]
        .into_iter()
        .flatten()
        .find_map(|report| {
            report
                .symbols
                .iter()
                .filter(|symbol| {
                    matches!(
                        symbol.kind,
                        CodeSymbolKind::Function | CodeSymbolKind::Method
                    ) && symbol.line <= start
                        && end <= symbol.end_line
                })
                .max_by_key(|symbol| (symbol.depth, symbol.line))
        })?;
        let name = function.name.trim();
        (!name.is_empty()).then_some(name)
    }
}
