use super::*;

#[cfg(test)]
pub(super) fn byte_offset_from_utf16(text: &str, utf16: usize) -> usize {
    let mut units = 0usize;
    for (index, character) in text.char_indices() {
        if units >= utf16 {
            return index;
        }
        let next = units + character.len_utf16();
        if utf16 < next {
            return index;
        }
        units = next;
    }
    text.len()
}

mod scene;
