use std::fs::File;
use std::io::Read;
use std::time::SystemTime;

use crate::files::{decode_source_text, DirectoryContext, MAX_TEXT_BYTES};
use crate::{AppError, StickyAnchor};
use heron_store::sha256_hex;

const MAX_PDF_BYTES: u64 = 128 * 1024 * 1024;

pub(super) struct Verified {
    path: String,
    file: File,
    stamp: (u64, SystemTime),
}

fn changed() -> AppError {
    AppError::Validation("便签所在文件或锚点已变化，请重新打开核对。".into())
}

fn stamp(file: &File) -> Result<(u64, SystemTime), AppError> {
    let metadata = file.metadata()?;
    Ok((metadata.len(), metadata.modified()?))
}

impl Verified {
    pub(super) fn recheck(&self, directory: &DirectoryContext) -> Result<(), AppError> {
        directory.verify_editor_target(&self.path, &self.file)?;
        if stamp(&self.file)? != self.stamp {
            return Err(changed());
        }
        Ok(())
    }
}

pub(super) fn endpoints(
    directory: &DirectoryContext,
    origin: Option<&StickyAnchor>,
    destination: Option<&StickyAnchor>,
) -> Result<Vec<Verified>, AppError> {
    if let (Some(first), Some(second)) = (origin, destination) {
        if first.path() == second.path() {
            return Ok(vec![verify(directory, first, Some(second))?]);
        }
    }
    [origin, destination]
        .into_iter()
        .flatten()
        .map(|anchor| verify(directory, anchor, None))
        .collect()
}

fn verify(
    directory: &DirectoryContext,
    anchor: &StickyAnchor,
    second: Option<&StickyAnchor>,
) -> Result<Verified, AppError> {
    let path = anchor.path();
    let (_, file) = directory.open_editor_file(path)?;
    let limit = match anchor {
        StickyAnchor::Paper { .. } => MAX_PDF_BYTES,
        StickyAnchor::Source { .. } => MAX_TEXT_BYTES,
    };
    let initial = stamp(&file)?;
    if initial.0 > limit {
        return Err(changed());
    }
    let mut bytes = Vec::with_capacity(initial.0 as usize);
    (&file).take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != initial.0 {
        return Err(changed());
    }
    let digest = sha256_hex(&bytes);
    match anchor {
        StickyAnchor::Paper { page_count, .. } => {
            if !bytes.windows(5).take(1024).any(|window| window == b"%PDF-") {
                return Err(changed());
            }
            for endpoint in std::iter::once(anchor).chain(second) {
                let StickyAnchor::Paper {
                    digest: expected,
                    page_count: pages,
                    ..
                } = endpoint
                else {
                    return Err(changed());
                };
                if expected != &digest || pages != page_count {
                    return Err(changed());
                }
            }
        }
        StickyAnchor::Source { .. } => {
            let text = decode_source_text(&bytes)?;
            for endpoint in std::iter::once(anchor).chain(second) {
                let StickyAnchor::Source {
                    file_hash,
                    line,
                    column_utf16,
                    ..
                } = endpoint
                else {
                    return Err(changed());
                };
                if file_hash.strip_prefix("sha256:") != Some(digest.as_str())
                    || !valid_cursor(&text, *line, *column_utf16)
                {
                    return Err(changed());
                }
            }
        }
    }
    let verified = Verified {
        path: path.to_owned(),
        file,
        stamp: initial,
    };
    verified.recheck(directory)?;
    Ok(verified)
}

fn valid_cursor(text: &str, line: u32, column: u32) -> bool {
    let mut current_line = 1;
    let mut current_column = 1;
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if (current_line, current_column) == (line, column) {
            return true;
        }
        match character {
            '\r' | '\n' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}' => {
                if current_line == line {
                    return false;
                }
                if character == '\r' && characters.peek() == Some(&'\n') {
                    characters.next();
                }
                current_line += 1;
                current_column = 1;
            }
            _ => current_column += character.len_utf16() as u32,
        }
    }
    (current_line, current_column) == (line, column)
}
