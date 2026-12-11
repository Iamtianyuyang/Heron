use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};

pub fn is_safe_relative(path: &str) -> bool {
    is_safe_relative_path(Path::new(path))
}

/// [`is_safe_relative`] for a path that may not be valid UTF-8, such as a
/// percent-decoded plugin source path.
pub fn is_safe_relative_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && !path.is_absolute()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

/// A root-relative path with `%` and invalid UTF-8 bytes percent-encoded so
/// distinct operating-system file names stay distinct in text.
///
/// Only normal components are kept and they are joined with `/`, so the result
/// never has a leading separator. `%` becomes `%25` and each byte that is not
/// part of valid UTF-8 becomes an uppercase `%XX`. The plugin index, the
/// project tree and search, and the content-hash framing all use this form.
pub fn relative_path(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let mut parts = Vec::new();
    for component in relative.components() {
        if let Component::Normal(name) = component {
            parts.push(encode_component(name));
        }
    }
    parts.join("/")
}

/// Percent-encode one file-name component; see [`relative_path`].
pub fn encode_component(name: &OsStr) -> String {
    let bytes = name.as_encoded_bytes();
    let mut encoded = String::new();
    let mut rest = bytes;
    loop {
        match std::str::from_utf8(rest) {
            Ok(valid) => {
                push_valid(&mut encoded, valid);
                break;
            }
            Err(error) => {
                let (valid, after) = rest.split_at(error.valid_up_to());
                if let Ok(valid) = std::str::from_utf8(valid) {
                    push_valid(&mut encoded, valid);
                }
                let invalid = error.error_len().unwrap_or(after.len());
                for byte in &after[..invalid] {
                    encoded.push_str(&format!("%{byte:02X}"));
                }
                rest = &after[invalid..];
            }
        }
    }
    encoded
}

fn push_valid(encoded: &mut String, valid: &str) {
    for character in valid.chars() {
        if character == '%' {
            encoded.push_str("%25");
        } else {
            encoded.push(character);
        }
    }
}

/// Decode a path in the [`relative_path`] form back to an operating-system
/// path that is safe to join under a project root.
///
/// A valid `%XX` escape (two ASCII hex digits, either case) decodes to one
/// byte; a `%` not followed by two hex digits stays literal, so an unencoded
/// ordinary name such as `100%.py` keeps working. The input is split on `/`
/// and each decoded component is rejected when it is empty, `..`, or contains
/// `/` or `\`; a `.` component is dropped (normalized away), so an escape
/// cannot introduce a separator or a parent component. `None` also covers
/// absolute paths and bytes that are not valid on the platform (on Windows,
/// not valid WTF-8).
pub fn decode_relative_path(encoded: &str) -> Option<PathBuf> {
    let mut decoded = Vec::with_capacity(encoded.len());
    let mut started = false;
    for segment in encoded.split('/') {
        if segment.is_empty() {
            return None;
        }
        let bytes = decode_escapes(segment);
        if bytes.as_slice() == b"." {
            continue;
        }
        if bytes.as_slice() == b".." || bytes.contains(&b'/') || bytes.contains(&b'\\') {
            return None;
        }
        if started {
            decoded.push(b'/');
        }
        decoded.extend_from_slice(&bytes);
        started = true;
    }
    if !started {
        return None;
    }
    let path = PathBuf::from(os_string_from_bytes(decoded)?);
    if path
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
    {
        Some(path)
    } else {
        None
    }
}

fn decode_escapes(segment: &str) -> Vec<u8> {
    let bytes = segment.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) =
                (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
            {
                decoded.push((high << 4) | low);
                index += 3;
                continue;
            }
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    decoded
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(unix)]
fn os_string_from_bytes(bytes: Vec<u8>) -> Option<OsString> {
    use std::os::unix::ffi::OsStringExt;
    Some(OsString::from_vec(bytes))
}

#[cfg(windows)]
fn os_string_from_bytes(bytes: Vec<u8>) -> Option<OsString> {
    use std::os::windows::ffi::OsStringExt;
    if let Ok(text) = std::str::from_utf8(&bytes) {
        return Some(OsString::from(text));
    }
    let wide = wtf8_to_utf16(&bytes)?;
    Some(OsString::from_wide(&wide))
}

#[cfg(not(any(unix, windows)))]
fn os_string_from_bytes(bytes: Vec<u8>) -> Option<OsString> {
    String::from_utf8(bytes).ok().map(OsString::from)
}

