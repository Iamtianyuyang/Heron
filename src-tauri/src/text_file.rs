//! Text file decoding and encoding for the desktop code reader/writer.
//!
//! Unknown extensions are accepted as text like a code editor rather than by a
//! fixed extension allowlist. UTF-8, UTF-16 BOMs, and legacy encodings detected
//! by Firefox's chardetng and decoded by encoding_rs are supported; NUL bytes
//! and a high ratio of control bytes identify binaries.

use encoding_rs::{Encoding, UTF_16BE, UTF_16LE, UTF_8};

pub(crate) const MAX_TEXT_FILE_BYTES: u64 = 16 * 1024 * 1024;
const BINARY_SAMPLE_BYTES: usize = 8 * 1024;
const BINARY_CONTROL_PERCENT: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TextFormat {
    pub(crate) encoding: &'static Encoding,
    pub(crate) bom: bool,
}

impl Default for TextFormat {
    fn default() -> Self {
        Self {
            encoding: UTF_8,
            bom: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DecodedText {
    pub(crate) text: String,
    pub(crate) format: TextFormat,
}

fn looks_binary(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(BINARY_SAMPLE_BYTES)];
    if sample.contains(&0) {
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
    control.saturating_mul(100) > sample.len().saturating_mul(BINARY_CONTROL_PERCENT)
}

/// Decode bytes into text and remember the source encoding for saving.
pub(crate) fn decode(bytes: &[u8]) -> Result<DecodedText, String> {
    if let Some((encoding, bom_len)) = Encoding::for_bom(bytes) {
        let (text, had_errors) = encoding.decode_without_bom_handling(&bytes[bom_len..]);
        if had_errors {
            return Err("文件内容不是可识别的文本编码".to_string());
        }
        return Ok(DecodedText {
            text: text.into_owned(),
            format: TextFormat {
                encoding,
                bom: true,
            },
        });
    }
    if looks_binary(bytes) {
        return Err("这是二进制文件，不能以文本方式打开".to_string());
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok(DecodedText {
            text: text.to_string(),
            format: TextFormat::default(),
        });
    }
    let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
    detector.feed(bytes, true);
    let encoding = detector.guess(None, chardetng::Utf8Detection::Deny);
    if std::ptr::eq(encoding, UTF_8)
        || std::ptr::eq(encoding, UTF_16LE)
        || std::ptr::eq(encoding, UTF_16BE)
        || encoding == encoding_rs::REPLACEMENT
    {
        return Err("文件内容不是可识别的文本编码".to_string());
    }
    let (text, had_errors) = encoding.decode_without_bom_handling(bytes);
    if had_errors {
        return Err("文件内容不是可识别的文本编码".to_string());
    }
    Ok(DecodedText {
        text: text.into_owned(),
        format: TextFormat {
            encoding,
            bom: false,
        },
    })
}

/// Encode edited text with the source encoding and BOM so saving a non-UTF-8
/// file does not silently change its encoding.
pub(crate) fn encode(text: &str, format: TextFormat) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity(text.len() + 3);
    if format.bom {
        if std::ptr::eq(format.encoding, UTF_8) {
            bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        } else if std::ptr::eq(format.encoding, UTF_16LE) {
            bytes.extend_from_slice(&[0xFF, 0xFE]);
        } else if std::ptr::eq(format.encoding, UTF_16BE) {
            bytes.extend_from_slice(&[0xFE, 0xFF]);
        }
    }
    if std::ptr::eq(format.encoding, UTF_16LE) {
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
    } else if std::ptr::eq(format.encoding, UTF_16BE) {
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_be_bytes());
        }
    } else {
        let (encoded, _, had_errors) = format.encoding.encode(text);
        if had_errors {
            return Err(format!(
                "当前文件编码（{}）无法表示修改后的字符，未保存",
                format.encoding.name()
            ));
        }
        bytes.extend_from_slice(&encoded);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf8_bom_and_utf16_boms_preserving_format() {
        let utf8 = decode(b"\xEF\xBB\xBFdef solve():\n    return 1\n").unwrap();
        assert_eq!(utf8.text, "def solve():\n    return 1\n");
        assert!(utf8.format.bom);
        assert!(std::ptr::eq(utf8.format.encoding, UTF_8));
        assert_eq!(
            encode("echo hi\n", utf8.format).unwrap(),
            b"\xEF\xBB\xBFecho hi\n"
        );

        let mut utf16le = vec![0xFF, 0xFE];
        for unit in "class A:\n    pass\n".encode_utf16() {
            utf16le.extend_from_slice(&unit.to_le_bytes());
        }
        let decoded = decode(&utf16le).unwrap();
        assert_eq!(decoded.text, "class A:\n    pass\n");
        assert!(std::ptr::eq(decoded.format.encoding, UTF_16LE));
        assert_eq!(encode(&decoded.text, decoded.format).unwrap(), utf16le);

        let mut utf16be = vec![0xFE, 0xFF];
        for unit in "int main() { return 0; }\n".encode_utf16() {
            utf16be.extend_from_slice(&unit.to_be_bytes());
        }
        let decoded = decode(&utf16be).unwrap();
        assert_eq!(decoded.text, "int main() { return 0; }\n");
        assert!(std::ptr::eq(decoded.format.encoding, UTF_16BE));
        assert_eq!(encode(&decoded.text, decoded.format).unwrap(), utf16be);
    }

    #[test]
    fn detects_legacy_encodings_and_round_trips_them() {
        let (gbk, _, _) =
            encoding_rs::GBK.encode("def 解析(路径):\n    # 中文注释\n    return 1\n");
        let decoded = decode(&gbk).unwrap();
        assert!(decoded.text.contains("中文注释"));
        assert_ne!(decoded.format.encoding, UTF_8);
        assert_eq!(encode(&decoded.text, decoded.format).unwrap(), gbk);

        let latin1 = b"caf\xe9 = 1\n";
        let decoded = decode(latin1).unwrap();
        assert!(decoded.text.starts_with("caf"));
        assert_eq!(encode(&decoded.text, decoded.format).unwrap(), latin1);
    }

    #[test]
    fn rejects_binary_and_unrepresentable_output() {
        assert!(decode(b"\x89PNG\r\n\x1a\n\0\0\0IHDR")
            .unwrap_err()
            .contains("二进制"));
        assert!(decode(b"abc\0def").unwrap_err().contains("二进制"));
        assert!(decode(&[0x01; 64]).unwrap_err().contains("二进制"));
        let format = TextFormat {
            encoding: encoding_rs::WINDOWS_1252,
            bom: false,
        };
        let error = encode("中文无法写入", format).unwrap_err();
        assert!(error.contains("WINDOWS-1252") || error.contains("windows-1252"));
        assert_eq!(decode(b"").unwrap().text, "");
    }
}
