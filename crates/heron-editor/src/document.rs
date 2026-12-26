use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use heron_app::{DirectoryContext, ProjectSession, TextDocument};
use ropey::Rope;
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use crate::encoding::{decode, TextEncoding, MAX_TEXT_BYTES};
use crate::EditorError;

mod lf;
mod mirror;
mod parameters;
mod recovery;
pub use mirror::ComponentEdit;
use mirror::Mirror;
pub use parameters::{ParameterMark, ParameterPairs};

const MAX_UNDO_GROUPS: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextRange {
    pub start: Position,
    pub end: Position,
}

impl TextRange {
    pub fn cursor(position: Position) -> Self {
        Self {
            start: position,
            end: position,
        }
    }
}

#[derive(Clone)]
struct EditGroup {
    before: Rope,
    after: Rope,
    before_selection: TextRange,
    after_selection: TextRange,
    before_position: u64,
    after_position: u64,
}

pub struct EditorDocument {
    path: Option<PathBuf>,
    project: Option<(DirectoryContext, String)>,
    text: Rope,
    encoding: TextEncoding,
    original_hash: String,
    recovered_conflict: Option<(String, String)>,
    byte_len: u64,
    contains_crlf: bool,
    mirror: Option<Mirror>,
    selection: TextRange,
    revision: u64,
    replaced_lines: Option<std::ops::Range<usize>>,
    position_id: u64,
    saved_position_id: u64,
    undo: Vec<EditGroup>,
    redo: Vec<EditGroup>,
    active_group: Option<EditGroup>,
}