/// Decode WTF-8 into UTF-16 code units.
///
/// Windows file names are UTF-16 and may hold an unpaired surrogate, which
/// [`OsStr::as_encoded_bytes`] reports as WTF-8: a surrogate encoded like a
/// three-byte UTF-8 sequence. Standard UTF-8 rules apply otherwise, including
/// rejecting overlong forms and code points past U+10FFFF.
#[cfg(windows)]
fn wtf8_to_utf16(bytes: &[u8]) -> Option<Vec<u16>> {
    let mut wide = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let first = bytes[index];
        if first < 0x80 {
            wide.push(u16::from(first));
            index += 1;
            continue;
        }
        let width = match first {
            0xC2..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF4 => 4,
            _ => return None,
        };
        let end = index + width;
        if end > bytes.len() {
            return None;
        }
        let mut code = u32::from(match width {
            2 => first & 0x1F,
            3 => first & 0x0F,
            _ => first & 0x07,
        });
        for byte in &bytes[index + 1..end] {
            if byte & 0xC0 != 0x80 {
                return None;
            }
            code = (code << 6) | u32::from(byte & 0x3F);
        }
        let minimum = match width {
            2 => 0x80,
            3 => 0x800,
            _ => 0x1_0000,
        };
        if code < minimum || code > 0x10_FFFF {
            return None;
        }
        if code >= 0x1_0000 {
            let code = code - 0x1_0000;
            wide.push(0xD800 | ((code >> 10) as u16));
            wide.push(0xDC00 | ((code & 0x3FF) as u16));
        } else {
            wide.push(code as u16);
        }
        index = end;
    }
    Some(wide)
}

#[cfg(test)]
mod tests {
    use super::{decode_relative_path, encode_component, is_safe_relative, relative_path};
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};

    #[test]
    fn accepts_relative_paths() {
        assert!(is_safe_relative("src/runner.py"));
        assert!(is_safe_relative("./theory.md"));
    }

    #[test]
    fn rejects_escaping_paths() {
        assert!(!is_safe_relative("../theory.md"));
        assert!(!is_safe_relative("src/../../x.py"));
        assert!(!is_safe_relative("/etc/passwd"));
        assert!(!is_safe_relative(""));
    }

    #[test]
    fn encodes_percent_and_invalid_bytes() {
        assert_eq!(encode_component(OsStr::new("plain.py")), "plain.py");
        assert_eq!(encode_component(OsStr::new("100%.py")), "100%25.py");
        #[cfg(unix)]
        {
            use std::ffi::OsString;
            use std::os::unix::ffi::OsStringExt;
            let name = OsString::from_vec(b"a\xff.py".to_vec());
            assert_eq!(encode_component(&name), "a%FF.py");
        }
    }

    #[test]
    fn joins_encoded_components_with_forward_slashes() {
        let root = Path::new("project");
        assert_eq!(
            relative_path(root, &root.join("code").join("100%.py")),
            "code/100%25.py"
        );
    }

    #[test]
    fn decodes_escapes_and_keeps_a_lone_percent_literal() {
        assert_eq!(
            decode_relative_path("code/demo.py"),
            Some(PathBuf::from("code/demo.py"))
        );
        assert_eq!(
            decode_relative_path("code/100%25.py"),
            Some(PathBuf::from("code/100%.py"))
        );
        assert_eq!(
            decode_relative_path("code/100%.py"),
            Some(PathBuf::from("code/100%.py"))
        );
        assert_eq!(
            decode_relative_path("code/100%2.py"),
            Some(PathBuf::from("code/100%2.py"))
        );
        assert_eq!(
            decode_relative_path("code/100%zz.py"),
            Some(PathBuf::from("code/100%zz.py"))
        );
        assert_eq!(
            decode_relative_path("./code/demo.py"),
            Some(PathBuf::from("code/demo.py"))
        );
    }

    #[test]
    fn rejects_decoded_separators_and_parent_components() {
        for encoded in [
            "",
            "/code/demo.py",
            "code//demo.py",
            "code/",
            "..",
            "%2e%2e",
            "%2e%2e%2fCargo.toml",
            "code/%2e%2e/demo.py",
            "code%2Fdemo.py",
            "code%2fdemo.py",
            "code\\demo.py",
            "code/%5Cdemo.py",
        ] {
            assert!(decode_relative_path(encoded).is_none(), "{encoded}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn decodes_invalid_bytes_to_the_original_name() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        let decoded = decode_relative_path("code/a%FF.py").unwrap();
        assert_eq!(
            decoded,
            PathBuf::from("code").join(OsString::from_vec(b"a\xff.py".to_vec()))
        );
        // An escaped U+FFFD and an invalid byte stay distinct names.
        let replacement = decode_relative_path("code/a%EF%BF%BD.py").unwrap();
        assert_eq!(replacement, PathBuf::from("code/a\u{FFFD}.py"));
        assert_ne!(replacement, decoded);
    }

    #[cfg(windows)]
    #[test]
    fn round_trips_unpaired_surrogate_names() {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        let name = OsString::from_wide(&[0x61, 0xD800, 0x2E, 0x70, 0x79]);
        assert_eq!(encode_component(&name), "a%ED%A0%80.py");
        let decoded = decode_relative_path("code/a%ED%A0%80.py").unwrap();
        assert_eq!(decoded, PathBuf::from("code").join(name));
        // A lone continuation byte is not valid WTF-8.
        assert!(decode_relative_path("code/a%80.py").is_none());
    }
}
