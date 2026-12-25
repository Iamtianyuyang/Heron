pub(super) const MAX_CHARS: usize = 256;

pub(super) fn decode(raw: &[u8], truncated: &mut bool) -> String {
    let limit = 4 * MAX_CHARS + 4;
    *truncated |= raw.len() > limit;
    let bytes = &raw[..raw.len().min(limit)];
    let decoded: String = match bytes {
        [0xfe, 0xff, body @ ..] | [0xff, 0xfe, body @ ..] => {
            let decode = if bytes[0] == 0xfe {
                u16::from_be_bytes
            } else {
                u16::from_le_bytes
            };
            let words = body.chunks_exact(2).map(|pair| decode([pair[0], pair[1]]));
            char::decode_utf16(words)
                .map(|value| value.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect()
        }
        [0xef, 0xbb, 0xbf, body @ ..] => String::from_utf8_lossy(body).into_owned(),
        _ => bytes.iter().copied().map(pdf_doc_char).collect(),
    };
    let mut chars = decoded
        .trim()
        .chars()
        .filter(|ch| !matches!(ch, '\0' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'));
    let title: String = chars
        .by_ref()
        .take(MAX_CHARS)
        .map(|ch| {
            if ch.is_control() || ch.is_whitespace() {
                ' '
            } else {
                ch
            }
        })
        .collect();
    *truncated |= chars.next().is_some();
    if title.trim().is_empty() {
        "未命名书签".into()
    } else {
        title
    }
}

fn pdf_doc_char(byte: u8) -> char {
    const ACCENTS: [char; 8] = ['˘', 'ˇ', 'ˆ', '˙', '˝', '˛', '˚', '˜'];
    const SPECIAL: [char; 31] = [
        '•', '†', '‡', '…', '—', '–', 'ƒ', '⁄', '‹', '›', '−', '‰', '„', '“', '”', '‘', '’', '‚',
        '™', 'ﬁ', 'ﬂ', 'Ł', 'Œ', 'Š', 'Ÿ', 'Ž', 'ı', 'ł', 'œ', 'š', 'ž',
    ];
    match byte {
        0x18..=0x1f => ACCENTS[usize::from(byte - 0x18)],
        0x80..=0x9e => SPECIAL[usize::from(byte - 0x80)],
        0xa0 => '€',
        0x7f | 0x9f | 0xad => char::REPLACEMENT_CHARACTER,
        _ => char::from(byte),
    }
}
