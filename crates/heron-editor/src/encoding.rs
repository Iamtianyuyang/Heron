use encoding_rs::GBK;

use crate::EditorError;

pub const MAX_TEXT_BYTES: u64 = 16 * 1024 * 1024;
const BINARY_SAMPLE_BYTES: usize = 8 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextEncoding {
    Utf8 { bom: bool },
    Utf16Le,
    Utf16Be,
    Gbk,
}

impl TextEncoding {
    pub fn name(self) -> &'static str {
        match self {
            Self::Utf8 { .. } => "utf-8",
            Self::Utf16Le => "utf-16le",
            Self::Utf16Be => "utf-16be",
            Self::Gbk => "gbk",
        }
    }

    pub fn from_label(label: &str) -> Result<Self, EditorError> {
        match label.to_ascii_lowercase().as_str() {
            "utf-8" | "utf8" => Ok(Self::Utf8 { bom: false }),
            "utf-8-bom" => Ok(Self::Utf8 { bom: true }),
            "utf-16le" | "utf-16-le" => Ok(Self::Utf16Le),
            "utf-16be" | "utf-16-be" => Ok(Self::Utf16Be),
            "gbk" | "gb2312" => Ok(Self::Gbk),
            _ => Err(EditorError::InvalidEncoding),
        }
    }

    pub fn encode(self, text: &str) -> Result<Vec<u8>, EditorError> {
        match self {
            Self::Utf8 { bom } => {
                let mut bytes = Vec::with_capacity(text.len() + 3);
                if bom {
                    bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
                }
                bytes.extend_from_slice(text.as_bytes());
                Ok(bytes)
            }
            Self::Utf16Le => Ok(encode_utf16(text, true)),
            Self::Utf16Be => Ok(encode_utf16(text, false)),
            Self::Gbk => {
                let (bytes, _, had_errors) = GBK.encode(text);
                if had_errors {
                    return Err(EditorError::Unrepresentable {
                        encoding: GBK.name(),
                    });
                }
                Ok(bytes.into_owned())
            }
        }
    }
}

pub(crate) fn decode(bytes: &[u8]) -> Result<(String, TextEncoding), EditorError> {
    if bytes.len() as u64 > MAX_TEXT_BYTES {
        return Err(EditorError::TooLarge {
            size: bytes.len() as u64,
        });
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        if bytes.contains(&0) {
            return Err(EditorError::Binary);
        }
        let text = std::str::from_utf8(&bytes[3..]).map_err(|_| EditorError::InvalidEncoding)?;
        return Ok((text.to_string(), TextEncoding::Utf8 { bom: true }));
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return decode_utf16(&bytes[2..], true).map(|text| (text, TextEncoding::Utf16Le));
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return decode_utf16(&bytes[2..], false).map(|text| (text, TextEncoding::Utf16Be));
    }
    if looks_binary(bytes) {
        return Err(EditorError::Binary);
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok((text.to_string(), TextEncoding::Utf8 { bom: false }));
    }
    let (text, _, had_errors) = GBK.decode(bytes);
    if had_errors {
        return Err(EditorError::InvalidEncoding);
    }
    Ok((text.into_owned(), TextEncoding::Gbk))
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> Result<String, EditorError> {
    if !bytes.len().is_multiple_of(2) {
        return Err(EditorError::InvalidEncoding);
    }
    let (pairs, _) = bytes.as_chunks::<2>();
    let units = pairs
        .iter()
        .map(|pair| {
            if little_endian {
                u16::from_le_bytes([pair[0], pair[1]])
            } else {
                u16::from_be_bytes([pair[0], pair[1]])
            }
        })
        .collect::<Vec<_>>();
    String::from_utf16(&units).map_err(|_| EditorError::InvalidEncoding)
}

fn encode_utf16(text: &str, little_endian: bool) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len() * 2 + 2);
    bytes.extend_from_slice(if little_endian {
        &[0xFF, 0xFE]
    } else {
        &[0xFE, 0xFF]
    });
    for unit in text.encode_utf16() {
        let encoded = if little_endian {
            unit.to_le_bytes()
        } else {
            unit.to_be_bytes()
        };
        bytes.extend_from_slice(&encoded);
    }
    bytes
}

fn looks_binary(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(BINARY_SAMPLE_BYTES)];
    if bytes.contains(&0) {
        return true;
    }
    if sample.is_empty() {
        return false;
    }
    let control = sample
        .iter()
        .filter(|byte| {
            **byte < 0x20 && !matches!(**byte, b'\t' | b'\n' | b'\r' | 0x0b | 0x0c | 0x1b)
        })
        .count();
    control.saturating_mul(100) > sample.len().saturating_mul(10)
}