impl EditorDocument {
    pub fn open_project(session: &ProjectSession, relative: &str) -> Result<Self, EditorError> {
        let context = session.directory_context();
        let (path, file) = context.open_editor_file(relative)?;
        let bytes = read_bounded(&path, &file)?;
        let mut document = Self::from_bytes(&bytes)?;
        document.path = Some(path);
        document.project = Some((context, relative.to_string()));
        Ok(document)
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self, EditorError> {
        let path = path.as_ref();
        let file = fs::File::open(path).map_err(|error| EditorError::io(path, error))?;
        let bytes = read_bounded(path, &file)?;
        let mut document = Self::from_bytes(&bytes)?;
        document.path = Some(path.to_path_buf());
        Ok(document)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, EditorError> {
        let (text, encoding) = decode(bytes)?;
        Ok(Self::from_parts(None, text, encoding, bytes))
    }

    pub fn from_document(
        path: impl Into<PathBuf>,
        document: &TextDocument,
    ) -> Result<Self, EditorError> {
        let encoding = TextEncoding::from_label(&document.encoding)?;
        let bytes = encoding.encode(&document.text)?;
        if bytes.len() as u64 > MAX_TEXT_BYTES {
            return Err(EditorError::TooLarge {
                size: bytes.len() as u64,
            });
        }
        Ok(Self::from_parts(
            Some(path.into()),
            document.text.clone(),
            encoding,
            &bytes,
        ))
    }

    fn from_parts(
        path: Option<PathBuf>,
        text: String,
        encoding: TextEncoding,
        bytes: &[u8],
    ) -> Self {
        Self {
            path,
            project: None,
            text: Rope::from_str(&text),
            encoding,
            original_hash: hash_bytes(bytes),
            recovered_conflict: None,
            byte_len: bytes.len() as u64,
            contains_crlf: text.contains("\r\n"),
            mirror: None,
            selection: TextRange::default(),
            revision: 0,
            replaced_lines: None,
            position_id: 0,
            saved_position_id: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            active_group: None,
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn encoding(&self) -> TextEncoding {
        self.encoding
    }

    pub fn file_hash(&self) -> &str {
        &self.original_hash
    }

    pub fn byte_len(&self) -> u64 {
        self.byte_len
    }

    pub fn contains_crlf(&self) -> bool {
        self.contains_crlf
    }

    pub fn snapshot(&self) -> Rope {
        self.text.clone()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn replaced_lines_since(&self, revision: u64) -> Option<std::ops::Range<usize>> {
        if revision.checked_add(1) == Some(self.revision) {
            self.replaced_lines.clone()
        } else {
            None
        }
    }

    pub fn visit_lines(&self, range: std::ops::Range<usize>, mut visit: impl FnMut(usize, &str)) {
        if range.start >= self.len_lines() {
            return;
        }
        for (index, slice) in range.clone().zip(self.text.lines_at(range.start)) {
            let text = std::borrow::Cow::<str>::from(slice);
            let line = text.strip_suffix('\n').unwrap_or(&text);
            visit(index, line.strip_suffix('\r').unwrap_or(line));
        }
    }

    pub fn is_group_active(&self) -> bool {
        self.active_group.is_some()
    }

    pub fn dirty(&self) -> bool {
        self.recovered_conflict.is_some() || self.dirty_before_conflict()
    }

    pub fn len_chars(&self) -> usize {
        self.text.len_chars()
    }

    pub fn len_lines(&self) -> usize {
        self.text.len_lines()
    }

    pub fn text(&self) -> String {
        self.text.to_string()
    }

    pub fn line_text(&self, line: usize) -> Option<String> {
        if line >= self.text.len_lines() {
            return None;
        }
        let text = self.text.line(line).to_string();
        Some(
            text.strip_suffix('\n')
                .map(|line| line.strip_suffix('\r').unwrap_or(line))
                .unwrap_or(&text)
                .to_string(),
        )
    }

    pub fn selection(&self) -> TextRange {
        self.selection
    }

    pub fn selected_text(&self) -> Result<String, EditorError> {
        let (start, end) = self.offsets(self.selection)?;
        Ok(self.text.slice(start..end).to_string())
    }

    pub fn len_utf16(&self) -> usize {
        self.text.len_utf16_cu()
    }

    pub fn selection_utf16(&self) -> Result<std::ops::Range<usize>, EditorError> {
        let (start, end) = self.offsets(self.selection)?;
        Ok(self.text.char_to_utf16_cu(start)..self.text.char_to_utf16_cu(end))
    }

    pub fn slice_utf16(&self, range: std::ops::Range<usize>) -> Result<String, EditorError> {
        if range.start > range.end || range.end > self.text.len_utf16_cu() {
            return Err(EditorError::InvalidRange);
        }
        let start = self
            .utf16_to_char_boundary(range.start)
            .ok_or(EditorError::InvalidRange)?;
        let end = self
            .utf16_to_char_boundary(range.end)
            .ok_or(EditorError::InvalidRange)?;
        Ok(self.text.slice(start..end).to_string())
    }

    pub fn replace_utf16(
        &mut self,
        range: std::ops::Range<usize>,
        replacement: &str,
    ) -> Result<(), EditorError> {
        if range.start > range.end || range.end > self.text.len_utf16_cu() {
            return Err(EditorError::InvalidRange);
        }
        let start = self
            .utf16_to_char_boundary(range.start)
            .ok_or(EditorError::InvalidRange)?;
        let end = self
            .utf16_to_char_boundary(range.end)
            .ok_or(EditorError::InvalidRange)?;
        let start = self
            .position_at(start)
            .ok_or(EditorError::InvalidPosition {
                line: 0,
                column: start,
            })?;
        let end = self.position_at(end).ok_or(EditorError::InvalidPosition {
            line: 0,
            column: end,
        })?;
        self.replace(TextRange { start, end }, replacement)
    }

    pub fn set_selection_utf16(
        &mut self,
        range: std::ops::Range<usize>,
    ) -> Result<(), EditorError> {
        if range.start > range.end || range.end > self.text.len_utf16_cu() {
            return Err(EditorError::InvalidRange);
        }
        let start = self
            .utf16_to_char_boundary(range.start)
            .ok_or(EditorError::InvalidRange)?;
        let end = self
            .utf16_to_char_boundary(range.end)
            .ok_or(EditorError::InvalidRange)?;
        let start = self
            .position_at(start)
            .ok_or(EditorError::InvalidPosition {
                line: 0,
                column: start,
            })?;
        let end = self.position_at(end).ok_or(EditorError::InvalidPosition {
            line: 0,
            column: end,
        })?;
        self.set_selection(TextRange { start, end })
    }

    pub fn utf16_offset_at(&self, position: Position) -> Result<usize, EditorError> {
        let char_offset = self.offset_at(position)?;
        Ok(self.text.char_to_utf16_cu(char_offset))
    }

    pub fn position_at(&self, offset: usize) -> Option<Position> {
        if offset > self.text.len_chars() {
            return None;
        }
        let line = self.text.char_to_line(offset);
        Some(Position {
            line,
            column: offset - self.text.line_to_char(line),
        })
    }

    pub fn position_at_utf16(&self, offset_utf16: usize) -> Option<Position> {
        let offset = self.utf16_to_char_boundary(offset_utf16)?;
        self.position_at(offset)
    }

    fn utf16_to_char_boundary(&self, offset_utf16: usize) -> Option<usize> {
        if offset_utf16 > self.text.len_utf16_cu() {
            return None;
        }
        let offset = self.text.try_utf16_cu_to_char(offset_utf16).ok()?;
        (self.text.char_to_utf16_cu(offset) == offset_utf16).then_some(offset)
    }

    pub fn offset_at(&self, position: Position) -> Result<usize, EditorError> {
        if position.line >= self.text.len_lines() {
            return Err(EditorError::InvalidPosition {
                line: position.line,
                column: position.column,
            });
        }
        let line = self.text.line(position.line);
        let mut content_len = line.len_chars();
        if content_len > 0 && line.char(content_len - 1) == '\n' {
            content_len -= 1;
            if content_len > 0 && line.char(content_len - 1) == '\r' {
                content_len -= 1;
            }
        }
        if position.column > content_len {
            return Err(EditorError::InvalidPosition {
                line: position.line,
                column: position.column,
            });
        }
        Ok(self.text.line_to_char(position.line) + position.column)
    }

    pub fn set_selection(&mut self, selection: TextRange) -> Result<(), EditorError> {
        self.offsets(selection)?;
        self.selection = selection;
        Ok(())
    }

    pub fn begin_group(&mut self) -> Result<(), EditorError> {
        if self.mirror.is_some() {
            return Err(EditorError::HistoryOwner);
        }
        if self.active_group.is_some() {
            return Err(EditorError::GroupAlreadyActive);
        }
        self.active_group = Some(EditGroup {
            before: self.text.clone(),
            after: self.text.clone(),
            before_selection: self.selection,
            after_selection: self.selection,
            before_position: self.position_id,
            after_position: self.position_id,
        });
        Ok(())
    }

    pub fn end_group(&mut self) -> Result<bool, EditorError> {
        let group = self.active_group.take().ok_or(EditorError::NoActiveGroup)?;
        if group.before_position == group.after_position || group.before == group.after {
            return Ok(false);
        }
        self.push_undo(group);
        Ok(true)
    }

    pub fn replace_selection(&mut self, replacement: &str) -> Result<(), EditorError> {
        self.replace(self.selection, replacement)
    }

    pub fn insert_at(&mut self, position: Position, text: &str) -> Result<(), EditorError> {
        self.replace(TextRange::cursor(position), text)
    }

    pub fn delete(&mut self, range: TextRange) -> Result<(), EditorError> {
        self.replace(range, "")
    }

    pub fn replace(&mut self, range: TextRange, replacement: &str) -> Result<(), EditorError> {
        if self.mirror.is_some() {
            return Err(EditorError::HistoryOwner);
        }
        self.apply_replacement(range, replacement)
    }

    fn apply_replacement(
        &mut self,
        range: TextRange,
        replacement: &str,
    ) -> Result<(), EditorError> {
        let (start, end) = self.offsets(range)?;
        if self.text.slice(start..end) == replacement {
            self.selection = TextRange::cursor(range.end);
            return Ok(());
        }
        let own_group = self.mirror.is_none() && self.active_group.is_none();
        if own_group {
            self.begin_group()?;
        }
        if let Some(mirror) = &mut self.mirror {
            mirror.record(start, self.text.len_chars() - end);
        }
        self.text.remove(start..end);
        self.text.insert(start, replacement);
        let offset = start + replacement.chars().count();
        self.selection = TextRange::cursor(self.position_at(offset).ok_or(
            EditorError::InvalidPosition {
                line: 0,
                column: offset,
            },
        )?);
        self.revision += 1;
        self.replaced_lines = Some(range.start.line..range.end.line + 1);
        self.position_id = self.revision;
        if let Some(group) = &mut self.active_group {
            group.after = self.text.clone();
            group.after_selection = self.selection;
            group.after_position = self.position_id;
        }
        self.redo.clear();
        if own_group {
            self.end_group()?;
        }
        Ok(())
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
            || self.active_group.as_ref().is_some_and(|group| {
                group.before_position != group.after_position && group.before != group.after
            })
    }

    pub fn undo(&mut self) -> Result<bool, EditorError> {
        if self.active_group.is_some() {
            self.end_group()?;
        }
        let Some(group) = self.undo.pop() else {
            return Ok(false);
        };
        self.text = group.before.clone();
        self.selection = group.before_selection;
        self.position_id = group.before_position;
        self.replaced_lines = None;
        self.revision += 1;
        self.redo.push(group);
        Ok(true)
    }

    pub fn can_redo(&self) -> bool {
        self.active_group.is_none() && !self.redo.is_empty()
    }

    pub fn redo(&mut self) -> Result<bool, EditorError> {
        if self.active_group.is_some() {
            self.end_group()?;
        }
        let Some(group) = self.redo.pop() else {
            return Ok(false);
        };
        self.text = group.after.clone();
        self.selection = group.after_selection;
        self.position_id = group.after_position;
        self.replaced_lines = None;
        self.revision += 1;
        self.push_undo(group);
        Ok(true)
    }

    pub fn save(&mut self) -> Result<String, EditorError> {
        if self.active_group.is_some() {
            self.end_group()?;
        }
        self.check_recovered_source()?;
        if !self.dirty() {
            return Ok(self.original_hash.clone());
        }
        let path = self.path.clone().ok_or(EditorError::NoPath)?;
        let text = self.text.to_string();
        let bytes = self.encoding.encode(&text)?;
        if bytes.len() as u64 > MAX_TEXT_BYTES {
            return Err(EditorError::TooLarge {
                size: bytes.len() as u64,
            });
        }
        let file = match self.reopen(&path) {
            Ok(current) => current,
            Err(EditorError::Io { source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                return Err(EditorError::FileRemoved { path });
            }
            Err(error) => return Err(error),
        };
        let metadata = file
            .metadata()
            .map_err(|error| EditorError::io(&path, error))?;
        let current = read_bounded(&path, &file)?;
        let actual = hash_bytes(&current);
        if actual != self.original_hash {
            return Err(EditorError::FileChanged {
                path,
                expected: self.original_hash.clone(),
                actual,
            });
        }
        write_atomic(&path, &bytes, || {
            if let Some((context, relative)) = &self.project {
                context.verify_editor_target(relative, &file)?;
                let now = file
                    .metadata()
                    .map_err(|error| EditorError::io(&path, error))?;
                if metadata.len() != now.len() || metadata.modified().ok() != now.modified().ok() {
                    return Err(EditorError::Project(heron_app::AppError::Validation(
                        "目标文件在保存前已改变。".into(),
                    )));
                }
            }
            drop(file);
            Ok(())
        })?;
        let written = read_bounded(&path, &self.reopen(&path)?)?;
        if written != bytes {
            return Err(EditorError::io(
                &path,
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "saved file did not read back as written",
                ),
            ));
        }
        self.original_hash = hash_bytes(&written);
        self.byte_len = written.len() as u64;
        self.contains_crlf = text.contains("\r\n");
        self.saved_position_id = self.position_id;
        if let Some(mirror) = &mut self.mirror {
            mirror.mark_saved(&self.text);
        }
        Ok(self.original_hash.clone())
    }

    pub fn reload(&mut self) -> Result<(), EditorError> {
        let path = self.path.clone().ok_or(EditorError::NoPath)?;
        let bytes = read_bounded(&path, &self.reopen(&path)?)?;
        let (text, encoding) = decode(&bytes)?;
        self.text = Rope::from_str(&text);
        self.encoding = encoding;
        self.original_hash = hash_bytes(&bytes);
        self.recovered_conflict = None;
        self.byte_len = bytes.len() as u64;
        self.contains_crlf = text.contains("\r\n");
        self.mirror = None;
        self.selection = TextRange::default();
        self.replaced_lines = None;
        self.revision += 1;
        self.position_id = self.revision;
        self.saved_position_id = self.position_id;
        self.undo.clear();
        self.redo.clear();
        self.active_group = None;
        Ok(())
    }

    fn reopen(&self, path: &Path) -> Result<fs::File, EditorError> {
        if let Some((context, relative)) = &self.project {
            let (resolved, file) = context.open_editor_file(relative)?;
            if resolved != path {
                return Err(EditorError::NoPath);
            }
            Ok(file)
        } else {
            fs::File::open(path).map_err(|error| EditorError::io(path, error))
        }
    }

    fn offsets(&self, range: TextRange) -> Result<(usize, usize), EditorError> {
        if range.start > range.end {
            return Err(EditorError::InvalidRange);
        }
        Ok((self.offset_at(range.start)?, self.offset_at(range.end)?))
    }

    fn push_undo(&mut self, group: EditGroup) {
        if self.undo.len() == MAX_UNDO_GROUPS {
            self.undo.remove(0);
        }
        self.undo.push(group);
    }
}

fn read_bounded(path: &Path, file: &fs::File) -> Result<Vec<u8>, EditorError> {
    let metadata = file
        .metadata()
        .map_err(|error| EditorError::io(path, error))?;
    if !metadata.is_file() {
        return Err(EditorError::io(
            path,
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a regular file"),
        ));
    }
    if metadata.len() > MAX_TEXT_BYTES {
        return Err(EditorError::TooLarge {
            size: metadata.len(),
        });
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_TEXT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| EditorError::io(path, error))?;
    if bytes.len() as u64 > MAX_TEXT_BYTES {
        return Err(EditorError::TooLarge {
            size: bytes.len() as u64,
        });
    }
    Ok(bytes)
}

fn write_atomic(
    path: &Path,
    bytes: &[u8],
    check_target: impl FnOnce() -> Result<(), EditorError>,
) -> Result<(), EditorError> {
    let parent = path.parent().ok_or(EditorError::NoPath)?;
    let mut temporary =
        NamedTempFile::new_in(parent).map_err(|error| EditorError::io(path, error))?;
    temporary
        .write_all(bytes)
        .map_err(|error| EditorError::io(path, error))?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| EditorError::io(path, error))?;
    check_target()?;
    temporary
        .persist(path)
        .map_err(|error| EditorError::io(path, error.error))?;
    Ok(())
}

fn hash_bytes(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}
